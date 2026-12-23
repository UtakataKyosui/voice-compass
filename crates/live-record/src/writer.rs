//! writer thread: queue を読み、分割しながら WAV に書いて、停止か失敗で確定する。

use std::fmt;
use std::fs;
use std::io;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use audio_io::{StreamingWavWriter, WavError, rename_without_clobber};
use ringbuf::traits::{Consumer, Observer, Split};
use ringbuf::{HeapCons, HeapRb};

use crate::RecordOptions;
use crate::files::{Names, Segment, Storage, TargetRule};
use crate::queue::{RecordProducer, Shared};
use crate::report::{FailureCause, FileState, RecordError, RecordReport, SavedFile};

/// 1 回に書く frames の上限。
const CHUNK_FRAMES: usize = 4096;
/// queue が空のときに待つ時間。queue の 2 秒より十分に短い。
/// producer は writer を起こさない（起こすと RT 側で system call になる）。
const POLL: Duration = Duration::from_millis(5);

/// 録音中の 1 本。
struct Open<S: Storage> {
    wav: StreamingWavWriter<S::Sink>,
    names: Segment,
}

struct Writer<S: Storage> {
    consumer: HeapCons<[f32; 2]>,
    shared: Arc<Shared>,
    storage: S,
    names: Names,
    split_frames: u64,
    max_data_bytes: u64,
    /// 何本目まで開いたか。
    number: u32,
    current: Option<Open<S>>,
    files: Vec<SavedFile>,
    /// 1 本目を目的の名前にするときの扱い。
    rule: TargetRule,
    /// 上書きする 1 本目が分割で閉じた後、録音全体の成否が決まるまで `.part.wav` に残す。
    held: Option<Closed>,
}

/// header を確定して、まだ名前を変えていない 1 本。
struct Closed {
    names: Segment,
    frames: u64,
}

/// part を作って header を書く。失敗したら、作ったファイルを消す。
fn open<S: Storage>(
    storage: &mut S,
    names: Segment,
    max_data_bytes: u64,
) -> Result<Open<S>, io::Error> {
    let sink = storage.create_new(&names.part)?;
    match StreamingWavWriter::new(sink, max_data_bytes) {
        Ok(wav) => Ok(Open { wav, names }),
        Err(error) => {
            // この呼び出しで作ったファイルだけを消す。元の失敗を優先する。
            let _ = fs::remove_file(&names.part);
            Err(match error {
                WavError::Io(error) => error,
                other => io::Error::other(other),
            })
        }
    }
}

/// 終了の条件と overrun を読む。戻り値は `(ending, overrun)`。
///
/// overrun は終了の条件より後に読む。先に読むと、その直後に producer が overrun を立てて破棄
/// されたときに、落とした block を知らないまま成功で終わる。`producer_dropped` を引数にするのは、
/// この間に producer が動く順序を試験で作るためでもある。
fn end_signals(shared: &Shared, producer_dropped: impl FnOnce() -> bool) -> (bool, bool) {
    let ending = shared.stop.load(Ordering::Acquire) || producer_dropped();
    let overrun = shared.overrun.load(Ordering::Acquire);
    (ending, overrun)
}

/// 確定する 1 本の、録音としての扱い。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ending {
    /// 目的の名前にする。
    Complete,
    /// `.partial.wav` にする。
    Partial,
}

/// header を確定する。失敗した 1 本は `.part.wav` のまま返す。
fn finish_header<S: Storage>(open: Open<S>) -> Result<Closed, (SavedFile, FailureCause)> {
    let Open { wav, names } = open;
    let frames = wav.frames();
    match wav.finish() {
        Ok(()) => Ok(Closed { names, frames }),
        Err(error) => {
            let file = SavedFile {
                path: names.part,
                frames,
                state: FileState::Unfinalized,
            };
            Err((file, FailureCause::from(&error)))
        }
    }
}

