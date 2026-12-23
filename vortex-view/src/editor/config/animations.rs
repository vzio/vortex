//! The animations of the editor's own windows.

use serde::{Deserialize, Serialize};

use crate::animations::Animation;

/// The editor's animations, each `"auto"` (on where [`crate::animations::fit`] says they belong),
/// `true` or `false`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", default, deny_unknown_fields)]
pub struct AnimationsConfig {
    /// Page and half-page scrolls glide instead of jumping.
    pub scroll: Animation,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsing() {
        let parse = |text: &str| toml::from_str::<AnimationsConfig>(text);
        assert_eq!(parse("").unwrap().scroll, Animation::Auto);
        assert_eq!(parse("scroll = \"auto\"").unwrap().scroll, Animation::Auto);
        assert_eq!(parse("scroll = false").unwrap().scroll, Animation::Off);
        assert_eq!(parse("scroll = true").unwrap().scroll, Animation::On);
        assert!(parse("scroll = \"sometimes\"").is_err());
        assert!(parse("other = true").is_err());
    }
}
