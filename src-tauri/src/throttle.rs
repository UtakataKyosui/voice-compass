//! event の送信頻度の上限（e05-desktop-ui の D3）。
//!
//! 間引きは `desktop_shell` の非リアルタイムのスレッドで行う。音声 callback からは呼ばない。

use std::time::{Duration, Instant};

/// `render_progress` の最小間隔（最大 10Hz）。完了、取消、失敗は間引かない。
pub const RENDER_PROGRESS_INTERVAL: Duration = Duration::from_millis(100);
/// `levels` の最小間隔（最大 20Hz）。
pub const LEVELS_INTERVAL: Duration = Duration::from_millis(50);

/// 前回通してから `interval` が経つまで通さない。
#[derive(Debug)]
pub struct Throttle {
    interval: Duration,
    last: Option<Instant>,
}

impl Throttle {
    /// 最初の 1 回は必ず通す。
    #[must_use]
    pub const fn new(interval: Duration) -> Self {
        Self {
            interval,
            last: None,
        }
    }

    /// `now` に送ってよければ `true` を返し、その時刻を覚える。
    pub fn admit(&mut self, now: Instant) -> bool {
        let open = self
            .last
            .is_none_or(|last| now.saturating_duration_since(last) >= self.interval);
        if open {
            self.last = Some(now);
        }
        open
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{LEVELS_INTERVAL, RENDER_PROGRESS_INTERVAL, Throttle};

    /// 1ms ごとに 1 秒間呼んだときに通る回数。
    fn admitted_in_one_second(interval: Duration) -> usize {
        let start = Instant::now();
        let mut throttle = Throttle::new(interval);
        (0..1000)
            .filter(|&ms| throttle.admit(start + Duration::from_millis(ms)))
            .count()
    }

    #[test]
    fn progress_is_at_most_10_hz_and_levels_at_most_20_hz() {
        assert_eq!(admitted_in_one_second(RENDER_PROGRESS_INTERVAL), 10, "10Hz");
        assert_eq!(admitted_in_one_second(LEVELS_INTERVAL), 20, "20Hz");
    }

    #[test]
    fn the_interval_is_measured_from_the_last_admitted_event() {
        let start = Instant::now();
        let mut throttle = Throttle::new(LEVELS_INTERVAL);
        let at = |ms| start + Duration::from_millis(ms);
        assert!(throttle.admit(at(0)), "最初は通す");
        assert!(!throttle.admit(at(49)), "間隔の前は通さない");
        assert!(throttle.admit(at(70)), "間隔の後は通す");
        assert!(!throttle.admit(at(119)), "直近に通した時刻から数える");
        assert!(throttle.admit(at(120)), "ちょうどは通す");
    }
}
