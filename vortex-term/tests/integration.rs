/// The tests wait most of the time, for a program, a timer or the editor to be idle: they run on
/// twice as many threads as the machine has cores, unless `RUST_TEST_THREADS` or `--test-threads`
/// says how many. The test harness reads the variable when its `main` starts, hence a function the
/// loader calls before it.
#[cfg(all(feature = "integration", any(target_os = "linux", target_os = "macos")))]
mod threads {
    #[used]
    #[cfg_attr(target_os = "linux", link_section = ".init_array")]
    #[cfg_attr(target_os = "macos", link_section = "__DATA,__mod_init_func")]
    static BEFORE_MAIN: extern "C" fn() = {
        extern "C" fn set() {
            const NAME: &str = "RUST_TEST_THREADS";
            if std::env::var_os(NAME).is_none() {
                let cores = std::thread::available_parallelism().map_or(1, usize::from);
                std::env::set_var(NAME, (2 * cores).to_string());
            }
        }
        set
    };
}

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

    mod archive;
    mod auto_pairs;
    mod blame_commit;
    mod change_lists;
    mod change_lists_live;
    mod codex;
    mod codex_animation_settings;
    mod codex_animations;
    mod codex_aside;
    mod codex_atlas;
    mod codex_available;
    mod codex_beside;
    mod codex_bibliography;
    mod codex_cold;
    mod codex_does;
    mod codex_facts;
    mod codex_folio;
    mod codex_folios_index;
    mod codex_history;
    mod codex_index;
    mod codex_left_out;
    mod codex_list;
    mod codex_lives;
    mod codex_opening;
    mod codex_search;
    mod codex_servers;
    mod codex_streaming;
    mod codex_submodules;
    mod codex_tree;
    mod command_line;
    mod commands;
    mod commit_message;
    mod conflicts;
    mod counter_screen;
    mod dashboard;
    mod debug;
    mod diff_layout;
    mod diff_search;
    mod editing_cost;
    mod editing_fixes;
    mod explorer;
    #[allow(dead_code)]
    mod fake_lsp;
    mod features;
    mod file_history;
    mod folio_documents;
    mod folio_repin;
    mod folio_runs;
    mod git_log;
    mod git_log_rev;
    mod goto_word;
    mod hex_keys;
    mod hex_search;
    mod hex_view;
    mod history;
    mod hunks;
    mod inlay_hints;
    mod inline_blame;
    mod language_theme;
    mod large_files;
    mod line_break_guard;
    mod line_history;
    mod macros;
    mod markdown_links;
    mod markdown_view;
    mod markdown_writing;
    mod menus;
    mod merge_parents;
    mod modes;
    mod move_lines;
    mod movement;
    mod packaging;
    mod palette;
    mod past_closing;
    mod past_insert;
    mod past_versions;
    mod paste_line_end;
    mod picker_modes;
    mod practice;
    mod practice_daily;
    mod practice_panel;
    mod quit_servers;
    mod random_keys;
    mod repo_gen;
    mod screen_windows;
    mod screens_guard;
    mod selective_wrap;
    mod slow_disk;
    mod smooth_scrolling;
    mod soft_wrap;
    mod splits;
    mod stage_lines;
    mod stale_buffers;
    mod terminal;
    mod terminal_line;
    mod terminal_popup;
    mod two_editors;
    mod uncommitted;
    mod watch;
    mod whitespace_fixes;
    mod whitespace_render;
    mod workspace_config;
    mod worktrees;
    mod x_empty_line;
    mod yank_place;
}
