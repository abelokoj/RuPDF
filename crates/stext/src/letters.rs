//! Facts about single characters.

use std::collections::HashSet;

use rupdf_core::text::Script;

/// Letters read from right to left.
pub(crate) fn is_rtl(c: char) -> bool {
    matches!(c,
        '\u{0590}'..='\u{08FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFE}'
        | '\u{10800}'..='\u{10FFF}' | '\u{1E800}'..='\u{1EFFF}')
        && !is_digit(c)
}

/// Digits, including the Arabic and Persian ones, whose numbers read from left to right.
pub(crate) fn is_digit(c: char) -> bool {
    c.is_ascii_digit() || matches!(c, '\u{0660}'..='\u{0669}' | '\u{06F0}'..='\u{06F9}')
}

/// Marks drawn over the preceding character in left-to-right and right-to-left scripts.
pub(crate) fn is_mark(c: char) -> bool {
    matches!(c,
        '\u{0300}'..='\u{036F}' | '\u{0591}'..='\u{05BD}' | '\u{05BF}' | '\u{05C1}'
        | '\u{05C2}' | '\u{05C4}' | '\u{05C5}' | '\u{05C7}' | '\u{0610}'..='\u{061A}'
        | '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{06D6}'..='\u{06DC}'
        | '\u{06DF}'..='\u{06E4}' | '\u{06E7}' | '\u{06E8}' | '\u{06EA}'..='\u{06ED}'
        | '\u{08D3}'..='\u{08E1}' | '\u{08E3}'..='\u{08FF}' | '\u{20D0}'..='\u{20FF}'
        | '\u{FB1E}' | '\u{FE20}'..='\u{FE2F}')
}

/// Characters of scripts written without spaces between words.
pub(crate) fn is_ideographic(c: char) -> bool {
    if c.is_ascii() {
        return false;
    }
    matches!(c, '\u{3001}'..='\u{3003}' | '\u{3008}'..='\u{301F}' | '\u{FF01}'..='\u{FF60}')
        || [Script::HAN, Script::HIRAGANA, Script::KATAKANA].contains(&Script::of(c))
}

/// Characters that end a line inside a word.
pub(crate) fn is_hyphen(c: char) -> bool {
    matches!(c, '-' | '\u{2010}' | '\u{AD}')
}

/// Returns `true` when a word is broken between a line ending in `end` and one starting with
/// `start`. The hyphen itself is the last character of `end`.
///
/// Explicit soft hyphens (`U+00AD`) always join after any letter; ASCII/Unicode hyphens require
/// at least two preceding letters so compound single-letter prefixes (`x-axis`, `e-mail`,
/// `p-value`) keep their hyphen.
pub(crate) fn is_broken_word(mut end: impl DoubleEndedIterator<Item = char>, start: char) -> bool {
    let Some(last) = end.next_back() else {
        return false;
    };
    if !is_hyphen(last) || !start.is_lowercase() {
        return false;
    }
    let Some(prev) = end.next_back() else {
        return false;
    };
    if !prev.is_alphabetic() {
        return false;
    }
    last == '\u{AD}' || end.next_back().is_some_and(char::is_alphabetic)
}

/// Records mid-line lowercase hyphenated compounds (`left-right` with explicit `-` or `U+2010`,
/// where both sides contain at least two letters) so line-end splits of the same compound keep
/// their real hyphen instead of being joined into one word.
pub(crate) fn collect_inline_compounds(
    chars: impl Iterator<Item = char>,
    compounds: &mut HashSet<String>,
) {
    let mut prev_word = String::new();
    let mut curr_word = String::new();
    let mut after_hyphen = false;
    let mut flush_pair = |prev: &mut String, curr: &mut String, after: &mut bool| {
        if *after && prev.chars().count() >= 2 && curr.chars().count() >= 2 {
            let mut key = String::with_capacity(prev.len() + 1 + curr.len());
            key.push_str(prev);
            key.push('-');
            key.push_str(curr);
            compounds.insert(key);
        }
        prev.clear();
        curr.clear();
        *after = false;
    };
    for c in chars {
        if c.is_alphabetic() {
            let target = if after_hyphen {
                &mut curr_word
            } else {
                &mut prev_word
            };
            target.extend(c.to_lowercase());
        } else if matches!(c, '-' | '\u{2010}') {
            if after_hyphen {
                if prev_word.chars().count() >= 2 && curr_word.chars().count() >= 2 {
                    let mut key = String::with_capacity(prev_word.len() + 1 + curr_word.len());
                    key.push_str(&prev_word);
                    key.push('-');
                    key.push_str(&curr_word);
                    compounds.insert(key);
                }
                std::mem::swap(&mut prev_word, &mut curr_word);
                curr_word.clear();
                after_hyphen = prev_word.chars().count() >= 2;
            } else if prev_word.chars().count() >= 2 {
                after_hyphen = true;
            } else {
                prev_word.clear();
            }
        } else {
            flush_pair(&mut prev_word, &mut curr_word, &mut after_hyphen);
        }
    }
    flush_pair(&mut prev_word, &mut curr_word, &mut after_hyphen);
}

