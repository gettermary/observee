//! How observee compares text a model asked for with text on screen: ignoring case, accents,
//! full-width forms and extra spaces.

use std::ops::Range;

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// The folded characters, and for each one the index of the original character it came from.
fn fold_with_map(text: &str) -> (Vec<char>, Vec<usize>) {
    let mut folded = Vec::new();
    let mut origins = Vec::new();
    let mut after_space = true;
    for (index, character) in text.chars().enumerate() {
        if character.is_whitespace() {
            if !after_space {
                folded.push(' ');
                origins.push(index);
                after_space = true;
            }
            continue;
        }
        after_space = false;
        let decomposed = std::iter::once(character).nfkd().filter(|c| !is_combining_mark(*c));
        for base in decomposed {
            for lower in base.to_lowercase() {
                folded.push(lower);
                origins.push(index);
            }
        }
    }
    if folded.last() == Some(&' ') {
        folded.pop();
        origins.pop();
    }
    (folded, origins)
}

pub fn fold(text: &str) -> String {
    fold_with_map(text).0.into_iter().collect()
}

pub fn is_exact(query: &str, text: &str) -> bool {
    let query = fold(query);
    !query.is_empty() && query == fold(text)
}

pub fn contains(query: &str, text: &str) -> bool {
    let query = fold(query);
    !query.is_empty() && fold(text).contains(&query)
}

/// Where `query` appears in `text`, as ranges of character indices into `text`.
pub fn ranges(query: &str, text: &str) -> Vec<Range<usize>> {
    let query: Vec<char> = fold(query).chars().collect();
    if query.is_empty() {
        return Vec::new();
    }
    let (folded, origins) = fold_with_map(text);
    let mut found = Vec::new();
    let mut start = 0;
    while start + query.len() <= folded.len() {
        if folded[start..start + query.len()] == query[..] {
            found.push(origins[start]..origins[start + query.len() - 1] + 1);
            start += query.len();
        } else {
            start += 1;
        }
    }
    found
}

/// Collapses whitespace and cuts long text, for showing interface text to the agent.
pub fn clean(text: &str, limit: usize) -> Option<String> {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }
    if collapsed.chars().count() > limit {
        Some(format!("{}…", collapsed.chars().take(limit).collect::<String>()))
    } else {
        Some(collapsed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_case_accents_and_spacing() {
        assert!(is_exact("sign in", "Sign  In"));
        assert!(contains("cafe", "Café du Monde"));
        assert!(contains("ＡＢＣ", "abc"));
        assert!(!is_exact("Sign", "Sign in"));
        assert!(!contains("", "anything"));
    }

    #[test]
    fn finds_every_occurrence_as_original_character_ranges() {
        assert_eq!(ranges("ab", "ab xx AB"), vec![0..2, 6..8]);
        // "é" folds to "e", and the range still points at the original characters.
        assert_eq!(ranges("cafe", "Le Café"), vec![3..7]);
        assert_eq!(ranges("in to", "Sign   in   to it"), vec![7..14]);
    }

    #[test]
    fn cleans_interface_text() {
        assert_eq!(clean("  a \n b  ", 10), Some("a b".into()));
        assert_eq!(clean("   ", 10), None);
        assert_eq!(clean("abcdef", 3), Some("abc…".into()));
    }
}