/// header を確定した 1 本の名前を変える。
fn place(closed: Closed, ending: Ending, rule: TargetRule) -> (SavedFile, Option<FailureCause>) {
    let Closed { names, frames } = closed;
    let saved = |path, state| SavedFile {
        path,
        frames,
        state,
    };
    let mut cause = None;
    if ending == Ending::Complete {
        let renamed = match rule {
            TargetRule::Keep => rename_without_clobber(&names.part, &names.target),
            // 同じディレクトリの rename なので、元のファイルは丸ごと入れ替わるか、変わらない。
            TargetRule::Replace => fs::rename(&names.part, &names.target),
        };
        match renamed {
            Ok(()) => return (saved(names.target, FileState::Complete), None),
            Err(error) => cause = Some(FailureCause::from(&error)),
        }
    }
    match rename_without_clobber(&names.part, &names.partial) {
        Ok(()) => (saved(names.partial, FileState::Partial), cause),
        Err(error) => {
            let cause = cause.unwrap_or_else(|| FailureCause::from(&error));
            (saved(names.part, FileState::Partial), Some(cause))
        }
    }
}

/// header を確定して名前を変える。
fn close<S: Storage>(
    open: Open<S>,
    ending: Ending,
    rule: TargetRule,
) -> (SavedFile, Option<FailureCause>) {
    match finish_header(open) {
        Ok(closed) => place(closed, ending, rule),
        Err((file, cause)) => (file, Some(cause)),
    }
}

impl<S: Storage> Writer<S> {
    /// 停止か overrun か producer の破棄まで書き続ける。
    fn run(mut self) -> RecordReport {
        let mut chunk = vec![[0.0; 2]; CHUNK_FRAMES];
        let failure = loop {
            // 終了の条件と overrun は queue より先に読む。後から queue を調べるので、条件が立つ前の
            // frame は残らない。
            let (ending, overrun) = end_signals(&self.shared, || !self.consumer.write_is_held());
            let count = self.consumer.pop_slice(&mut chunk);
            if count > 0 {
                if let Err(cause) = self.write(&chunk[..count]) {
                    self.shared.failed.store(true, Ordering::Release);
                    break Some(cause);
                }
            } else if overrun {
                break Some(FailureCause::QueueOverrun);
            } else if ending {
                // 中断の印は停止より先に立つので、終了の条件を見た後で読めば取りこぼさない。
                let interrupted = self.shared.interrupted.load(Ordering::Acquire);
                break interrupted.then_some(FailureCause::Interrupted);
            } else {
                thread::sleep(POLL);
            }
        };
        self.finish(failure)
    }

    /// 分割の境界をまたぐ分は、次のファイルに書く。次のファイルは書く frame が来てから開く。
    fn write(&mut self, mut frames: &[[f32; 2]]) -> Result<(), FailureCause> {
        while !frames.is_empty() {
            let mut open = match self.current.take() {
                Some(open) => open,
                None => self.open_next()?,
            };
            let limit = self.split_frames.min(open.wav.max_frames());
            let room = room(limit, open.wav.frames(), frames.len());
            let (now, rest) = frames.split_at(room);
            if let Err(error) = open.wav.append(now) {
                let cause = FailureCause::from(&error);
                self.current = Some(open);
                return Err(cause);
            }
            self.shared.written_frames.fetch_add(
                u64::try_from(now.len()).unwrap_or(u64::MAX),
                Ordering::Relaxed,
            );
            frames = rest;
            if open.wav.frames() < limit {
                self.current = Some(open);
            } else {
                self.roll_over(open)?;
            }
        }
        Ok(())
    }

    /// 分割の上限まで書いた 1 本を閉じる。上書きする 1 本目は、ここでは名前を変えない。
    fn roll_over(&mut self, open: Open<S>) -> Result<(), FailureCause> {
        let rule = self.rule_of_current();
        let cause = if rule == TargetRule::Replace {
            match finish_header(open) {
                Ok(closed) => {
                    self.held = Some(closed);
                    None
                }
                Err((file, cause)) => {
                    self.files.push(file);
                    Some(cause)
                }
            }
        } else {
            let (file, cause) = close(open, Ending::Complete, rule);
            self.files.push(file);
            cause
        };
        cause.map_or(Ok(()), Err)
    }

