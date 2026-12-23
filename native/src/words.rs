//! The user's own words: what the speech model writes wrong, and what to
//! write instead. No platform code here.
//!
//! The rules:
//! - Only whole words change. A word starts where no letter, digit or
//!   underscore comes before it, and ends where none comes after it.
//! - Big and small letters of "heard" count as the same.
//! - Between the words of "heard" there may be any amount of white space.
//! - A word may be followed by an apostrophe, so fixing "tory" also fixes
//!   "tory's". It may not follow one inside a word: "t" is left alone in
//!   "don't".
//! - Where two pairs fit, the one with the longer "heard" wins.
//! - What was written instead is not looked at again.

use std::cmp::Reverse;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pair {
    /// What the speech model writes.
    pub heard: String,
    /// What to write instead, exactly as the user typed it. Empty to take
    /// the word out.
    pub write: String,
}

/// The text with every "heard" replaced. Costs nothing without pairs.
pub fn replace(text: String, pairs: &[Pair]) -> String {
    let mut wanted: Vec<_> = pairs
        .iter()
        .map(|pair| {
            let words = pair.heard.split_whitespace().collect::<Vec<_>>();
            (words, pair.write.as_str())
        })
        .filter(|(words, _)| !words.is_empty())
        .collect();
    if wanted.is_empty() {
        return text;
    }
    // The longest first, and the sort keeps the user's order among equals.
    wanted.sort_by_key(|(words, _)| Reverse(length(words)));

    let mut result = String::with_capacity(text.len());
    let mut rest = text.as_str();
    // The two characters before `rest`, the nearest one last.
    let mut before = [None, None];
    while let Some(next) = rest.chars().next() {
        let found = may_start(before)
            .then(|| {
                wanted
                    .iter()
                    .find_map(|(words, write)| Some((matched(rest, words)?, *write)))
            })
            .flatten();
        let Some((length, write)) = found else {
            result.push(next);
            before = [before[1], Some(next)];
            rest = &rest[next.len_utf8()..];
            continue;
        };
        let mut heard = rest[..length].chars().rev();
        before = [heard.nth(1), rest[..length].chars().next_back()];
        rest = &rest[length..];
        result.push_str(write);
        if write.is_empty() {
            // A word that is taken out takes one of its two gaps along.
            let after = rest.trim_start();
            if after.len() < rest.len() {
                rest = after;
                before = [before[1], Some(' ')];
            } else {
                result.truncate(result.trim_end().len());
            }
        }
    }
    result
}

/// How a new pair got into the list.
#[derive(Debug, PartialEq)]
pub enum Added {
    New,
    /// There was a pair for the same "heard", which is gone now.
    Replaced,
}

/// Puts a pair first in the list, without the spaces around it. A pair with
/// the same "heard", in big or small letters, is replaced where it is.
/// Nothing is added when "heard" is empty.
pub fn add(pairs: &mut Vec<Pair>, heard: &str, write: &str) -> Option<Added> {
    let heard = heard.split_whitespace().collect::<Vec<_>>().join(" ");
    if heard.is_empty() {
        return None;
    }
    let pair = Pair {
        heard,
        write: write.trim().to_owned(),
    };
    let same = |old: &&mut Pair| old.heard.to_lowercase() == pair.heard.to_lowercase();
    match pairs.iter_mut().find(same) {
        Some(old) => {
            *old = pair;
            Some(Added::Replaced)
        }
        None => {
            pairs.insert(0, pair);
            Some(Added::New)
        }
    }
}

/// The number of characters, with one space between words.
fn length(words: &[&str]) -> usize {
    let letters: usize = words.iter().map(|word| word.chars().count()).sum();
    letters + words.len() - 1
}