/// Returns `true` when a line ending in a hyphen and the following line should be joined by
/// dropping the line-end hyphen.
///
/// Explicit soft hyphens (`U+00AD`) always join. Hard hyphens (`-`, `U+2010`) keep their hyphen
/// when the preceding token already contains a hyphen (`state-of-the-\nart`) or when the joined
/// `left-right` compound appears mid-line elsewhere on the page (`nordrhein-\nwestfälische`).
pub(crate) fn should_join_hyphenated_line(
    line: impl DoubleEndedIterator<Item = char> + Clone,
    next: impl Iterator<Item = char>,
    compounds: &HashSet<String>,
) -> bool {
    let mut rev = line.clone().rev();
    let Some(last) = rev.next() else {
        return false;
    };
    let mut next_iter = next.peekable();
    let Some(&first) = next_iter.peek() else {
        return false;
    };
    if !is_broken_word(line, first) {
        return false;
    }
    if last == '\u{AD}' {
        return true;
    }
    let mut left_rev: Vec<char> = Vec::new();
    let mut has_earlier_hyphen = false;
    for ch in rev {
        if ch.is_alphabetic() {
            left_rev.push(ch);
        } else {
            has_earlier_hyphen = matches!(ch, '-' | '\u{2010}');
            break;
        }
    }
    if has_earlier_hyphen {
        return false;
    }
    if compounds.is_empty() || left_rev.len() < 2 {
        return true;
    }
    let right: String = next_iter
        .take_while(|c| c.is_alphabetic())
        .flat_map(char::to_lowercase)
        .collect();
    if right.chars().count() < 2 {
        return true;
    }
    let mut key = String::with_capacity(left_rev.len() + 1 + right.len());
    for ch in left_rev.into_iter().rev() {
        key.extend(ch.to_lowercase());
    }
    key.push('-');
    key.push_str(&right);
    !compounds.contains(&key)
}

/// Letters of a ligature character.
pub(crate) fn split_ligature(c: char) -> Option<&'static str> {
    Some(match c {
        '\u{FB00}' => "ff",
        '\u{FB01}' => "fi",
        '\u{FB02}' => "fl",
        '\u{FB03}' => "ffi",
        '\u{FB04}' => "ffl",
        '\u{FB05}' => "\u{17F}t",
        '\u{FB06}' => "st",
        _ => return None,
    })
}

/// Characters without a public meaning.
pub(crate) fn is_private(c: char) -> bool {
    matches!(c, '\u{E000}'..='\u{F8FF}' | '\u{F0000}'..='\u{FFFFD}' | '\u{100000}'..='\u{10FFFD}')
}

/// The marker of a list item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ListMarker {
    Bullet,
    Number(u32),
    /// A letter or Roman numeral, such as `(b)`.
    Letter,
}

