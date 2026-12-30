//! The rules for blocked words.

use std::collections::{BTreeSet, HashSet};

use unicode_normalization::UnicodeNormalization;

use crate::{error::ApiError, store::Store};

const MAX_WORDS: usize = 1000;
const MAX_LENGTH: usize = 50;

/// The list as it is searched for: normalized.
#[derive(Default)]
pub(crate) struct BlockedWords(Vec<String>);

impl BlockedWords {
    pub fn new<'a>(words: impl IntoIterator<Item = &'a String>) -> Self {
        Self(words.into_iter().map(|word| normalized(word)).collect())
    }

    /// The one check for all texts.
    fn allow(&self, text: &str) -> bool {
        let text = normalized(text);
        !self.0.iter().any(|word| text.contains(word))
    }
}

/// Makes texts equal that differ only in case, width, or spaces and invisible characters between the letters.
fn normalized(text: &str) -> String {
    text.nfkc().flat_map(char::to_lowercase).filter(|c| !c.is_whitespace() && !is_invisible(*c)).collect()
}

/// What Unicode calls ignorable by default, such as zero-width characters, the soft hyphen and the byte order mark.
fn is_invisible(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}'..='\u{1160}' | '\u{17b4}'..='\u{17b5}' | '\u{180b}'..='\u{180f}'
        | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}'
        | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fff8}' | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}'
        | '\u{e0000}'..='\u{e0fff}')
}

/// Gives the trimmed words, or nothing when the list is too long, or a word is too long, empty or there twice.
pub(super) fn checked(words: &[String]) -> Option<BTreeSet<String>> {
    let mut seen = HashSet::new();
    let mut is_valid = |word: &str| {
        let normalized = normalized(word);
        word.chars().count() <= MAX_LENGTH && !normalized.is_empty() && seen.insert(normalized)
    };
    let words: Vec<&str> = words.iter().map(|word| word.trim()).collect();
    let is_valid = words.len() <= MAX_WORDS && words.iter().all(|word| is_valid(word));
    is_valid.then(|| words.into_iter().map(Into::into).collect())
}

impl Store {
    /// Gives the text back unless it has a blocked word.
    pub(crate) async fn allowed<'a>(&self, text: &'a str) -> Result<&'a str, ApiError> {
        if self.words().read().await.allow(text) { Ok(text) } else { Err(ApiError::invalid("blocked_word")) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_words_in_every_disguise() {
        let words = BlockedWords::new(&["Bad".into(), "坏 话".into(), "ｅｖｉｌ".into(), "Straße".into()]);
        for text in [
            "bad",
            "BAD",
            "ｂＡｄ",
            "ⓑⓐⓓ",
            "b a d",
            "b\u{3000}a\u{a0}d",
            "b\na\td",
            "b\u{200b}a\u{200d}d",
            "b\u{ad}a\u{feff}d",
            "b\u{2060}a\u{200e}d\u{fe0f}",
            "not badly",
            "说坏话的",
            "坏\u{200b} 话",
            "EVIL",
            "STRAßE",
        ] {
            assert!(!words.allow(text), "{text:?}");
        }
        for text in ["", "ba", "b-a-d", "bed", "话坏", "live"] {
            assert!(words.allow(text), "{text:?}");
        }
        assert!(BlockedWords::default().allow("bad"));
    }
}
