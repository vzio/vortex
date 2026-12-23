use std::sync::Arc;

use crate::{language_theme::LanguageThemes, theme};

/// What the editor needs besides the theme it shows: the loader the themes come from, the theme
/// a preview replaced and the themes of the languages.
pub struct Themes {
    /// Where the themes are loaded from.
    pub loader: Arc<theme::Loader>,
    /// Used for theme previews. We store the current theme here,
    /// and if previewing is cancelled, we can return to it.
    pub(crate) previewed_over: Option<theme::Theme>,
    /// The languages' themes: the main theme while one is shown, the themes loaded.
    pub languages: LanguageThemes,
    /// Whether the terminal shows true colors, as far as it says.
    pub true_color: bool,
}

impl Themes {
    pub fn new(loader: Arc<theme::Loader>) -> Self {
        Self {
            loader,
            previewed_over: None,
            languages: Default::default(),
            true_color: false,
        }
    }

    /// Whether a theme is being previewed.
    pub fn previewing(&self) -> bool {
        self.previewed_over.is_some()
    }
}
