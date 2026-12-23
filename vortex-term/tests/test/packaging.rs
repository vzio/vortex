//! What a package and the command line of `vx` offer: the files of the `.deb`, `--help`,
//! `--health` and building a grammar.

use std::{path::Path, process::Command};

/// `vx` with a home of its own, so that no configuration of this machine is read.
fn vx(home: &Path, args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_vx"))
        .args(args)
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_CACHE_HOME", home.join("cache"))
        // the first runtime directory, the one `--grammar build` writes to, is its sibling
        .env("CARGO_MANIFEST_DIR", home.join("crate"))
        .env_remove("TMUX")
        .env_remove("VORTEX_RUNTIME")
        .output()
        .unwrap();
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

#[test]
fn help_lists_wait() {
    let home = tempfile::tempdir().unwrap();
    let help = vx(home.path(), &["--help"]);
    assert!(help.contains("--wait"), "{help}");
}

#[test]
fn health_links_to_the_documentation_of_vortex() {
    let home = tempfile::tempdir().unwrap();
    let config = home.path().join("config/vortex");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(
        config.join("config.toml"),
        "[editor]\nclipboard-provider = \"none\"\n",
    )
    .unwrap();
    let health = vx(home.path(), &["--health", "clipboard"]);
    assert!(health.contains("Not installed"), "{health}");
    let link = "https://github.com/vzio/vortex/blob/main/docs/guide/registers.md#the-clipboard";
    assert!(health.contains(link), "{health}");
}

#[test]
fn a_local_grammar_builds_where_there_is_no_grammars_folder() {
    let home = tempfile::tempdir().unwrap();
    let config = home.path().join("config/vortex");
    let source = home.path().join("grammar");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::create_dir_all(source.join("src")).unwrap();
    std::fs::write(
        source.join("src/parser.c"),
        "int tree_sitter_local_test(void) { return 0; }\n",
    )
    .unwrap();
    std::fs::write(
        config.join("languages.toml"),
        format!(
            "use-grammars = {{ only = [\"local-test\"] }}\n\n\
             [[grammar]]\nname = \"local-test\"\nsource = {{ path = {source:?} }}\n"
        ),
    )
    .unwrap();

    let output = vx(home.path(), &["--strict", "--grammar", "build"]);
    let grammars = home.path().join("runtime/grammars");
    assert!(
        grammars.join("local-test.so").exists() || grammars.join("local-test.dylib").exists(),
        "{output}"
    );
}
