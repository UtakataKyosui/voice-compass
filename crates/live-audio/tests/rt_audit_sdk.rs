//! 本物の Steam Audio を含む RT 経路の確保と mutex の監査（Issue #69）。
//!
//! SDK は C の allocator を直接使うので、試験の実行ファイルで `malloc` の一群を定義して横取りする。
//! glibc の内部名へ渡すので Linux（glibc）だけで動く。
#![cfg(all(feature = "steam-audio", target_os = "linux", target_env = "gnu"))]

use std::cell::Cell;
use std::ffi::{c_char, c_int, c_void};
use std::sync::atomic::{AtomicPtr, AtomicU64, Ordering};

use audio_core::{AudioProcessor, Params};
use live_audio::{
    BlockSize, EqSettings, GainDb, RING_CAPACITY_FRAMES, ReverbWet, Settings, WorkerLaunch,
    WorkerStatus, frame_ring, hrtf_factory, settings_queue,
};

static VIOLATIONS: AtomicU64 = AtomicU64::new(0);

thread_local! {
    // 実行ファイルの TLS で、const の初期値なので、参照で malloc を呼ばない。
    static ARMED: Cell<bool> = const { Cell::new(false) };
}

fn note() {
    if ARMED.try_with(Cell::get).unwrap_or(false) {
        VIOLATIONS.fetch_add(1, Ordering::Relaxed);
    }
}

unsafe extern "C" {
    fn __libc_malloc(size: usize) -> *mut c_void;
    fn __libc_calloc(count: usize, size: usize) -> *mut c_void;
    fn __libc_realloc(pointer: *mut c_void, size: usize) -> *mut c_void;
    fn __libc_memalign(alignment: usize, size: usize) -> *mut c_void;
    fn __libc_free(pointer: *mut c_void);
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

type MutexLock = unsafe extern "C" fn(*mut c_void) -> c_int;

/// glibc の `pthread_mutex_lock`。最初の呼び出しで調べて覚える。
static REAL_LOCK: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

fn real_lock() -> MutexLock {
    let mut found = REAL_LOCK.load(Ordering::Acquire);
    if found.is_null() {
        // RTLD_NEXT は -1。この実行ファイルより後の定義を引く。
        let next = std::ptr::without_provenance_mut(usize::MAX);
        // SAFETY: 名前は NUL で終わる定数。
        found = unsafe { dlsym(next, c"pthread_mutex_lock".as_ptr()) };
        assert!(!found.is_null(), "glibc の実体が見つからない");
        REAL_LOCK.store(found, Ordering::Release);
    }
    // SAFETY: dlsym が返したのは、この署名を持つ pthread_mutex_lock。
    unsafe { std::mem::transmute::<*mut c_void, MutexLock>(found) }
}

static LOCKS: AtomicU64 = AtomicU64::new(0);

/// SDK と C++ の mutex の取得を数える。Rust の `std` の Mutex は futex を直接使うので通らない。
///
/// # Safety
/// `mutex` は初期化した `pthread_mutex_t`。
// SAFETY: 名前を差し替え、同じ引数で glibc の実体へ渡す。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pthread_mutex_lock(mutex: *mut c_void) -> c_int {
    if ARMED.try_with(Cell::get).unwrap_or(false) {
        LOCKS.fetch_add(1, Ordering::Relaxed);
    }
    let real = real_lock();
    // SAFETY: 呼び出し側の契約をそのまま引き継ぐ。
    unsafe { real(mutex) }
}

/// # Safety
/// C の `malloc` と同じ。
// SAFETY: C の allocator の名前を差し替える。どれも同じ引数で glibc の実体へ渡す。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn malloc(size: usize) -> *mut c_void {
    note();
    // SAFETY: malloc と同じ契約。
    unsafe { __libc_malloc(size) }
}

/// # Safety
/// C の `calloc` と同じ。
// SAFETY: 上と同じ。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn calloc(count: usize, size: usize) -> *mut c_void {
    note();
    // SAFETY: calloc と同じ契約。
    unsafe { __libc_calloc(count, size) }
}

/// # Safety
/// `pointer` は null か、この allocator が返して未解放の領域。
// SAFETY: 上と同じ。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn realloc(pointer: *mut c_void, size: usize) -> *mut c_void {
    note();
    // SAFETY: 呼び出し側の契約をそのまま引き継ぐ。
    unsafe { __libc_realloc(pointer, size) }
}

/// # Safety
/// `pointer` は null か、この allocator が返して未解放の領域。
// SAFETY: 上と同じ。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn free(pointer: *mut c_void) {
    // null の解放は何もしない。
    if !pointer.is_null() {
        note();
    }
    // SAFETY: 呼び出し側の契約をそのまま引き継ぐ。
    unsafe { __libc_free(pointer) }
}

