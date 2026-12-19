//! Where animations belong (fork feature), and the toggle every animation's setting uses.

use serde::{Deserialize, Deserializer, Serialize};

/// Whether animations (and other moving decoration) fit where `vx` runs, with the environment
/// read by `var`: not under SSH (`SSH_CONNECTION`, `SSH_TTY` or `SSH_CLIENT` set and non-empty),
/// where every frame crosses the network, nor on the Linux console (`TERM` exactly `linux`).
///
/// This is the one definition of a place where animations don't belong, used by the
/// dashboard's startup and by every animation's `"auto"`.
pub fn fit(var: impl Fn(&str) -> Option<String>) -> bool {
    let set = |name: &str| var(name).is_some_and(|value| !value.is_empty());
    let ssh = ["SSH_CONNECTION", "SSH_TTY", "SSH_CLIENT"]
        .into_iter()
        .any(set);
    let console = var("TERM").as_deref() == Some("linux");
    !ssh && !console
}

/// [`fit`] with the real environment.
pub fn fit_here() -> bool {
    fit(|name| std::env::var(name).ok())
}

/// An animation's setting: `"auto"`, `true` or `false`.
#[derive(Debug, Copy, Clone, Default, PartialEq, Eq)]
pub enum Animation {
    /// On where [`fit`] says animations belong.
    #[default]
    Auto,
    On,
    Off,
}

impl Animation {
    /// Whether the animation runs, with the environment read by `var`.
    pub fn on(self, var: impl Fn(&str) -> Option<String>) -> bool {
        match self {
            Self::On => true,
            Self::Off => false,
            Self::Auto => fit(var),
        }
    }

    /// Whether the animation runs, in the real environment.
    pub fn is_on(self) -> bool {
        match self {
            Self::On => true,
            Self::Off => false,
            Self::Auto => fit_here(),
        }
    }
}

impl From<bool> for Animation {
    fn from(on: bool) -> Self {
        if on {
            Self::On
        } else {
            Self::Off
        }
    }
}

impl Serialize for Animation {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Auto => serializer.serialize_str("auto"),
            Self::On => serializer.serialize_bool(true),
            Self::Off => serializer.serialize_bool(false),
        }
    }
}

impl<'de> Deserialize<'de> for Animation {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Bool(bool),
            Text(String),
        }
        match Raw::deserialize(deserializer)? {
            Raw::Bool(on) => Ok(on.into()),
            Raw::Text(text) if text == "auto" => Ok(Self::Auto),
            // `:set` hands a value over a string setting as text.
            Raw::Text(text) if text == "true" => Ok(Self::On),
            Raw::Text(text) if text == "false" => Ok(Self::Off),
            Raw::Text(text) => Err(serde::de::Error::custom(format!(
                "animation: expected true, false or \"auto\", found \"{text}\""
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_string())
        }
    }

    #[test]
    fn fit_by_situation() {
        assert!(fit(env(&[("TERM", "xterm-256color")])));
        assert!(fit(env(&[])));
        for ssh in ["SSH_CONNECTION", "SSH_TTY", "SSH_CLIENT"] {
            assert!(
                !fit(env(&[(ssh, "10.0.0.1 22"), ("TERM", "xterm")])),
                "{ssh}"
            );
        }
        // an empty variable is not set
        assert!(fit(env(&[("SSH_TTY", "")])));
        assert!(!fit(env(&[("TERM", "linux")])));
        // any other terminal name is fine: no list of names
        assert!(fit(env(&[("TERM", "linux-something")])));
        assert!(fit(env(&[("TERM", "dumb-but-local")])));
    }

    #[test]
    fn on_by_setting() {
        for ssh in ["SSH_CONNECTION", "SSH_TTY", "SSH_CLIENT"] {
            assert!(!Animation::Auto.on(env(&[(ssh, "x")])), "{ssh}");
            assert!(Animation::On.on(env(&[(ssh, "x")])), "{ssh}");
        }
        assert!(!Animation::Auto.on(env(&[("TERM", "linux")])));
        assert!(Animation::Auto.on(env(&[("TERM", "xterm")])));
        assert!(Animation::Auto.on(env(&[])));
        assert!(Animation::On.on(env(&[("TERM", "linux")])));
        assert!(!Animation::Off.on(env(&[])));
        assert_eq!(Animation::default(), Animation::Auto);
    }

    #[test]
    fn parsing() {
        #[derive(Deserialize)]
        struct Config {
            a: Animation,
        }
        let parse = |text: &str| toml::from_str::<Config>(text).map(|config| config.a);
        assert_eq!(parse("a = true").unwrap(), Animation::On);
        assert_eq!(parse("a = false").unwrap(), Animation::Off);
        assert_eq!(parse("a = \"auto\"").unwrap(), Animation::Auto);
        let error = parse("a = \"sometimes\"").unwrap_err().to_string();
        assert!(error.contains("true, false or \"auto\""), "{error}");
        assert_eq!(Animation::from(true), Animation::On);
        assert_eq!(Animation::from(false), Animation::Off);
    }
}
