//! `push` が確保しないことを、確保を数える allocator で確かめる（Issue #95）。

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::num::NonZeroUsize;

use live_record::{PushOutcome, RecordOptions, start};

thread_local! {
    /// このスレッドの確保と解放の回数。writer thread の分は含まない。
    static CALLS: Cell<u64> = const { Cell::new(0) };
}

struct Counting;

fn count() {
    let _ = CALLS.try_with(|calls| calls.set(calls.get() + 1));
}

// SAFETY: すべての呼び出しをそのまま `System` に渡し、回数を数えるだけ。
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        // SAFETY: 呼び出し側が `alloc` の約束を守る。
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        count();
        // SAFETY: `pointer` は同じ `layout` で `System` が確保したもの。
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[test]
fn push_does_not_allocate_even_when_it_overruns() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut options = RecordOptions::new(dir.path().join("take.wav"));
    options.queue_frames = NonZeroUsize::new(512).expect("0 でない");
    let (mut producer, recording) = start(&options).expect("始められる");
    let block = [0.0_f32; 256];
    let oversized = [0.0_f32; 513];

    let before = CALLS.get();
    let queued = producer.push(&block, &block);
    let overrun = producer.push(&oversized, &oversized);
    let after_overrun = producer.push(&block, &block);
    let after = CALLS.get();

    assert_eq!(
        (queued, overrun, after_overrun),
        (
            PushOutcome::Queued,
            PushOutcome::Overrun,
            PushOutcome::Overrun
        ),
        "結果"
    );
    assert_eq!(after - before, 0, "確保も解放もしない");
    assert_eq!(recording.stop().saved_frames(), 256, "積めた分");
}
