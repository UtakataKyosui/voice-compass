//! 時刻の整形。標準ライブラリだけで UTC の RFC 3339 にする。

/// UNIX 時刻（秒）を `YYYY-MM-DDTHH:MM:SSZ`（UTC）にする。グレゴリオ暦（proleptic）。
#[must_use]
pub fn format_rfc3339_utc(unix_secs: u64) -> String {
    let days = unix_secs / 86_400;
    let rem = unix_secs % 86_400;
    // days は 0 以上で、u64 の範囲を超える年は扱わない（4e11 年）。
    // Howard Hinnant の civil_from_days。0000-03-01 を起点にする。
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3_600,
        rem % 3_600 / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use super::format_rfc3339_utc;

    #[test]
    fn formats_known_instants() {
        assert_eq!(format_rfc3339_utc(0), "1970-01-01T00:00:00Z", "epoch");
        assert_eq!(
            format_rfc3339_utc(1_700_000_000),
            "2023-11-14T22:13:20Z",
            "2023"
        );
        assert_eq!(
            format_rfc3339_utc(951_782_400),
            "2000-02-29T00:00:00Z",
            "閏日"
        );
        assert_eq!(
            format_rfc3339_utc(951_868_800),
            "2000-03-01T00:00:00Z",
            "閏日の翌日"
        );
        assert_eq!(
            format_rfc3339_utc(4_102_444_799),
            "2099-12-31T23:59:59Z",
            "年末"
        );
    }
}
