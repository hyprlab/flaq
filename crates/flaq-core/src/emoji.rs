//! Where emoji are in text: pictographs and symbols, with the joiners,
//! skin tones and selectors that make them one emoji. The apps draw these
//! ranges with an emoji font of their own.

use std::ops::Range;

/// Drawn as an emoji whatever follows: pictographs, symbols, flags' letters.
fn pictographic(c: char) -> bool {
    matches!(c as u32,
        0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0x2300..=0x23FF | 0x2B00..=0x2BFF
        | 0x3030 | 0x303D | 0x3297 | 0x3299)
}

/// Joins or modifies the emoji before it: ZWJ, the emoji presentation
/// selector, the keycap, tag characters.
fn joiner(c: char) -> bool {
    matches!(c as u32, 0x200D | 0xFE0F | 0x20E3 | 0xE0020..=0xE007F)
}

/// The byte ranges of `text` that are emoji, merged where they touch.
pub fn ranges(text: &str) -> Vec<Range<usize>> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut out: Vec<Range<usize>> = Vec::new();
    let mut prev_emoji = false;
    for (i, &(at, c)) in chars.iter().enumerate() {
        // A text character asked for as an emoji: "©️", "1️⃣", "↔️".
        let asked = chars.get(i + 1).is_some_and(|(_, n)| matches!(*n as u32, 0xFE0F | 0x20E3));
        let emoji = pictographic(c) || asked || (prev_emoji && joiner(c));
        if emoji {
            let end = at + c.len_utf8();
            match out.last_mut() {
                Some(last) if last.end == at => last.end = end,
                _ => out.push(at..end),
            }
        }
        prev_emoji = emoji;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emoji_and_their_joiners_are_found() {
        let text = "hi 👍🏽 ok 👨‍👩‍👧 1️⃣ ©️ © 🇫🇷!";
        let got: Vec<&str> = ranges(text).into_iter().map(|r| &text[r]).collect();
        assert_eq!(got, ["👍🏽", "👨‍👩‍👧", "1️⃣", "©️", "🇫🇷"]);
    }
}