    /// いま開いている番号の 1 本の扱い。出力先を置き換えるのは 1 本目だけである。
    fn rule_of_current(&self) -> TargetRule {
        if self.number == 1 {
            self.rule
        } else {
            TargetRule::Keep
        }
    }

    fn open_next(&mut self) -> Result<Open<S>, FailureCause> {
        self.number += 1;
        let names = self.names.segment(self.number);
        open(&mut self.storage, names, self.max_data_bytes)
            .map_err(|error| FailureCause::from(&error))
    }

    fn finish(mut self, mut failure: Option<FailureCause>) -> RecordReport {
        if let Some(open) = self.current.take() {
            let ending = if failure.is_some() {
                Ending::Partial
            } else {
                Ending::Complete
            };
            let (file, cause) = close(open, ending, self.rule_of_current());
            self.files.push(file);
            failure = failure.or(cause);
        }
        if let Some(closed) = self.held.take() {
            let ending = if failure.is_some() {
                Ending::Partial
            } else {
                Ending::Complete
            };
            let (file, cause) = place(closed, ending, self.rule);
            // 録音の順を保つため、1 本目は先頭に入れる。
            self.files.insert(0, file);
            failure = failure.or(cause);
        }
        if failure.is_some() {
            self.shared.failed.store(true, Ordering::Release);
        }
        RecordReport {
            files: self.files,
            failure,
        }
    }
}

/// 上限 `limit` のファイルに `written` frames あるとき、`available` のうち書ける frames。
fn room(limit: u64, written: u64, available: usize) -> usize {
    usize::try_from(limit.saturating_sub(written)).map_or(available, |room| room.min(available))
}

/// 録音を止める指示だけを出す口（[`Recording::stopper`]）。どれも atomic の書き込みだけで、
/// 待たず、確保しない。
#[derive(Debug, Clone)]
pub struct RecordStopper {
    shared: Arc<Shared>,
}

impl RecordStopper {
    /// 停止を指示する。writer は積まれた frame を書き切り、目的の名前で確定する。以後の
    /// [`RecordProducer::push`] は何も積まない。
    pub fn stop(&self) {
        self.shared.stop.store(true, Ordering::Release);
    }

    /// ライブ経路の異常として止める。writer は積まれた frame を書き切り、`.partial.wav` として
    /// 確定して、[`FailureCause::Interrupted`] を報告する。先に別の失敗があれば、それを報告する。
    pub fn interrupt(&self) {
        // 停止より先に立てる。writer は停止を見てから、この印を読む。
        self.shared.interrupted.store(true, Ordering::Release);
        self.stop();
    }
}

/// 録音の制御側の口。[`stop`](Self::stop) か drop で、queue を書き切って確定する。
pub struct Recording {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<RecordReport>>,
}

impl fmt::Debug for Recording {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Recording")
            .field("written_frames", &self.written_frames())
            .finish_non_exhaustive()
    }
}

impl Recording {
    /// writer が書けた frames。
    #[must_use]
    pub fn written_frames(&self) -> u64 {
        self.shared.written_frames.load(Ordering::Relaxed)
    }

    /// 停止の指示だけを出す口を作る。結果は [`Recording::stop`] で受け取る。
    #[must_use]
    pub fn stopper(&self) -> RecordStopper {
        RecordStopper {
            shared: Arc::clone(&self.shared),
        }
    }

    /// writer が終了したか。停止の指示を出していないのに `true` なら、失敗か producer の破棄で
    /// 止まっている。
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// 停止する。呼び出しまでに積まれた frame を書き切り、確定して結果を返す。
    /// ディスク IO を待つので、RT のスレッドから呼ばない。
    #[must_use]
    pub fn stop(mut self) -> RecordReport {
        self.join().unwrap_or(RecordReport {
            files: Vec::new(),
            failure: Some(FailureCause::WriterPanicked),
        })
    }