fn in_word(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

fn is_apostrophe(character: char) -> bool {
    matches!(character, '\'' | '\u{2019}')
}

/// Whether a word can start after these two characters.
fn may_start(before: [Option<char>; 2]) -> bool {
    match before {
        [_, None] => true,
        [_, Some(last)] if in_word(last) => false,
        // The "t" of "don't" is not a word.
        [Some(first), Some(last)] => !(is_apostrophe(last) && in_word(first)),
        [None, Some(_)] => true,
    }
}

/// How many bytes at the start of the text are these words, if they are
/// there and a word ends after them.
fn matched(text: &str, words: &[&str]) -> Option<usize> {
    let mut rest = text;
    for (index, word) in words.iter().enumerate() {
        if index > 0 {
            let after = rest.trim_start();
            if after.len() == rest.len() {
                return None;
            }
            rest = after;
        }
        rest = without_start(rest, word)?;
    }
    if rest.chars().next().is_some_and(in_word) {
        return None;
    }
    Some(text.len() - rest.len())
}

/// The text after the word it starts with, in big or small letters.
fn without_start<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    let mut characters = text.chars();
    for wanted in word.chars() {
        let found = characters.next()?;
        if found != wanted && !found.to_lowercase().eq(wanted.to_lowercase()) {
            return None;
        }
    }
    Some(characters.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(pairs: &[(&str, &str)]) -> Vec<Pair> {
        pairs
            .iter()
            .map(|(heard, write)| Pair {
                heard: (*heard).into(),
                write: (*write).into(),
            })
            .collect()
    }

    fn fix(text: &str, list: &[(&str, &str)]) -> String {
        replace(text.into(), &pairs(list))
    }

    #[test]
    fn no_pairs_change_nothing() {
        assert_eq!(fix("Hello there.", &[]), "Hello there.");
        assert_eq!(fix("", &[("cat", "dog")]), "");
        // A pair from a file that was edited by hand.
        assert_eq!(fix("a  b", &[("", "x"), ("  ", "y")]), "a  b");
    }

    #[test]
    fn only_whole_words_change() {
        let list = [("cat", "dog")];
        assert_eq!(fix("cat", &list), "dog");
        assert_eq!(fix("a cat sat", &list), "a dog sat");
        assert_eq!(
            fix("category concat cats cat9 cat_ _cat 9cat", &list),
            "category concat cats cat9 cat_ _cat 9cat"
        );
        assert_eq!(fix("cat cat, concat cat", &list), "dog dog, concat dog");
    }

    #[test]
    fn heard_matches_in_big_and_small_letters() {
        let list = [("Tory", "Tauri")];
        assert_eq!(fix("tory TORY Tory tOrY", &list), "Tauri Tauri Tauri Tauri");
        assert_eq!(fix("ÉCOLE école", &[("école", "School")]), "School School");
    }

    #[test]
    fn the_replacement_is_written_as_typed() {
        assert_eq!(fix("MIC FLOAT", &[("mic float", "MicFloat")]), "MicFloat");
        assert_eq!(fix("see pp", &[("pp", "C++ (really)")]), "see C++ (really)");
    }

    #[test]
    fn several_words_match_over_any_white_space() {
        let list = [("mic  float", "MicFloat")];
        assert_eq!(fix("the mic float app", &list), "the MicFloat app");
        assert_eq!(fix("mic   float", &list), "MicFloat");
        assert_eq!(fix("mic\n\tfloat", &list), "MicFloat");
        assert_eq!(fix("mic\u{a0}float", &list), "MicFloat");
        assert_eq!(fix("micfloat mic-float", &list), "micfloat mic-float");
        assert_eq!(fix("mic floats, mic", &list), "mic floats, mic");
    }

    #[test]
    fn punctuation_next_to_the_word_stays() {
        let list = [("mic float", "MicFloat"), ("tory", "Tauri")];
        assert_eq!(fix("Mic float.", &list), "MicFloat.");
        assert_eq!(
            fix("(tory), \"tory\"! tory?", &list),
            "(Tauri), \"Tauri\"! Tauri?"
        );
        assert_eq!(fix("tory-based/tory", &list), "Tauri-based/Tauri");
    }

    #[test]
    fn works_with_letters_of_any_script() {
        assert_eq!(
            fix("das Strasse-Schild", &[("strasse", "Straße")]),
            "das Straße-Schild"
        );
        // "é" and "я" are letters, so these are longer words.
        assert_eq!(fix("écat caté catя", &[("cat", "dog")]), "écat caté catя");
        assert_eq!(fix("привет, мир", &[("мир", "world")]), "привет, world");
        assert_eq!(fix("日本 にほん", &[("にほん", "日本")]), "日本 日本");
    }

    #[test]
    fn an_apostrophe_ends_a_word_but_does_not_start_one_inside_a_word() {
        let list = [("cat", "dog"), ("t", "tea"), ("s", "ess")];
        assert_eq!(fix("the cat's toy", &list), "the dog's toy");
        assert_eq!(fix("the cat\u{2019}s toy", &list), "the dog\u{2019}s toy");
        assert_eq!(fix("don't t", &list), "don't tea");
        assert_eq!(fix("'t' is a letter", &list), "'tea' is a letter");
        assert_eq!(fix("it's", &[("it's", "it is")]), "it is");
    }

    #[test]
    fn the_longer_heard_wins() {
        let list = [
            ("mic", "Mike"),
            ("mic float", "MicFloat"),
            ("float", "Float"),
        ];
        assert_eq!(fix("mic float", &list), "MicFloat");
        assert_eq!(fix("mic and float", &list), "Mike and Float");
        assert_eq!(fix("mic float mic", &list), "MicFloat Mike");
        // Among equals, the first in the list.
        assert_eq!(fix("ab", &[("AB", "first"), ("ab", "second")]), "first");
    }

    #[test]
    fn what_was_written_is_not_replaced_again() {
        let list = [("a", "b"), ("b", "c"), ("c", "a")];
        assert_eq!(fix("a b c", &list), "b c a");
        assert_eq!(fix("x", &[("x", "x y"), ("x y", "z")]), "x y");
        // The text after a replacement goes on as usual.
        assert_eq!(
            fix("x-ray", &[("x", "x-ray"), ("ray", "beam")]),
            "x-ray-beam"
        );
    }

    #[test]
    fn an_empty_replacement_takes_the_word_out() {
        let list = [("um", "")];
        assert_eq!(fix("I um think", &list), "I think");
        assert_eq!(fix("Um I think", &list), "I think");
        assert_eq!(fix("I think um", &list), "I think");
        assert_eq!(fix("I think um.", &list), "I think.");
        assert_eq!(fix("um", &list), "");
        assert_eq!(fix("um um", &list), "");
        assert_eq!(fix("umbrella", &list), "umbrella");
    }

    #[test]
    fn a_new_pair_is_tidied_and_comes_first() {
        let mut list = pairs(&[("tory", "Tauri")]);
        assert_eq!(
            add(&mut list, "  mic \t float ", " MicFloat "),
            Some(Added::New)
        );
        assert_eq!(list, pairs(&[("mic float", "MicFloat"), ("tory", "Tauri")]));
        assert_eq!(add(&mut list, "um", "  "), Some(Added::New));
        assert_eq!(list[0], pairs(&[("um", "")])[0]);
    }

    #[test]
    fn an_empty_heard_is_refused() {
        let mut list = Vec::new();
        assert_eq!(add(&mut list, "", "MicFloat"), None);
        assert_eq!(add(&mut list, " \t ", "MicFloat"), None);
        assert!(list.is_empty());
    }

    #[test]
    fn the_same_heard_replaces_the_older_pair_in_its_place() {
        let mut list = pairs(&[("a", "1"), ("Mic Float", "Mic-Float"), ("b", "2")]);
        assert_eq!(
            add(&mut list, "mic  float", "MicFloat"),
            Some(Added::Replaced)
        );
        assert_eq!(
            list,
            pairs(&[("a", "1"), ("mic float", "MicFloat"), ("b", "2")])
        );
    }
}
