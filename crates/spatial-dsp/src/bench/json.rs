//! 依存を増やさないための最小の JSON 組み立て。出力専用で、parser は持たない。
//! NaN と無限大は JSON で表せないので、書き出しのときにエラーにする。

use core::fmt::{self, Write as _};

/// JSON の値。object は挿入順を保つ。
#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    /// `null`。
    Null,
    /// 真偽値。
    Bool(bool),
    /// 符号なし整数。
    UInt(u64),
    /// 浮動小数点数。書き出しのとき finite であること。
    Num(f64),
    /// 文字列。
    Str(String),
    /// 配列。
    Arr(Vec<Json>),
    /// object。key は重複させないこと（検査しない）。
    Obj(Vec<(String, Json)>),
}

/// 書き出しのエラー。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonError {
    /// NaN または無限大の数値を含む。
    NonFiniteNumber,
}

impl fmt::Display for JsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("JSON に NaN または無限大は書けない")
    }
}

impl std::error::Error for JsonError {}

impl Json {
    /// 文字列の値。
    #[must_use]
    pub fn str(text: impl Into<String>) -> Self {
        Self::Str(text.into())
    }

    /// 符号なし整数の配列。
    #[must_use]
    pub fn uints(values: &[u64]) -> Self {
        Self::Arr(values.iter().map(|v| Self::UInt(*v)).collect())
    }

    /// `usize` を `UInt` にする（`u64` に収まらなければ `u64::MAX`）。
    #[must_use]
    pub fn size(value: usize) -> Self {
        Self::UInt(u64::try_from(value).unwrap_or(u64::MAX))
    }

    /// 空の object。
    #[must_use]
    pub const fn object() -> Self {
        Self::Obj(Vec::new())
    }

    /// object に key を足す（`self` が object のときだけ。ほかの型なら何もしない）。
    #[must_use]
    pub fn with(mut self, key: &str, value: Self) -> Self {
        if let Self::Obj(entries) = &mut self {
            entries.push((key.to_owned(), value));
        }
        self
    }

    /// 取得できない可能性のある項目を足す。値があれば `key` に、なければ `key: null` と
    /// `key_unavailable_reason: 理由` を足す。
    #[must_use]
    pub fn with_optional(self, key: &str, value: Result<Self, String>) -> Self {
        match value {
            Ok(v) => self.with(key, v),
            Err(reason) => self
                .with(key, Self::Null)
                .with(&format!("{key}_unavailable_reason"), Self::Str(reason)),
        }
    }

    /// 文字列に書き出す（compact）。
    ///
    /// # Errors
    /// NaN または無限大の数値を含むとき `NonFiniteNumber`。
    pub fn render(&self) -> Result<String, JsonError> {
        let mut out = String::new();
        self.write_into(&mut out)?;
        Ok(out)
    }

    fn write_into(&self, out: &mut String) -> Result<(), JsonError> {
        match self {
            Self::Null => out.push_str("null"),
            Self::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Self::UInt(n) => out.push_str(&n.to_string()),
            Self::Num(x) => {
                if !x.is_finite() {
                    return Err(JsonError::NonFiniteNumber);
                }
                // f64 の Display は指数表記を使わず、JSON の number として有効。
                out.push_str(&x.to_string());
            }
            Self::Str(s) => write_string(s, out),
            Self::Arr(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    item.write_into(out)?;
                }
                out.push(']');
            }
            Self::Obj(entries) => {
                out.push('{');
                for (i, (key, value)) in entries.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write_string(key, out);
                    out.push(':');
                    value.write_into(out)?;
                }
                out.push('}');
            }
        }
        Ok(())
    }
}

fn write_string(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_nested_values_in_insertion_order() {
        let value = Json::object().with("b", Json::UInt(1)).with(
            "a",
            Json::Arr(vec![Json::Null, Json::Bool(true), Json::Num(0.5)]),
        );
        assert_eq!(
            value.render().as_deref(),
            Ok(r#"{"b":1,"a":[null,true,0.5]}"#),
            "順序"
        );
    }

    #[test]
    fn escapes_strings() {
        let value = Json::str("a\"b\\c\n\t\u{1}日本");
        assert_eq!(
            value.render().as_deref(),
            Ok(r#""a\"b\\c\n\t\u0001日本""#),
            "エスケープ"
        );
    }

    #[test]
    fn rejects_non_finite_numbers() {
        for x in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let value = Json::Arr(vec![Json::Num(x)]);
            assert_eq!(value.render(), Err(JsonError::NonFiniteNumber), "{x}");
        }
    }

    #[test]
    fn unavailable_items_become_null_with_reason() {
        let value = Json::object()
            .with_optional("cpu", Ok(Json::str("x")))
            .with_optional("power", Err("電源情報なし".to_owned()));
        assert_eq!(
            value.render().as_deref(),
            Ok(r#"{"cpu":"x","power":null,"power_unavailable_reason":"電源情報なし"}"#),
            "null と理由"
        );
    }

    #[test]
    fn small_floats_do_not_use_exponent() {
        assert_eq!(
            Json::Num(1e-7).render().as_deref(),
            Ok("0.0000001"),
            "指数表記なし"
        );
    }
}