/// Finds a list marker at the start of a line; also returns the number of characters it takes,
/// with the spaces after it.
pub(crate) fn list_marker(text: impl Iterator<Item = char>) -> Option<(ListMarker, usize)> {
    /// Longest marker that is read, with its spaces.
    const LONGEST: usize = 16;
    let start: Vec<char> = text.take(LONGEST).collect();
    let spaces = |from: usize| {
        let count = start[from..]
            .iter()
            .take_while(|c| c.is_whitespace())
            .count();
        (count > 0 && from + count < start.len()).then_some(from + count)
    };
    let first = *start.first()?;
    if matches!(
        first,
        '\u{2022}'
            | '\u{2023}'
            | '\u{2043}'
            | '\u{204C}'
            | '\u{204D}'
            | '\u{2219}'
            | '\u{25A0}'
            | '\u{25A1}'
            | '\u{25AA}'
            | '\u{25AB}'
            | '\u{25B6}'
            | '\u{25B8}'
            | '\u{25BA}'
            | '\u{25C6}'
            | '\u{25C7}'
            | '\u{25CB}'
            | '\u{25CF}'
            | '\u{25E6}'
            | '\u{27A2}'
            | '\u{2794}'
            | '\u{B7}'
            | '\u{F0B7}'
            | '\u{F0A7}'
            | '\u{F0D8}'
    ) {
        return Some((ListMarker::Bullet, spaces(1).unwrap_or(1)));
    }
    if matches!(first, '-' | '*' | '\u{2013}' | '\u{2014}') {
        return Some((ListMarker::Bullet, spaces(1)?));
    }
    let open = usize::from(first == '(');
    let label: String = start[open..]
        .iter()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect();
    let end = open + label.len();
    let closed = match start.get(end)? {
        ')' => true,
        '.' => open == 0,
        _ => false,
    };
    if !closed {
        return None;
    }
    let next = spaces(end + 1)?;
    if label.len() <= 3
        && let Ok(number) = label.parse()
    {
        return Some((ListMarker::Number(number), next));
    }
    let is_letter = label.len() == 1 && label.chars().all(|c| c.is_ascii_alphabetic());
    let is_roman = (1..=5).contains(&label.len()) && label.chars().all(|c| "ivx".contains(c));
    // "A. Smith" is a name, not an item, so capital letters need a parenthesis.
    let is_plausible = start.get(end) == Some(&')') || label.chars().all(|c| c.is_lowercase());
    ((is_letter || is_roman) && is_plausible).then_some((ListMarker::Letter, next))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marker(text: &str) -> Option<(ListMarker, usize)> {
        list_marker(text.chars())
    }

    #[test]
    fn list_markers() {
        assert_eq!(marker("\u{2022} one"), Some((ListMarker::Bullet, 2)));
        assert_eq!(marker("- one"), Some((ListMarker::Bullet, 2)));
        assert_eq!(marker("12. one"), Some((ListMarker::Number(12), 4)));
        assert_eq!(marker("(b) one"), Some((ListMarker::Letter, 4)));
        assert_eq!(marker("iv) one"), Some((ListMarker::Letter, 4)));
        for text in [
            "-5 degrees",
            "2026. Then",
            "A. Smith",
            "word",
            "3.5 m",
            "",
            "1.",
        ] {
            assert_eq!(marker(text), None, "text {text:?}");
        }
    }

    #[test]
    fn broken_words() {
        assert!(is_broken_word("exam-".chars(), 'p'));
        assert!(is_broken_word("e\u{AD}".chars(), 'm'));
        assert!(!is_broken_word("x-".chars(), 'a'));
        assert!(!is_broken_word("1990-".chars(), 'p'));
        assert!(!is_broken_word("exam-".chars(), 'P'));
        assert!(!is_broken_word("exam".chars(), 'p'));
    }

    #[test]
    fn inline_compounds_and_multi_hyphen_tokens_preserve_real_hyphens() {
        let mut compounds = HashSet::new();
        collect_inline_compounds(
            "Die nordrhein-westfälische Landesregierung und e-mail.".chars(),
            &mut compounds,
        );
        assert!(compounds.contains("nordrhein-westfälische"));
        assert!(!compounds.contains("e-mail"));
        // Normal broken word joins cleanly.
        assert!(should_join_hyphenated_line(
            "early inter-".chars(),
            "ventions work".chars(),
            &compounds,
        ));
        // Known in-page compound keeps its real hyphen.
        assert!(!should_join_hyphenated_line(
            "Die nordrhein-".chars(),
            "westfälische Politik".chars(),
            &compounds,
        ));
        // Explicit soft hyphen still joins even if the compound appears mid-line.
        assert!(should_join_hyphenated_line(
            "Die nordrhein\u{AD}".chars(),
            "westfälische Politik".chars(),
            &compounds,
        ));
        // Multi-hyphenated compound token (`state-of-the-\nart`) keeps its hyphen.
        assert!(!should_join_hyphenated_line(
            "using state-of-the-".chars(),
            "art tools".chars(),
            &HashSet::new(),
        ));
    }

    #[test]
    fn scripts() {
        assert!(is_rtl('\u{5D0}') && !is_rtl('a') && !is_rtl('\u{661}'));
        assert!(is_ideographic('漢') && is_ideographic('。') && !is_ideographic('é'));
    }
}
