#[cfg(feature = "integration")]
mod test {
    mod helpers;

    use vortex_core::{syntax::config::AutoPairConfig, Selection};
    use vortex_term::config::Config;

    use indoc::indoc;

    use self::helpers::*;

    #[tokio::test(flavor = "multi_thread")]
    async fn hello_world() -> anyhow::Result<()> {
        test(("#[\n|]#", "ihello world<esc>", "hello world#[|\n]#")).await?;
        Ok(())
    }

    mod auto_pairs;
    mod change_lists;
    mod change_lists_live;
    mod codex;
    mod codex_animation_settings;
    mod codex_animations;
    mod codex_bibliography;
    mod codex_facts;
    mod codex_folio;
    mod codex_folios_index;
    mod codex_index;
    mod codex_minimap;
    mod codex_servers;
    mod codex_streaming;
    mod codex_submodules;
    mod command_line;
    mod commands;
    mod conflicts;
    mod counter_screen;
    mod dashboard;
    mod debug;
    mod diff_layout;
    mod editing_cost;
    mod explorer;
    #[allow(dead_code)]
    mod fake_lsp;
    mod features;
    mod file_history;
    mod folio_documents;
    mod folio_runs;
    mod git_log;
    mod goto_word;
    mod hex_view;
    mod history;
    mod hunks;
    mod inline_blame;
    mod language_theme;
    mod line_break_guard;
    mod line_history;
    mod macros;
    mod markdown_links;
    mod markdown_view;
    mod markdown_writing;
    mod menus;
    mod modes;
    mod move_lines;
    mod movement;
    mod palette;
    mod past_closing;
    mod past_insert;
    mod past_versions;
    mod paste_line_end;
    mod picker_modes;
    mod practice;
    mod practice_daily;
    mod practice_panel;
    mod repo_gen;
    mod screen_windows;
    mod screens_guard;
    mod selective_wrap;
    mod soft_wrap;
    mod splits;
    mod stale_buffers;
    mod terminal;
    mod terminal_popup;
    mod two_editors;
    mod uncommitted;
    mod watch;
    mod whitespace_fixes;
    mod whitespace_render;
    mod worktrees;
    mod x_empty_line;
    mod yank_place;
}
