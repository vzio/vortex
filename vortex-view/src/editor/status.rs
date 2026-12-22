use std::borrow::Cow;

use super::Severity;

/// The message at the bottom of the screen: what it says and how severe it is.
#[derive(Default)]
pub struct StatusLine {
    message: Option<(Cow<'static, str>, Severity)>,
}

impl StatusLine {
    /// Shows `message`, in place of the one shown.
    pub fn set(&mut self, message: Cow<'static, str>, severity: Severity) {
        self.message = Some((message, severity));
    }

    /// Takes the message away.
    pub fn clear(&mut self) {
        self.message = None;
    }

    /// The message shown, if any, with its severity.
    pub fn get(&self) -> Option<(&Cow<'static, str>, &Severity)> {
        self.message.as_ref().map(|(status, sev)| (status, sev))
    }

    /// Whether the message shown is an error.
    pub fn is_err(&self) -> bool {
        self.message
            .as_ref()
            .map(|(_, sev)| *sev == Severity::Error)
            .unwrap_or(false)
    }
}
