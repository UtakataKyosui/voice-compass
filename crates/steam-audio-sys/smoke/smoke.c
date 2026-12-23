/*
 * Steam Audio 4.8.1 の binaural effect の smoke（docs/spikes/steam-audio-arm64.md 6.4）。
 *
 * 48 kHz / 1024 frames で、初期化、無音、インパルス、tail、解放を順に実行し、
 * 各 API の戻り値と出力の peak を標準出力に書く。1 つでも失敗すれば終了コード 1。
 *
 * 判定に使う HRTF 補間はアプリと同じ NEAREST。音源は右に置き、右耳の peak が
 * 左耳より先にあること（耳間時間差の符号）も確かめる。
 * BILINEAR の peak 位置は info 行に記録するだけで判定に使わない。4.8.1 は arm64 で
 * BILINEAR の ITD が 0 になる（ValveSoftware/steam-audio #581）。SDK を上げたときに
 * この行で修正に気づける。
 * Embree device の作成は判定に使わない参考情報（本アプリは Embree を使わない）。
 */
#include <math.h>
#include <stdio.h>
#include <string.h>

#include <phonon.h>

#define SMOKE_RATE_HZ 48000
#define SMOKE_FRAMES 1024
/* 無音とみなす絶対値の上限（Epic #14 の回帰基準と同じ）。 */
#define SMOKE_SILENCE 1e-7f
/* GetTail が完了を返さないときに打ち切る回数。 */
#define SMOKE_MAX_TAIL_CALLS 1000

typedef struct {
    float left;
    float right;
    int finite;
    /* 絶対値が最大の frame。 */
    int left_at;
    int right_at;
} Peak;

static int check(const char *name, IPLerror status)
{
    printf("%s: status=%d (%s)\n", name, (int)status,
           status == IPL_STATUS_SUCCESS ? "IPL_STATUS_SUCCESS" : "失敗");
    return status == IPL_STATUS_SUCCESS;
}

static Peak measure(const float *left, const float *right)
{
    Peak peak = {0.0f, 0.0f, 1, 0, 0};
    for (int i = 0; i < SMOKE_FRAMES; i++) {
        if (!isfinite(left[i]) || !isfinite(right[i])) {
            peak.finite = 0;
            continue;
        }
        if (fabsf(left[i]) > peak.left) {
            peak.left = fabsf(left[i]);
            peak.left_at = i;
        }
        if (fabsf(right[i]) > peak.right) {
            peak.right = fabsf(right[i]);
            peak.right_at = i;
        }
    }
    return peak;
}

static int expect(const char *name, int ok)
{
    printf("check %s: %s\n", name, ok ? "ok" : "NG");
    return ok;
}

