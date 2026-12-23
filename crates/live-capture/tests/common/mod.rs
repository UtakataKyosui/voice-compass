//! live-capture の試験で共有する、fake backend の環境と、失敗や停止を起こす書き込み先。

#![expect(dead_code, reason = "試験のバイナリごとに、使う項目が違う")]

use std::fs::{File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use audio_io::WavSink;
use live_audio::fake::{FakeBackend, device, range_48k};
use live_audio::{Direction, PipelineConfig, SampleType};
use live_record::Storage;

/// data が空の header の長さ。これを超える書き込みだけを、失敗や停止の対象にする。
const HEADER_BYTES: u64 = 68;

pub(crate) fn backend() -> FakeBackend {
    FakeBackend::new(vec![
        device("mic", Direction::Input, vec![range_48k(1, SampleType::F32)]),
        device(
            "phones",
            Direction::Output,
            vec![range_48k(2, SampleType::F32)],
        ),
    ])
}

pub(crate) fn config() -> PipelineConfig {
    PipelineConfig {
        input_device: Some("mic".to_owned()),
        output_device: Some("phones".to_owned()),
        ..PipelineConfig::default()
    }
}

/// 事象を待つ。上限は失敗を打ち切るためだけのもので、合否の基準ではない。
pub(crate) fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(Instant::now() < deadline, "{what} が起きない");
        std::thread::yield_now();
    }
}

/// 起こす事象。
pub(crate) enum Fault {
    /// ファイルがこの長さを超える書き込みは `StorageFull`。
    Quota(u64),
    /// 最初の data の書き込みで、知らせてから合図があるまで止まる。
    Stall(Option<(Sender<()>, Receiver<()>)>),
}

/// writer を止めるための書き込み先と、止まったことの通知と、再開の合図。
pub(crate) fn stalled() -> (Faulty, Receiver<()>, Sender<()>) {
    let (entered_tx, entered) = channel();
    let (release, release_rx) = channel();
    (
        Faulty(Some(Fault::Stall(Some((entered_tx, release_rx))))),
        entered,
        release,
    )
}

/// [`Fault`] を起こすファイルを作る。
pub(crate) struct Faulty(pub(crate) Option<Fault>);

impl Storage for Faulty {
    type Sink = FaultyFile;

    fn create_new(&mut self, path: &Path) -> io::Result<FaultyFile> {
        Ok(FaultyFile {
            file: OpenOptions::new().write(true).create_new(true).open(path)?,
            fault: self.0.take(),
        })
    }
}

pub(crate) struct FaultyFile {
    file: File,
    fault: Option<Fault>,
}

impl Write for FaultyFile {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let at = self.file.stream_position()?;
        match &mut self.fault {
            Some(Fault::Quota(quota)) => {
                let room = usize::try_from(quota.saturating_sub(at)).unwrap_or(usize::MAX);
                if room == 0 {
                    return Err(io::Error::from(io::ErrorKind::StorageFull));
                }
                self.file.write(&buffer[..buffer.len().min(room)])
            }
            Some(Fault::Stall(gate)) => {
                if at >= HEADER_BYTES
                    && let Some((entered, release)) = gate.take()
                {
                    entered.send(()).expect("試験が待っている");
                    release.recv().expect("合図が来る");
                }
                self.file.write(buffer)
            }
            None => self.file.write(buffer),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl Seek for FaultyFile {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.file.seek(position)
    }
}

impl WavSink for FaultyFile {
    fn truncate(&mut self, len: u64) -> io::Result<()> {
        self.file.set_len(len)
    }

    fn sync(&mut self) -> io::Result<()> {
        self.file.sync_all()
    }
}
