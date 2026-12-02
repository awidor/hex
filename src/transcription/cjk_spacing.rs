//! Chinese and Japanese are written without spaces, so the spaces between two
//! Han or kana characters and around full-width punctuation are dropped. A
//! space between Chinese and a Latin word or number is kept, and every space
//! in Korean is kept.

/// Joins non-empty trimmed transcript pieces: single ASCII spaces between
/// spaced scripts, and no space between adjacent spaceless CJK characters or
/// around full-width punctuation.
pub(crate) fn join_pieces<'a>(pieces: impl IntoIterator<Item = &'a str>) -> String {
    let mut out = String::new();
    for piece in pieces {
        let piece = piece.trim();
        if piece.is_empty() {
            continue;
        }
        if let (Some(before), Some(after)) = (out.chars().next_back(), piece.chars().next())
            && !((is_spaceless(before) && is_spaceless(after))
                || is_wide_punctuation(before)
                || is_wide_punctuation(after))
        {
            out.push(' ');
        }
        out.push_str(piece);
    }
    out
}

/// Spacing decision when joining `first` right after `previous` across CJK
/// characters or full-width punctuation; `None` when neither character triggers
/// a CJK rule so the caller's Latin rule decides.
pub(crate) fn cjk_join_space(previous: char, first: char, cjk_spacing: bool) -> Option<bool> {
    if is_wide_punctuation(previous)
        || is_wide_punctuation(first)
        || (is_spaceless(previous) && is_spaceless(first))
    {
        return Some(false);
    }
    if (is_han(previous) && first.is_ascii_alphanumeric())
        || (previous.is_ascii_alphanumeric() && is_han(first))
    {
        return Some(cjk_spacing);
    }
    None
}

/// A character Chinese or Japanese text sets without spaces around it.
pub(crate) fn is_spaceless(character: char) -> bool {
    is_han(character) || is_kana(character) || is_wide_punctuation(character)
}

/// Any East Asian script character (Han, Kana, or Hangul), used when breaking
/// mixed CJK and Latin identifier runs.
pub(crate) fn is_cjk_script(character: char) -> bool {
    is_han(character) || is_kana(character) || is_hangul(character)
}

pub(crate) fn is_han(character: char) -> bool {
    matches!(character,
        '\u{3400}'..='\u{4dbf}' // CJK Extension A
        | '\u{4e00}'..='\u{9fff}' // CJK Unified Ideographs
        | '\u{f900}'..='\u{faff}' // CJK Compatibility Ideographs
        | '\u{20000}'..='\u{2fa1f}' // CJK Extensions B and later
    )
}

pub(crate) fn is_kana(character: char) -> bool {
    matches!(character, '\u{3040}'..='\u{30ff}' | '\u{31f0}'..='\u{31ff}')
}

pub(crate) fn is_hangul(character: char) -> bool {
    matches!(character,
        '\u{1100}'..='\u{11ff}'
        | '\u{3130}'..='\u{318f}'
        | '\u{ac00}'..='\u{d7af}'
    )
}

/// CJK and full-width punctuation such as 。，、？！：；「」（）.
pub(crate) fn is_wide_punctuation(character: char) -> bool {
    matches!(character,
        '\u{3000}'..='\u{303f}'
        | '\u{ff01}'..='\u{ff0f}'
        | '\u{ff1a}'..='\u{ff20}'
        | '\u{ff3b}'..='\u{ff40}'
        | '\u{ff5b}'..='\u{ff65}'
    )
}

/// The full-width form Chinese writes for a half-width mark.
pub(crate) fn full_width(character: char) -> Option<char> {
    Some(match character {
        ',' => '，',
        '?' => '？',
        '!' => '！',
        ';' => '；',
        ':' => '：',
        '.' => '。',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_pieces_omits_spaces_only_between_spaceless_cjk_pieces() {
        assert_eq!(
            join_pieces(["First chunk.", "Second chunk."]),
            "First chunk. Second chunk."
        );
        assert_eq!(
            join_pieces(["帮我把这个功能", "合并到主分支"]),
            "帮我把这个功能合并到主分支"
        );
        assert_eq!(
            join_pieces(["帮我把这个", "PR merge 一下"]),
            "帮我把这个 PR merge 一下"
        );
        assert_eq!(
            join_pieces(["你好。", "Let's ship it."]),
            "你好。Let's ship it."
        );
    }
}