/// # Safety
/// C の `memalign` と同じ。
// SAFETY: 上と同じ。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memalign(alignment: usize, size: usize) -> *mut c_void {
    note();
    // SAFETY: memalign と同じ契約。
    unsafe { __libc_memalign(alignment, size) }
}

/// # Safety
/// C の `aligned_alloc` と同じ。
// SAFETY: 上と同じ。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn aligned_alloc(alignment: usize, size: usize) -> *mut c_void {
    note();
    // SAFETY: aligned_alloc と同じ契約。
    unsafe { __libc_memalign(alignment, size) }
}

/// # Safety
/// `out` は書き込める pointer。
// SAFETY: 上と同じ。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn posix_memalign(
    out: *mut *mut c_void,
    alignment: usize,
    size: usize,
) -> c_int {
    const EINVAL: c_int = 22;
    const ENOMEM: c_int = 12;
    note();
    if !alignment.is_power_of_two() || alignment < size_of::<*mut c_void>() {
        return EINVAL;
    }
    // SAFETY: 検査済みの alignment で glibc の memalign を呼ぶ。
    let pointer = unsafe { __libc_memalign(alignment, size) };
    if pointer.is_null() {
        return ENOMEM;
    }
    // SAFETY: 呼び出し側が書き込める pointer を渡す契約。
    unsafe { out.write(pointer) };
    0
}

#[test]
fn the_worker_loop_with_the_real_hrtf_does_not_allocate() {
    // SDK の中の確保が横取りできることを、prepare で確かめる。
    let mut probe = hrtf_factory()();
    ARMED.with(|armed| armed.set(true));
    probe.prepare(48_000, 256).expect("prepare");
    ARMED.with(|armed| armed.set(false));
    assert!(
        VIOLATIONS.swap(0, Ordering::Relaxed) > 0,
        "SDK の確保を数える"
    );
    drop(probe);
    // mutex の横取りが効くことも確かめる。
    let mutex = std::sync::Arc::new([0_u64; 8]);
    let mut storage = *mutex;
    ARMED.with(|armed| armed.set(true));
    // SAFETY: 全 0 は Linux の既定の初期化子で、解放しないまま 1 回だけ取得する。
    let status_code = unsafe { pthread_mutex_lock(storage.as_mut_ptr().cast()) };
    ARMED.with(|armed| armed.set(false));
    assert_eq!(status_code, 0, "取得できる");
    assert_eq!(LOCKS.swap(0, Ordering::Relaxed), 1, "mutex を数える");

    let capacity = std::num::NonZeroUsize::new(RING_CAPACITY_FRAMES).expect("0 でない");
    let (mut input_tx, input, _) = frame_ring(capacity);
    let (output, mut output_rx, _) = frame_ring::<[f32; 2]>(capacity);
    let (mut settings_tx, updates) = settings_queue();
    let status = std::sync::Arc::new(WorkerStatus::default());
    let mut worker = WorkerLaunch {
        factory: hrtf_factory(),
        input,
        output,
        block: BlockSize::Frames256,
        settings: Settings::default(),
        reverb: ReverbWet::new(0.15).expect("範囲内"),
        updates,
        status: std::sync::Arc::clone(&status),
    }
    .build()
    .expect("準備できる");

    for round in 0..2_000_u16 {
        if round % 3 == 0 {
            let position = Params {
                azimuth_deg: f32::from(round % 360),
                elevation_deg: f32::from(round % 90) - 45.0,
                distance_m: 1.0 + f32::from(round % 5),
            };
            settings_tx
                .send(Settings {
                    position,
                    input_gain: GainDb::new(-1.0).expect("範囲内"),
                    eq: EqSettings::new(f32::from(round % 13) - 6.0, 6.0).expect("範囲内"),
                    master_gain: GainDb::new(-2.0).expect("範囲内"),
                })
                .expect("有効");
        }
        input_tx.push((0..256_u16).map(|n| 0.3 * (f32::from(n) * 0.13).sin()));
        ARMED.with(|armed| armed.set(true));
        let processed = worker.run_available().expect("DSP");
        ARMED.with(|armed| armed.set(false));
        assert!(processed <= 2, "{processed}");
        output_rx.pop_or_silence(256, |_| {});
    }
    assert!(status.blocks() > 1_900, "{}", status.blocks());
    println!(
        "blocks={} worst_block={:?} mutex_locks={}",
        status.blocks(),
        status.worst_block_time(),
        LOCKS.load(Ordering::Relaxed)
    );
    assert_eq!(VIOLATIONS.load(Ordering::Relaxed), 0, "確保か解放がある");
    assert_eq!(LOCKS.load(Ordering::Relaxed), 0, "mutex の取得がある");
}
