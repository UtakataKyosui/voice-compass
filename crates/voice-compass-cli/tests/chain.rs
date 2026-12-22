//! 共通 DSP chain を通すファイル変換（Issue #74）。HRTF があればそれを、なければ代替を使う。

use std::path::Path;

use audio_core::Params;
use audio_io::Overwrite;
use effects::{ChainSettings, GainDb, REVERB_TAIL_FRAMES, ReverbWet};
use voice_compass_cli::convert::TailMode;
use voice_compass_cli::engine::TestEnginePolicy;
use voice_compass_cli::job::{Placement, Request, render_file, render_file_with_chain};

fn write_mono(path: &Path, samples: &[f32]) {
    let bytes = audio_core::fixtures::encode_wav_f32(samples).expect("作れる");
    std::fs::write(path, bytes).expect("書ける");
}

/// stereo の float32 WAV の sample を interleaved で返す。
fn read_stereo(path: &Path) -> Vec<f32> {
    let bytes = std::fs::read(path).expect("読める");
    let data = bytes
        .windows(4)
        .position(|w| w == b"data")
        .expect("data chunk");
    bytes[data + 8..]
        .chunks(4)
        .map(|c| f32::from_le_bytes(c.try_into().expect("4 byte")))
        .collect()
}

fn request(dir: &Path, output: &str) -> Request {
    Request {
        input: dir.join("in.wav"),
        output: dir.join(output),
        placement: Placement::Fixed(Params {
            azimuth_deg: 45.0,
            elevation_deg: 0.0,
            distance_m: 1.0,
        }),
        tail: TailMode::Preserve,
        gain: GainDb::default(),
        overwrite: Overwrite::Deny,
        engine_policy: TestEnginePolicy::Allow,
    }
}

/// E-02 の距離 gain `min(1, 1/distance_m)` は HRTF の processor が掛ける。chain は段を足さないので、
/// chain を通しても 1 回だけ掛かり、2m の出力は 1m の半分（2 回掛かると 1/4）になる。
#[test]
fn distance_gain_is_applied_once_through_the_chain() {
    let dir = tempfile::tempdir().expect("作れる");
    let mut input = vec![0.0; 5000];
    input[0] = 0.25;
    input[2000] = -0.25;
    write_mono(&dir.path().join("in.wav"), &input);

    let render = |distance_m: f32, output: &str| {
        let mut request = request(dir.path(), output);
        request.placement = Placement::Fixed(Params {
            azimuth_deg: 45.0,
            elevation_deg: 0.0,
            distance_m,
        });
        render_file_with_chain(&request, &ChainSettings::default()).expect("変換");
        read_stereo(&request.output)
    };
    let near = render(1.0, "near.wav");
    let far = render(2.0, "far.wav");

    assert_eq!(near.len(), far.len(), "sample 数");
    assert!(near.iter().any(|v| v.abs() > 0.01), "無音でない");
    assert!(
        near.iter()
            .zip(&far)
            .all(|(n, f)| (n * 0.5 - f).abs() <= 1e-6),
        "2m は 1m の半分"
    );
}

/// limiter の先読みは出力の時間軸から補償する。ceiling 以下の信号では chain の有無で変わらない。
#[test]
fn lookahead_is_compensated_in_offline_rendering() {
    let dir = tempfile::tempdir().expect("作れる");
    let mut input = vec![0.0; 5000];
    input[0] = 0.5;
    input[2000] = -0.5;
    write_mono(&dir.path().join("in.wav"), &input);

    let plain = render_file(&request(dir.path(), "plain.wav")).expect("変換");
    let settings = ChainSettings {
        master_gain: GainDb::default(),
        ..ChainSettings::default()
    };
    let chain = render_file_with_chain(&request(dir.path(), "chain.wav"), &settings).expect("変換");

    assert_eq!(chain.lengths, plain.lengths, "長さは変わらない");
    let a = read_stereo(&dir.path().join("plain.wav"));
    let b = read_stereo(&dir.path().join("chain.wav"));
    assert_eq!(a.len(), b.len(), "sample 数");
    assert!(
        a.iter().zip(&b).all(|(x, y)| (x - y).abs() <= 1e-6),
        "インパルス位置と値が同じ"
    );
}

/// reverb の 2 秒の tail を含むファイル変換が、flush の上限に掛からない。
#[test]
fn reverb_tail_is_rendered_to_the_end() {
    let dir = tempfile::tempdir().expect("作れる");
    let mut input = vec![0.0; 1000];
    input[0] = 0.5;
    write_mono(&dir.path().join("in.wav"), &input);
    let plain = render_file(&request(dir.path(), "plain.wav")).expect("変換");
    let settings = ChainSettings {
        reverb: ReverbWet::new(0.15).expect("範囲内"),
        ..ChainSettings::default()
    };
    let reverbed =
        render_file_with_chain(&request(dir.path(), "reverb.wav"), &settings).expect("変換");
    let tail = u64::try_from(REVERB_TAIL_FRAMES).expect("u64");
    assert_eq!(
        reverbed.lengths.tail_frames,
        plain.lengths.tail_frames + tail,
        "HRTF の tail に 2 秒を足す"
    );
}
