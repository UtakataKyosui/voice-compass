//! Worker の JavaScript（`host.js`）との受け渡し。

use std::io::{self, Read, Seek, SeekFrom, Write};
use std::ops::ControlFlow;

use audio_io::WavSink;
use offline_render::engine::TestEnginePolicy;
use web_render::{Reply, render};

// どの関数も、渡した範囲を呼び出しの間だけ使い、後まで持たない。
unsafe extern "C" {
    /// 入力の大きさ（bytes）。
    fn web_render_input_size() -> u64;
    /// `offset` から最大 `len` bytes を `buffer` に読み、読んだ bytes を返す。失敗は負。
    fn web_render_read(offset: u64, buffer: *mut u8, len: usize) -> isize;
    /// `len` bytes を `offset` に書く。失敗は負。
    fn web_render_write(offset: u64, bytes: *const u8, len: usize) -> isize;
    /// 途中経過（frames）。
    fn web_render_progress(processed: u64, total: u64);
    /// 結果の JSON（UTF-8）。
    fn web_render_reply(bytes: *const u8, len: usize);
}

fn count(value: usize) -> io::Result<u64> {
    u64::try_from(value).map_err(io::Error::other)
}

/// `position` からの移動先。
fn target(position: u64, end: u64, to: SeekFrom) -> io::Result<u64> {
    match to {
        SeekFrom::Start(offset) => Some(offset),
        SeekFrom::Current(offset) => position.checked_add_signed(offset),
        SeekFrom::End(offset) => end.checked_add_signed(offset),
    }
    .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))
}

/// 利用者が選んだファイル。
struct Input {
    position: u64,
    size: u64,
}

impl Read for Input {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        // SAFETY: `buf` の先頭から `buf.len()` bytes は書き込める。
        let read = unsafe { web_render_read(self.position, buf.as_mut_ptr(), buf.len()) };
        let read = usize::try_from(read)
            .ok()
            .filter(|&read| read <= buf.len())
            .ok_or_else(|| io::Error::other("入力のファイルを読めません"))?;
        self.position += count(read)?;
        Ok(read)
    }
}

impl Seek for Input {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.position = target(self.position, self.size, to)?;
        Ok(self.position)
    }
}

/// Worker がまとめる出力。
struct Output {
    position: u64,
    size: u64,
}

impl Write for Output {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        // SAFETY: `buf` の先頭から `buf.len()` bytes は読める。
        let result = unsafe { web_render_write(self.position, buf.as_ptr(), buf.len()) };
        if result < 0 {
            return Err(io::Error::other("出力を保持できません"));
        }
        self.position += count(buf.len())?;
        self.size = self.size.max(self.position);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for Output {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.position = target(self.position, self.size, to)?;
        Ok(self.position)
    }
}

impl WavSink for Output {
    /// 書き込みは全部成功するか変換が失敗するので、縮めることはない。
    fn truncate(&mut self, len: u64) -> io::Result<()> {
        if len == self.size {
            Ok(())
        } else {
            Err(io::Error::from(io::ErrorKind::Unsupported))
        }
    }

    fn sync(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// 引数の指定で 1 回だけ変換し、結果を返す。取消は Worker の終了で行う（e08-web-render の D4）。
pub(crate) fn run() {
    let request = std::env::args().nth(1).unwrap_or_default();
    // SAFETY: 引数がなく、値を返すだけ。
    let size = unsafe { web_render_input_size() };
    let input = Input { position: 0, size };
    let output = Output {
        position: 0,
        size: 0,
    };
    let result = render(
        &request,
        input,
        output,
        TestEnginePolicy::Deny,
        &mut |progress| {
            // SAFETY: 値を渡すだけ。
            unsafe { web_render_progress(progress.processed_frames, progress.total_frames) };
            ControlFlow::Continue(())
        },
    );
    let reply = serde_json::to_string(&Reply::from(result)).expect("Reply は JSON にできる");
    // SAFETY: `reply` の先頭から `reply.len()` bytes は読める。
    unsafe { web_render_reply(reply.as_ptr(), reply.len()) };
}
