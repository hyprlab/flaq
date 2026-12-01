//! Message text to a structure the app draws, Slack's way, by Flaq's
//! formatting rules: ```blocks```, `code`, links, the <@7> <#3> <!here>
//! tokens and :emoji: shortcodes are lifted out first, so nothing inside them
//! is formatted; then *bold*, _italic_ and ~strike~; then > quotes.

use std::sync::LazyLock;

use fancy_regex::Regex;

#[derive(Clone, Debug, PartialEq)]
pub enum Atom {
    Text(String),
    Code(String),
    Link(String),
    User(i64),
    Channel(i64),
    /// @here, @channel, @everyone.
    All(String),
    /// `:name:`, a shortcode: a custom emoji, a standard one, or neither,
    /// as the app knows them.
    Emoji(String),
    /// `<@&7>`, a role.
    Role(i64),
    /// `[label](https://...)`, a link under other words.
    Masked {
        label: String,
        url: String,
    },
    /// `<t:1700000000:R>`, a moment shown in each reader's time: its Unix
    /// time and Discord's style letter (t T d D f F R).
    Time(i64, char),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub underline: bool,
    pub spoiler: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub atom: Atom,
    pub style: Style,
}

/// One line of spans.
pub type Line = Vec<Span>;

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Line(Line),
    Quote(Vec<Line>),
    Pre(String),
    /// A code block with its language, as Discord writes ```rust.
    Code {
        lang: String,
        code: String,
    },
    /// `#`, `##` or `###`: 1, 2 or 3.
    Heading(u8, Line),
    /// `-#`: small, muted text.
    Subtext(Line),
    /// A list item: its number for `1.`, how deep it is, and its text.
    Item {
        number: Option<u32>,
        depth: u8,
        line: Line,
    },
}

pub(crate) const HOLE: char = '\u{0}';
/// Where each style begins and ends in text being parsed: bold, italic,
/// strike, underline and spoiler.
pub(crate) const MARKS: [(char, char); 5] = [
    ('\u{E000}', '\u{E001}'),
    ('\u{E002}', '\u{E003}'),
    ('\u{E004}', '\u{E005}'),
    ('\u{E006}', '\u{E007}'),
    ('\u{E008}', '\u{E009}'),
];

pub(crate) fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("valid pattern")
}