    fn join(&mut self) -> Option<RecordReport> {
        self.shared.stop.store(true, Ordering::Release);
        self.thread.take()?.join().ok()
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        // `stop` を呼ばずに破棄しても、録音は確定する。結果は受け取り手がないので捨てる。
        let _ = self.join();
    }
}

pub(crate) fn start<S: Storage>(
    options: &RecordOptions,
    mut storage: S,
) -> Result<(RecordProducer, Recording), RecordError> {
    let names = Names::new(&options.path)?;
    fs::create_dir_all(names.directory())?;
    let rule = names.check_unused(options.overwrite)?;
    let first = names.segment(1);
    let part = first.part.clone();
    let current = open(&mut storage, first, options.max_data_bytes).map_err(|error| {
        if error.kind() == io::ErrorKind::AlreadyExists {
            RecordError::OutputExists(part.clone())
        } else {
            RecordError::from(error)
        }
    })?;
    // 1 frame も書けない上限では、分割が進まない。
    if current.wav.max_frames() == 0 {
        drop(current);
        let _ = fs::remove_file(&part);
        return Err(RecordError::Io(io::Error::from(
            io::ErrorKind::InvalidInput,
        )));
    }
    let (producer, consumer) = HeapRb::<[f32; 2]>::new(options.queue_frames.get()).split();
    let shared = Arc::new(Shared::default());
    let writer = Writer {
        consumer,
        shared: Arc::clone(&shared),
        storage,
        names,
        split_frames: options.split_frames.get(),
        max_data_bytes: options.max_data_bytes,
        number: 1,
        current: Some(current),
        files: Vec::new(),
        rule,
        held: None,
    };
    let thread = thread::Builder::new()
        .name("live-record-writer".to_owned())
        .spawn(move || writer.run());
    let thread = match thread {
        Ok(thread) => thread,
        Err(error) => {
            let _ = fs::remove_file(&part);
            return Err(RecordError::Io(error));
        }
    };
    Ok((
        RecordProducer {
            inner: producer,
            shared: Arc::clone(&shared),
        },
        Recording {
            shared,
            thread: Some(thread),
        },
    ))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use ringbuf::HeapRb;
    use ringbuf::traits::{Observer, Split};

    use super::{end_signals, room};
    use crate::SPLIT_FRAMES;
    use crate::queue::{PushOutcome, RecordProducer, Shared};

    /// writer が終了の条件を調べている間に、producer が overrun を立てて破棄されても、
    /// 同じ読み取りで overrun が分かる。queue が空のままなので、取りこぼすと writer は
    /// 成功として終わる。
    #[test]
    fn an_overrun_just_before_the_producer_is_dropped_is_not_missed() {
        let (inner, consumer) = HeapRb::<[f32; 2]>::new(4).split();
        let shared = Arc::new(Shared::default());
        let mut producer = RecordProducer {
            inner,
            shared: Arc::clone(&shared),
        };
        let (ending, overrun) = end_signals(&shared, move || {
            let block = [0.0; 5];
            assert_eq!(
                producer.push(&block, &block),
                PushOutcome::Overrun,
                "queue より大きい block"
            );
            drop(producer);
            !consumer.write_is_held()
        });
        assert!(ending, "producer の破棄で終わる");
        assert!(overrun, "落とした block がある");
    }

    /// 実際の 60 分の境界の前後を、frame 数だけで確かめる。
    #[test]
    fn the_sixty_minute_boundary_splits_a_block_without_losing_frames() {
        assert_eq!(SPLIT_FRAMES, 172_800_000, "48kHz の 60 分");
        for (written, fits) in [
            (0, 256),
            (SPLIT_FRAMES - 256, 256),
            (SPLIT_FRAMES - 100, 100),
            (SPLIT_FRAMES - 1, 1),
            (SPLIT_FRAMES, 0),
        ] {
            assert_eq!(room(SPLIT_FRAMES, written, 256), fits, "{written}");
        }
    }
}
