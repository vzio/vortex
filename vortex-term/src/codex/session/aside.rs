//! Which files and folders stand aside in Codex by their paths, as the settings say.

use std::sync::Arc;

use vortex_codex::rules::Rules;
use vortex_view::Editor;

/// The settings' patterns, for the model.
pub fn rules(editor: &Editor) -> Arc<Rules> {
    let config = editor.config();
    let mut lists: Vec<&[String]> = Vec::new();
    lists.push(&config.codex.tests);
    // an empty list matches nothing
    lists.retain(|list| !list.is_empty());
    Arc::new(Rules::new(&lists))
}
