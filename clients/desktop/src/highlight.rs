//! A code block's colors, a light touch as Discord gives them: keywords,
//! strings, numbers and comments for the languages people paste most, in
//! the palette's colors. A language it doesn't know stays plain.

use gpui_kit::{Font, Hsla, TextRun};

use crate::palette::Palette;

fn keywords(lang: &str) -> &'static [&'static str] {
    match lang {
        "rust" | "rs" => &[
            "fn", "let", "mut", "pub", "use", "mod", "struct", "enum", "impl", "trait", "for", "in", "if", "else",
            "match", "return", "async", "await", "move", "where", "self", "Self", "true", "false", "loop", "while",
            "const",
        ],
        "python" | "py" => &[
            "def", "class", "return", "if", "elif", "else", "for", "in", "while", "import", "from", "as", "with",
            "try", "except", "finally", "raise", "lambda", "None", "True", "False", "and", "or", "not", "async",
            "await",
        ],
        "js" | "javascript" | "ts" | "typescript" | "jsx" | "tsx" => &[
            "function",
            "const",
            "let",
            "var",
            "return",
            "if",
            "else",
            "for",
            "while",
            "class",
            "new",
            "import",
            "export",
            "from",
            "async",
            "await",
            "true",
            "false",
            "null",
            "undefined",
            "this",
            "of",
            "in",
            "=>",
        ],
        "sh" | "bash" | "shell" | "zsh" => {
            &["if", "then", "else", "fi", "for", "do", "done", "case", "esac", "function", "export", "local", "echo"]
        }
        "json" | "yaml" | "yml" | "toml" => &["true", "false", "null", "yes", "no"],
        "go" => &[
            "func", "package", "import", "var", "const", "type", "struct", "return", "if", "else", "for", "range", "go",
        ],
        _ => &[],
    }
}

fn comment(lang: &str) -> Option<&'static str> {
    match lang {
        "python" | "py" | "sh" | "bash" | "shell" | "zsh" | "yaml" | "yml" | "toml" => Some("#"),
        "" | "txt" | "text" | "json" => None,
        _ => Some("//"),
    }
}

/// The runs that color `code` in `lang`, the whole of it covered.
pub fn runs(code: &str, lang: &str, font: &Font, p: &Palette) -> Vec<TextRun> {
    let words = keywords(lang);
    let note = comment(lang);
    if words.is_empty() && note.is_none() {
        return vec![run(code.len(), font, p.ink)];
    }
    let mut out = Vec::new();
    let mut rest = code;
    while !rest.is_empty() {
        let (len, color) = token(rest, words, note, p);
        out.push(run(len, font, color));
        rest = &rest[len..];
    }
    out
}

/// The next token's length and color.
fn token(rest: &str, words: &[&str], note: Option<&str>, p: &Palette) -> (usize, Hsla) {
    let first = rest.chars().next().unwrap_or(' ');
    if note.is_some_and(|n| rest.starts_with(n)) {
        return (rest.find('\n').unwrap_or(rest.len()), p.faint);
    }
    if first == '"' || first == '\'' || first == '`' {
        let end = rest[1..].find([first, '\n']).map_or(rest.len(), |i| (i + 2).min(rest.len()));
        return (end, p.online);
    }
    if first.is_ascii_digit() {
        return (
            rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '_').unwrap_or(rest.len()),
            p.mention_ink,
        );
    }
    if first.is_alphanumeric() || first == '_' {
        let len = rest.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(rest.len());
        return (len, if words.contains(&&rest[..len]) { p.accent } else { p.ink });
    }
    (first.len_utf8(), p.ink)
}

fn run(len: usize, font: &Font, color: Hsla) -> TextRun {
    TextRun { len, font: font.clone(), color, background_color: None, underline: None, strikethrough: None }
}

#[cfg(test)]
mod tests {
    use super::{keywords, token};

    #[test]
    fn keywords_strings_and_comments_are_told_apart() {
        let p = crate::palette::DARK();
        let words = keywords("rust");
        assert_eq!(token("fn main", words, Some("//"), &p), (2, p.accent));
        assert_eq!(token("\"hi\" x", words, Some("//"), &p), (4, p.online));
        assert_eq!(token("// note\nx", words, Some("//"), &p), (7, p.faint));
        assert_eq!(token("42;", words, Some("//"), &p), (2, p.mention_ink));
    }
}
