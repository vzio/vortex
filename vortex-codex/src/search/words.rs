//! A name as the words it is made of.

/// The letters and digits of `text`, in lower case.
pub(super) fn letters(text: &str) -> String {
    let kept = text.chars().filter(|c| c.is_alphanumeric());
    kept.flat_map(char::to_lowercase).collect()
}

/// The words of a name, in lower case: `getHTTPSession_v2` is `get`, `http`, `session`, `v2`.
pub(super) fn parts(name: &str) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    let chars: Vec<char> = name.chars().collect();
    let mut open = false;
    for (at, &c) in chars.iter().enumerate() {
        if !c.is_alphanumeric() {
            open = false;
            continue;
        }
        let before = at.checked_sub(1).map(|at| chars[at]);
        let ends = c.is_uppercase()
            && (before.is_some_and(|c| c.is_lowercase() || c.is_numeric())
                || chars.get(at + 1).is_some_and(|c| c.is_lowercase()));
        if !open || ends {
            parts.push(String::new());
            open = true;
        }
        if let Some(part) = parts.last_mut() {
            part.extend(c.to_lowercase());
        }
    }
    parts
}

/// `word` without the ending that a sentence gives it: `filtering`, `filters` and `filtered` are
/// `filter`. What would be left of a short word says too little: it stays whole.
pub(super) fn stem(word: &str) -> &str {
    for ending in ["ing", "ed", "es", "s"] {
        let Some(stem) = word.strip_suffix(ending) else {
            continue;
        };
        if stem.len() < 4 || stem.ends_with('s') && ending == "s" {
            continue;
        }
        // (`stopping`, `dropped`)
        let mut last = stem.chars().rev();
        let double = ending != "s" && last.next() == last.next() && !stem.ends_with(['s', 'l']);
        return if double {
            &stem[..stem.len() - 1]
        } else {
            stem
        };
    }
    word
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_the_words_it_is_made_of() {
        assert_eq!(parts("getHTTPSession_v2"), ["get", "http", "session", "v2"]);
        assert_eq!(parts("CLIENT_IP_HEADER"), ["client", "ip", "header"]);
        assert_eq!(parts("rate-limit"), ["rate", "limit"]);
        assert_eq!(parts("bottom"), ["bottom"]);
    }

    #[test]
    fn a_word_is_looked_for_without_its_ending() {
        let stems = [
            "filtering",
            "filters",
            "dropped",
            "string",
            "class",
            "bus",
            "used",
        ];
        let stems = stems.map(stem);
        assert_eq!(
            stems,
            ["filter", "filter", "drop", "string", "class", "bus", "used"]
        );
    }
}
