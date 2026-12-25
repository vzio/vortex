//! Which files and folders stand aside by their paths: lists of patterns in the syntax of
//! `.gitignore`, from the settings. No name of a file is known here.

use std::path::Path;

use ignore::gitignore::{Gitignore, GitignoreBuilder};

/// Lists of patterns, each read by itself: a `!pattern` takes back what its own list matched.
#[derive(Debug, Clone, Default)]
pub struct Rules {
    lists: Vec<(Vec<String>, Gitignore)>,
}

impl PartialEq for Rules {
    fn eq(&self, other: &Self) -> bool {
        let patterns = |rules: &Self| -> Vec<Vec<String>> {
            rules.lists.iter().map(|(list, _)| list.clone()).collect()
        };
        patterns(self) == patterns(other)
    }
}

impl Rules {
    pub fn new(lists: &[&[String]]) -> Self {
        let lists = lists
            .iter()
            .map(|&list| {
                let mut builder = GitignoreBuilder::new("");
                for pattern in list {
                    if let Err(error) = builder.add_line(None, pattern) {
                        log::warn!("codex: the pattern {pattern:?} is left out: {error}");
                    }
                }
                let matcher = builder.build().unwrap_or_else(|_| Gitignore::empty());
                (list.to_vec(), matcher)
            })
            .collect();
        Self { lists }
    }

    /// Whether a list matches `path`, relative to the repository. What is in a folder that one
    /// matches isn't looked at: it stands aside with it.
    pub fn matches(&self, path: &Path, is_folder: bool) -> bool {
        let mut lists = self.lists.iter();
        lists.any(|(_, list)| list.matched(path, is_folder).is_ignore())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(lists: &[&[&str]]) -> Rules {
        let owned: Vec<Vec<String>> = lists
            .iter()
            .map(|list| list.iter().map(|pattern| pattern.to_string()).collect())
            .collect();
        let lists: Vec<&[String]> = owned.iter().map(Vec::as_slice).collect();
        Rules::new(&lists)
    }

    #[test]
    fn patterns_are_read_as_gitignore_reads_them() {
        let rules = rules(&[&["vendor/", "*.pb.go", "!keep.pb.go", "/only/here.rs"]]);
        let file = |path: &str| rules.matches(Path::new(path), false);
        assert!(rules.matches(Path::new("a/vendor"), true));
        assert!(!file("a/vendor"), "a file isn't a folder");
        assert!(file("api/v1/x.pb.go") && !file("api/keep.pb.go"));
        assert!(file("only/here.rs") && !file("a/only/here.rs"));
    }

    #[test]
    fn each_list_is_its_own_and_a_bad_pattern_is_left_out() {
        let rules = rules(&[&["*.lock", "a{b"], &["!*.lock", "*.min.js"]]);
        assert!(rules.matches(Path::new("Cargo.lock"), false));
        assert!(rules.matches(Path::new("x/app.min.js"), false));
        assert!(!rules.matches(Path::new("app.js"), false));
        assert_eq!(rules, rules.clone());
        assert_ne!(rules, Rules::default());
    }
}