static int run_effect(IPLHRTF hrtf, IPLBinauralEffect effect)
{
    static float input[SMOKE_FRAMES];
    static float left[SMOKE_FRAMES];
    static float right[SMOKE_FRAMES];
    float *input_channels[1] = {input};
    float *output_channels[2] = {left, right};
    IPLAudioBuffer in = {1, SMOKE_FRAMES, input_channels};
    IPLAudioBuffer out = {2, SMOKE_FRAMES, output_channels};
    int ok = 1;

    IPLBinauralEffectParams params;
    memset(&params, 0, sizeof params);
    params.direction.x = 1.0f; /* 右 */
    params.interpolation = IPL_HRTFINTERPOLATION_NEAREST;
    params.spatialBlend = 1.0f;
    params.hrtf = hrtf;

    iplBinauralEffectApply(effect, &params, &in, &out);
    Peak silence = measure(left, right);
    printf("silence: peak_l=%.9g peak_r=%.9g\n", silence.left, silence.right);
    ok &= expect("無音入力の出力が有限で無音",
                 silence.finite && silence.left <= SMOKE_SILENCE && silence.right <= SMOKE_SILENCE);

    input[0] = 1.0f;
    iplBinauralEffectApply(effect, &params, &in, &out);
    Peak impulse = measure(left, right);
    printf("impulse: peak_l=%.9g peak_r=%.9g\n", impulse.left, impulse.right);
    ok &= expect("インパルス入力の出力が有限で左右とも非ゼロ",
                 impulse.finite && impulse.left > SMOKE_SILENCE && impulse.right > SMOKE_SILENCE);
    printf("itd nearest: peak_at_l=%d peak_at_r=%d frames=%d\n", impulse.left_at,
           impulse.right_at, impulse.left_at - impulse.right_at);
    ok &= expect("右の音源は右耳の peak が先（NEAREST の ITD の符号）",
                 impulse.right_at < impulse.left_at);

    int tail_size = (int)iplBinauralEffectGetTailSize(effect);
    printf("GetTailSize: %d\n", tail_size);
    ok &= expect("GetTailSize が 0 より大きい", tail_size > 0);

    int calls = 0;
    int finite = 1;
    IPLAudioEffectState state = IPL_AUDIOEFFECTSTATE_TAILREMAINING;
    while (state != IPL_AUDIOEFFECTSTATE_TAILCOMPLETE && calls < SMOKE_MAX_TAIL_CALLS) {
        state = iplBinauralEffectGetTail(effect, &out);
        finite &= measure(left, right).finite;
        calls++;
    }
    printf("GetTail: calls=%d\n", calls);
    ok &= expect("GetTail が TAILCOMPLETE に達し出力が有限",
                 state == IPL_AUDIOEFFECTSTATE_TAILCOMPLETE && finite);

    /* 記録だけ。同じインパルスを BILINEAR で処理して peak 位置を残す。 */
    iplBinauralEffectReset(effect);
    params.interpolation = IPL_HRTFINTERPOLATION_BILINEAR;
    iplBinauralEffectApply(effect, &params, &in, &out);
    Peak bilinear = measure(left, right);
    printf("info itd bilinear: peak_at_l=%d peak_at_r=%d frames=%d peak_l=%.9g peak_r=%.9g"
           "（判定に使わない）\n",
           bilinear.left_at, bilinear.right_at, bilinear.left_at - bilinear.right_at,
           bilinear.left, bilinear.right);
    return ok;
}

static void report_embree(IPLContext context)
{
    IPLEmbreeDevice device = NULL;
    IPLerror status = iplEmbreeDeviceCreate(context, NULL, &device);
    printf("info iplEmbreeDeviceCreate: status=%d（判定に使わない。本アプリは Embree を使わない）\n",
           (int)status);
    if (status == IPL_STATUS_SUCCESS) {
        iplEmbreeDeviceRelease(&device);
    }
}

int main(void)
{
#if defined(__aarch64__)
    const char *arch = "arm64";
#elif defined(__x86_64__)
    const char *arch = "x86_64";
#else
    const char *arch = "unknown";
#endif
    printf("binary_arch: %s\n", arch);

    IPLContextSettings context_settings;
    memset(&context_settings, 0, sizeof context_settings);
    context_settings.version = STEAMAUDIO_VERSION;
    context_settings.simdLevel = IPL_SIMDLEVEL_AVX2;
    IPLContext context = NULL;
    if (!check("iplContextCreate", iplContextCreate(&context_settings, &context))) {
        return 1;
    }

    IPLAudioSettings audio_settings = {SMOKE_RATE_HZ, SMOKE_FRAMES};
    IPLHRTFSettings hrtf_settings;
    memset(&hrtf_settings, 0, sizeof hrtf_settings);
    hrtf_settings.type = IPL_HRTFTYPE_DEFAULT;
    hrtf_settings.volume = 1.0f;
    IPLHRTF hrtf = NULL;
    if (!check("iplHRTFCreate",
               iplHRTFCreate(context, &audio_settings, &hrtf_settings, &hrtf))) {
        iplContextRelease(&context);
        return 1;
    }

    IPLBinauralEffectSettings effect_settings = {hrtf};
    IPLBinauralEffect effect = NULL;
    if (!check("iplBinauralEffectCreate",
               iplBinauralEffectCreate(context, &audio_settings, &effect_settings, &effect))) {
        iplHRTFRelease(&hrtf);
        iplContextRelease(&context);
        return 1;
    }

    int ok = run_effect(hrtf, effect);
    report_embree(context);

    iplBinauralEffectRelease(&effect);
    iplHRTFRelease(&hrtf);
    iplContextRelease(&context);
    printf("release: ok\n");
    printf("smoke: %s\n", ok ? "PASS" : "FAIL");
    return ok ? 0 : 1;
}
