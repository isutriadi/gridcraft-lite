//! The window's words in the language of the system. The English text in the code is the key, and
//! `lang/id.txt` holds the Indonesian, with the terms all Ruztpi applications share taken from
//! `ruztpi-text`.

use std::collections::HashMap;
use std::sync::OnceLock;

pub(crate) use ruztpi_text::fill;

type Words = HashMap<&'static str, String>;

const INDONESIAN: &str = include_str!("../lang/id.txt");

/// `text` as the user reads it. Anything without a translation, such as a font name, stays as it is.
pub(crate) fn tr(text: &str) -> &str {
    static WORDS: OnceLock<Words> = OnceLock::new();
    let words = WORDS.get_or_init(|| if ruztpi_text::lang() == "id" { parse(INDONESIAN) } else { Words::new() });
    words.get(text).map_or(text, String::as_str)
}

fn parse(file: &'static str) -> Words {
    let lines = file.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once(" = "));
    lines.map(|(key, value)| (key, value.strip_prefix('@').map_or_else(|| value.to_owned(), |term| shared(term, key.ends_with("..."))))).collect()
}

/// A shared term, with `&` before the letter that follows its key: `file.close T` is `&Tutup`.
fn shared(term: &'static str, dots: bool) -> String {
    let (key, letter) = term.split_once(' ').unwrap_or((term, ""));
    let mut text = ruztpi_text::t(key).to_owned();
    if let Some(at) = letter.chars().next().and_then(|l| text.char_indices().find(|(_, c)| c.eq_ignore_ascii_case(&l))) {
        text.insert(at.0, '&');
    }
    if dots {
        text.push_str("...");
    }
    text
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{INDONESIAN, Words, parse};

    pub(crate) fn indonesian() -> Words {
        parse(INDONESIAN)
    }

    #[test]
    fn translations_are_whole_and_keep_their_blanks() {
        let words = indonesian();
        let lines = INDONESIAN.lines().filter(|l| !l.starts_with('#') && !l.is_empty()).count();
        assert_eq!(words.len(), lines, "a line has no ` = ` or repeats a key");
        for (key, text) in &words {
            assert_eq!(key.contains('&'), text.contains('&'), "{key} = {text}");
            for blank in ["{0}", "{1}"] {
                assert_eq!(key.contains(blank), text.contains(blank), "{key} = {text}");
            }
            assert!(
                !text.contains('@') && !(text.contains('.') && !text.contains(' ') && !text.ends_with("...")),
                "no shared term for {key}: {text}"
            );
        }
    }
}
