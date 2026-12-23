/** `set_parameters` の送信間隔（ミリ秒）。最大 30Hz。 */
export const PARAMETER_INTERVAL_MS = 1000 / 30;

/**
 * `send` を最大で `intervalMs` に 1 回にする。間隔の中の値は捨て、最新の値だけを間隔の終わりに送る。
 */
export function latestThrottle<T>(send: (value: T) => void, intervalMs: number) {
  let sentAt = Number.NEGATIVE_INFINITY;
  let latest: T;
  let timer: ReturnType<typeof setTimeout> | undefined;

  function flush() {
    timer = undefined;
    sentAt = performance.now();
    send(latest);
  }

  return {
    push(value: T) {
      latest = value;
      if (timer !== undefined) {
        return;
      }
      const wait = sentAt + intervalMs - performance.now();
      if (wait <= 0) {
        flush();
      } else {
        // 端数は切り上げて、間隔が上限より短くならないようにする。
        timer = setTimeout(flush, Math.ceil(wait));
      }
    },
    /** 予約した送信を取りやめる。 */
    cancel() {
      clearTimeout(timer);
      timer = undefined;
    },
  };
}
