//! What a repository says of itself, to look at: `words REPOSITORY`.
use std::path::Path;
use vortex_codex::{source::Source, words};
fn main() {
    let root = std::env::args().nth(1).unwrap();
    let root = Path::new(&root);
    let loader = vortex_core::syntax::Loader::new(
        vortex_loader::config::default_lang_config()
            .try_into()
            .unwrap(),
    );
    let folders = words::Folders::new(root, &loader);
    let start = std::time::Instant::now();
    let (mut n, mut said_n) = (0, 0);
    for entry in ignore::WalkBuilder::new(root)
        .sort_by_file_name(|a, b| a.cmp(b))
        .build()
        .flatten()
    {
        let path = entry.path();
        let name = path.strip_prefix(root).unwrap().display().to_string();
        if path.is_dir() {
            let said = folders.words(path);
            println!(
                "D {name}/\t{}",
                said.first().map(|p| words::sentence(p)).unwrap_or("-")
            );
        } else if loader
            .language_for_filename(path)
            .is_some_and(|l| loader.tag_query(l).is_some())
        {
            let Some(text) = words::head_of(path) else {
                continue;
            };
            let said = words::of_file(&loader, &Source::new(&loader, path, text));
            n += 1;
            if let Some(p) = said.first() {
                said_n += 1;
                println!("F {name}\t{}", words::sentence(p));
            }
        }
    }
    println!("{said_n} of {n} files, {:?}", start.elapsed());
}