pub(crate) static PRE: LazyLock<Regex> = LazyLock::new(|| re(r"```\n?([\s\S]*?)```\n?"));
pub(crate) static CODE: LazyLock<Regex> = LazyLock::new(|| re(r"`([^`\n]+)`"));
pub(crate) static URL: LazyLock<Regex> = LazyLock::new(|| re(r#"\bhttps?://[^\s<]+[^\s<.,:;"')\]!?*_~]"#));
static TOKEN: LazyLock<Regex> = LazyLock::new(|| re(r"<(@|#)(\d+)>|<!(here|channel|everyone)>"));
pub(crate) static SHORTCODE: LazyLock<Regex> = LazyLock::new(|| re(r"(?<![\w:]):([a-z0-9_+-]{1,64}):(?![\w:])"));
static EMPHASIS: LazyLock<[Regex; 3]> = LazyLock::new(|| {
    let (edge, end) = (r"(^|[\s(>\x{0}])", r"(?=$|[\s).,!?:;<\x{0}])");
    ['*', '_', '~'].map(|c| re(&format!(r"{edge}\{c}(?!\s)([^\{c}\n]+?)\{c}{end}")))
});

fn hole(holes: &mut Vec<Atom>, atom: Atom) -> String {
    holes.push(atom);
    format!("{HOLE}{}{HOLE}", holes.len() - 1)
}

pub(crate) fn lift(
    text: &str,
    pattern: &Regex,
    holes: &mut Vec<Atom>,
    make: impl Fn(&fancy_regex::Captures) -> Atom,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for caps in pattern.captures_iter(text).flatten() {
        let whole = caps.get(0).expect("group 0");
        out.push_str(&text[last..whole.start()]);
        out.push_str(&hole(holes, make(&caps)));
        last = whole.end();
    }
    out.push_str(&text[last..]);
    out
}

pub(crate) fn token(caps: &fancy_regex::Captures) -> Atom {
    if let Some(all) = caps.get(3) {
        return Atom::All(all.as_str().to_owned());
    }
    let id = caps[2].parse().unwrap_or(0);
    if &caps[1] == "@" { Atom::User(id) } else { Atom::Channel(id) }
}

fn emphasize(text: &str) -> String {
    let mut out = text.to_owned();
    for (pattern, (open, close)) in EMPHASIS.iter().zip(MARKS) {
        out = pattern.replace_all(&out, format!("${{1}}{open}${{2}}{close}").as_str()).into_owned();
    }
    out
}

/// Walks a line with its marks and holes into styled spans.
pub(crate) fn spans(line: &str, holes: &[Atom]) -> Line {
    let (mut out, mut style, mut text) = (Vec::new(), Style::default(), String::new());
    let mut chars = line.chars();
    let flush = |text: &mut String, out: &mut Line, style: Style| {
        if !text.is_empty() {
            out.push(Span { atom: Atom::Text(std::mem::take(text)), style });
        }
    };
    while let Some(c) = chars.next() {
        let mark = MARKS.iter().position(|(o, c2)| c == *o || c == *c2);
        if let Some(i) = mark {
            flush(&mut text, &mut out, style);
            let on = c == MARKS[i].0;
            match i {
                0 => style.bold = on,
                1 => style.italic = on,
                2 => style.strike = on,
                3 => style.underline = on,
                _ => style.spoiler = on,
            }
        } else if c == HOLE {
            flush(&mut text, &mut out, style);
            let n: String = chars.by_ref().take_while(|c| *c != HOLE).collect();
            if let Some(atom) = n.parse::<usize>().ok().and_then(|i| holes.get(i)) {
                out.push(Span { atom: atom.clone(), style });
            }
        } else {
            text.push(c);
        }
    }
    flush(&mut text, &mut out, style);
    out
}

/// The blocks of one stretch of text between code blocks.
fn prose(text: &str, holes: &[Atom], out: &mut Vec<Block>) {
    let mut quote: Vec<Line> = Vec::new();
    for line in text.split('\n') {
        if let Some(rest) = line.strip_prefix('>') {
            quote.push(spans(rest.strip_prefix(char::is_whitespace).unwrap_or(rest), holes));
            continue;
        }
        if !quote.is_empty() {
            out.push(Block::Quote(std::mem::take(&mut quote)));
        }
        out.push(Block::Line(spans(line, holes)));
    }
    if !quote.is_empty() {
        out.push(Block::Quote(quote));
    }
}

pub fn parse(text: &str) -> Vec<Block> {
    let text = text.replace(HOLE, "");
    let mut out = Vec::new();
    let mut last = 0;
    let blocks: Vec<_> = PRE.captures_iter(&text).flatten().collect();
    for caps in blocks.iter().map(Some).chain([None]) {
        let (start, end) = caps.map_or((text.len(), text.len()), |c| {
            let m = c.get(0).expect("group 0");
            (m.start(), m.end())
        });
        let before = text[last..start].strip_suffix('\n').unwrap_or(&text[last..start]);
        if !before.is_empty() || caps.is_none() && out.is_empty() {
            let mut holes = Vec::new();
            let lifted = lift(before, &CODE, &mut holes, |c| Atom::Code(c[1].to_owned()));
            let lifted = lift(&lifted, &URL, &mut holes, |c| Atom::Link(c[0].to_owned()));
            let lifted = lift(&lifted, &TOKEN, &mut holes, token);
            let lifted = lift(&lifted, &SHORTCODE, &mut holes, |c| Atom::Emoji(c[1].to_owned()));
            prose(&emphasize(&lifted), &holes, &mut out);
        }
        if let Some(c) = caps {
            out.push(Block::Pre(c[1].strip_suffix('\n').unwrap_or(&c[1]).to_owned()));
        }
        last = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str, style: Style) -> Span {
        Span { atom: Atom::Text(s.into()), style }
    }

    #[test]
    fn emphasis_and_tokens() {
        let bold = Style { bold: true, ..Style::default() };
        let blocks = parse("The *deploy* went to <@7>, see https://example.com/dash.");
        let Block::Line(line) = &blocks[0] else { panic!("a line") };
        assert_eq!(line[0], text("The ", Style::default()));
        assert_eq!(line[1], text("deploy", bold));
        assert_eq!(line[3].atom, Atom::User(7));
        assert_eq!(line[5].atom, Atom::Link("https://example.com/dash".into()));
        assert_eq!(line[6], text(".", Style::default()));
    }

    #[test]
    fn code_is_left_alone() {
        let blocks = parse("run `a *b* c` then\n```\nx = *y*\n```\nok");
        let Block::Line(line) = &blocks[0] else { panic!("a line") };
        assert_eq!(line[1].atom, Atom::Code("a *b* c".into()));
        assert_eq!(blocks[1], Block::Pre("x = *y*".into()));
        assert_eq!(blocks[2], Block::Line(vec![text("ok", Style::default())]));
    }

    #[test]
    fn quotes_group_lines() {
        let blocks = parse("> one\n>two\nafter");
        assert!(matches!(&blocks[0], Block::Quote(lines) if lines.len() == 2));
        assert!(matches!(&blocks[1], Block::Line(_)));
    }

    #[test]
    fn shortcodes_are_lifted_but_not_times() {
        let blocks = parse(":party_parrot: at 10:30:45, :+1:");
        let Block::Line(line) = &blocks[0] else { panic!("a line") };
        assert_eq!(line[0].atom, Atom::Emoji("party_parrot".into()));
        assert_eq!(line[1], text(" at 10:30:45, ", Style::default()));
        assert_eq!(line[2].atom, Atom::Emoji("+1".into()));
    }

    #[test]
    fn mid_word_marks_are_plain() {
        assert_eq!(parse("snake_case_name"), vec![Block::Line(vec![text("snake_case_name", Style::default())])]);
    }
}
