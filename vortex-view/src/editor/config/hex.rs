//! The options of the hex view.

use serde::{de::Error as _, Deserialize, Deserializer, Serialize, Serializer};

/// How many bytes a row of the hex view holds at most. A window too narrow for them holds a
/// smaller power of two, so that offsets stay round.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BytesPerRow {
    /// As many as fit, up to 32.
    #[default]
    Auto,
    Eight,
    Sixteen,
    ThirtyTwo,
    SixtyFour,
}

impl BytesPerRow {
    /// The most bytes a row of hex digits holds. A row of bits, four times as wide, holds at
    /// most half as many.
    pub fn most(self) -> usize {
        match self {
            BytesPerRow::Eight => 8,
            BytesPerRow::Sixteen => 16,
            BytesPerRow::Auto | BytesPerRow::ThirtyTwo => 32,
            BytesPerRow::SixtyFour => 64,
        }
    }
}

impl Serialize for BytesPerRow {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            BytesPerRow::Auto => serializer.serialize_str("auto"),
            number => serializer.serialize_u64(number.most() as u64),
        }
    }
}

impl<'de> Deserialize<'de> for BytesPerRow {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // (`:set` hands a number over as text while the setting is "auto")
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Written {
            Number(i64),
            Word(String),
        }
        let text = match Written::deserialize(deserializer)? {
            Written::Number(number) => number.to_string(),
            Written::Word(word) => word,
        };
        Ok(match text.as_str() {
            "auto" => BytesPerRow::Auto,
            "8" => BytesPerRow::Eight,
            "16" => BytesPerRow::Sixteen,
            "32" => BytesPerRow::ThirtyTwo,
            "64" => BytesPerRow::SixtyFour,
            other => {
                return Err(D::Error::custom(format!(
                    "bytes-per-row is \"auto\", 8, 16, 32 or 64, not {other}"
                )))
            }
        })
    }
}

/// `[editor.hex]`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", default, deny_unknown_fields)]
pub struct HexConfig {
    /// Bytes in a row of the hex view. Defaults to `auto`.
    pub bytes_per_row: BytesPerRow,
}

#[cfg(test)]
mod test {
    use super::*;

    fn parse(text: &str) -> Result<BytesPerRow, String> {
        toml::from_str::<HexConfig>(text)
            .map(|config| config.bytes_per_row)
            .map_err(|err| err.to_string())
    }

    #[test]
    fn hex_bytes_per_row_takes_auto_and_powers_of_two() {
        assert_eq!(parse(""), Ok(BytesPerRow::Auto));
        assert_eq!(parse("bytes-per-row = \"auto\""), Ok(BytesPerRow::Auto));
        assert_eq!(parse("bytes-per-row = 8"), Ok(BytesPerRow::Eight));
        assert_eq!(parse("bytes-per-row = 64"), Ok(BytesPerRow::SixtyFour));
        assert_eq!(parse("bytes-per-row = \"16\""), Ok(BytesPerRow::Sixteen));
        for wrong in ["4", "20", "128", "-8", "\"wide\""] {
            let err = parse(&format!("bytes-per-row = {wrong}")).unwrap_err();
            assert!(err.contains("8, 16, 32 or 64"), "{wrong}: {err}");
        }
    }
}
