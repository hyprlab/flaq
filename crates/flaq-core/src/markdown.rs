//! Message text by Discord's rules (format 2; markup.rs keeps Flaq's first
//! rules for messages written before): ```code blocks``` with a language,
//! `code`, links, <bracketed> links and [masked](https://...) links, the <@7> <@&3> <#3> <!here>
//! tokens, <t:1700000000:R> times and :emoji: are lifted out first, so
//! nothing inside them is formatted; a backslash keeps a mark as it is; then
//! ||spoiler||, **bold**, __underline__, *italic* or _italic_, ~~strike~~;
//! then each line: `#`, `##`, `###` headings, `-#` subtext, `-`, `*` and
//! `1.` list items (two spaces a level), `>` quotes, and `>>>`, which quotes
//! the rest.

use std::sync::LazyLock;

use fancy_regex::Regex;

use crate::markup::{Atom, Block, CODE, HOLE, Line, MARKS, SHORTCODE, lift, re, spans, token};

static FENCE: LazyLock<Regex> = LazyLock::new(|| re(r"```(?:([A-Za-z0-9_+#.-]{1,20})\n)?\n?([\s\S]*?)```\n?"));
/// A link: it ends before `>` and `|`, so `<link>` and `||link||` keep their marks.
static URL: LazyLock<Regex> = LazyLock::new(|| re(r#"\bhttps?://[^\s<>|]+[^\s<>|.,:;"')\]!?*_~]"#));
/// `<https://...>`: a link shown without its brackets, and without a preview.
static BRACKETED: LazyLock<Regex> = LazyLock::new(|| re(r"<(https?://[^\s>]+)>"));
static MASKED: LazyLock<Regex> = LazyLock::new(|| re(r"\[([^\]\n]{1,200})\]\((https?://[^\s)]+)\)"));
static TOKEN: LazyLock<Regex> = LazyLock::new(|| re(r"<(@&|@|#)(\d+)>|<!(here|channel|everyone)>"));
static TIME: LazyLock<Regex> = LazyLock::new(|| re(r"<t:(-?\d{1,13})(?::([tTdDfFR]))?>"));
static ESCAPE: LazyLock<Regex> = LazyLock::new(|| re(r"\\([*_~|`>#\-\\\[\]()])"));
static EMPHASIS: LazyLock<[(Regex, usize); 6]> = LazyLock::new(|| {
    let (edge, end) = (r"(^|[\s\S]?)", r"");
    let pair = |m: &str, inner: &str| re(&format!(r"{edge}{m}(?!\s)({inner}+?)(?<!\s){m}{end}"));
    [
        (pair(r"\|\|", r"[^\n]"), 4),
        (pair(r"\*\*", r"[^\n]"), 0),
        (pair(r"__", r"[^\n]"), 3),
        (pair(r"\*", r"[^*\n]"), 1),
        (re(r"(^|[\s(>\x{0}\x{E000}-\x{E009}])_(?!\s)([^_\n]+?)_(?=$|[\s).,!?:;<\x{0}\x{E000}-\x{E009}])"), 1),
        (pair(r"~~", r"[^\n]"), 2),
    ]
});

fn hole(holes: &mut Vec<Atom>, atom: Atom) -> String {
    holes.push(atom);
    format!("{HOLE}{}{HOLE}", holes.len() - 1)
}

fn emphasize(text: &str) -> String {
    let mut out = text.to_owned();
    for (pattern, mark) in EMPHASIS.iter() {
        let (open, close) = MARKS[*mark];
        out = pattern.replace_all(&out, format!("${{1}}{open}${{2}}{close}").as_str()).into_owned();
    }
    out
}

/// Inline text: the parts that keep their characters lifted, then styles.
fn inline(text: &str, holes: &mut Vec<Atom>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for caps in ESCAPE.captures_iter(text).flatten() {
        let whole = caps.get(0).expect("group 0");
        out.push_str(&text[last..whole.start()]);
        out.push_str(&hole(holes, Atom::Text(caps[1].to_owned())));
        last = whole.end();
    }
    out.push_str(&text[last..]);
    let lifted = lift(&out, &CODE, holes, |c| Atom::Code(c[1].to_owned()));
    let lifted = lift(&lifted, &MASKED, holes, |c| Atom::Masked { label: c[1].to_owned(), url: c[2].to_owned() });
    let lifted = lift(&lifted, &BRACKETED, holes, |c| Atom::Link(c[1].to_owned()));
    let lifted = lift(&lifted, &URL, holes, |c| Atom::Link(c[0].to_owned()));
    let lifted = lift(&lifted, &TIME, holes, |c| {
        let style = c.get(2).and_then(|m| m.as_str().chars().next()).unwrap_or('f');
        Atom::Time(c[1].parse().unwrap_or(0), style)
    });
    let lifted = lift(&lifted, &TOKEN, holes, |c| {
        if c.get(1).is_some_and(|m| m.as_str() == "@&") { Atom::Role(c[2].parse().unwrap_or(0)) } else { token(c) }
    });
    let lifted = lift(&lifted, &SHORTCODE, holes, |c| Atom::Emoji(c[1].to_owned()));
    emphasize(&lifted)
}

/// One line of prose as its block: a heading, subtext, a list item or a line.
fn block(line: &str, holes: &[Atom]) -> Block {
    for (prefix, level) in [("### ", 3), ("## ", 2), ("# ", 1)] {
        if let Some(rest) = line.strip_prefix(prefix) {
            return Block::Heading(level, spans(rest, holes));
        }
    }
    if let Some(rest) = line.strip_prefix("-# ") {
        return Block::Subtext(spans(rest, holes));
    }
    let indent = line.len() - line.trim_start_matches(' ').len();
    let trimmed = &line[indent..];
    let depth = (indent / 2).min(4) as u8;
    if let Some(rest) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
        return Block::Item { number: None, depth, line: spans(rest, holes) };
    }
    if let Some((n, rest)) = trimmed.split_once(". ")
        && let Ok(number) = n.parse::<u32>()
        && n.len() <= 9
    {
        return Block::Item { number: Some(number), depth, line: spans(rest, holes) };
    }
    Block::Line(spans(line, holes))
}

/// The blocks of one stretch of text between code blocks.
fn prose(text: &str, out: &mut Vec<Block>) {
    let mut holes = Vec::new();
    let marked = inline(text, &mut holes);
    let mut quote: Vec<Line> = Vec::new();
    let mut lines = marked.split('\n');
    while let Some(line) = lines.next() {
        if let Some(rest) = line.strip_prefix(">>> ") {
            quote.push(spans(rest, &holes));
            quote.extend(lines.by_ref().map(|l| spans(l, &holes)));
            break;
        }
        if let Some(rest) = line.strip_prefix("> ").or_else(|| (line == ">").then_some("")) {
            quote.push(spans(rest, &holes));
            continue;
        }
        if !quote.is_empty() {
            out.push(Block::Quote(std::mem::take(&mut quote)));
        }
        out.push(block(line, &holes));
    }
    if !quote.is_empty() {
        out.push(Block::Quote(quote));
    }
}

/// Text by Discord's rules, as blocks.
pub fn parse(text: &str) -> Vec<Block> {
    let text = text.replace(HOLE, "");
    let mut out = Vec::new();
    let mut last = 0;
    let fences: Vec<_> = FENCE.captures_iter(&text).flatten().collect();
    for caps in fences.iter().map(Some).chain([None]) {
        let (start, end) = caps.map_or((text.len(), text.len()), |c| {
            let m = c.get(0).expect("group 0");
            (m.start(), m.end())
        });
        let before = text[last..start].strip_suffix('\n').unwrap_or(&text[last..start]);
        if !before.is_empty() || caps.is_none() && out.is_empty() {
            prose(before, &mut out);
        }
        if let Some(c) = caps {
            let code = c[2].strip_suffix('\n').unwrap_or(&c[2]).to_owned();
            let lang = c.get(1).map(|m| m.as_str().to_lowercase()).unwrap_or_default();
            out.push(Block::Code { lang, code });
        }
        last = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::parse;
    use crate::markup::{Atom, Block, Span, Style};

    fn styled(text: &str, style: Style) -> Span {
        Span { atom: Atom::Text(text.into()), style }
    }

    fn line(blocks: &[Block], n: usize) -> &Vec<Span> {
        match &blocks[n] {
            Block::Line(l) | Block::Heading(_, l) | Block::Subtext(l) => l,
            Block::Item { line, .. } => line,
            other => panic!("not a line: {other:?}"),
        }
    }

    #[test]
    fn discords_emphasis() {
        let blocks = parse("**bold** *it* _it_ __under__ ~~gone~~ ||secret|| snake_case");
        let l = line(&blocks, 0);
        let plain = Style::default();
        assert_eq!(l[0], styled("bold", Style { bold: true, ..plain }));
        assert_eq!(l[2], styled("it", Style { italic: true, ..plain }));
        assert_eq!(l[4], styled("it", Style { italic: true, ..plain }));
        assert_eq!(l[6], styled("under", Style { underline: true, ..plain }));
        assert_eq!(l[8], styled("gone", Style { strike: true, ..plain }));
        assert_eq!(l[10], styled("secret", Style { spoiler: true, ..plain }));
        assert_eq!(l[11], styled(" snake_case", plain));
    }

    #[test]
    fn blocks_of_every_kind() {
        let text = "# Title\n## Part\n-# small print\n- one\n  - nested\n2. two\n> quoted\nplain\n```rust\nfn x() {}\n```\n>>> all\nof this";
        let blocks = parse(text);
        assert!(matches!(&blocks[0], Block::Heading(1, _)));
        assert!(matches!(&blocks[1], Block::Heading(2, _)));
        assert!(matches!(&blocks[2], Block::Subtext(_)));
        assert!(matches!(&blocks[3], Block::Item { number: None, depth: 0, .. }));
        assert!(matches!(&blocks[4], Block::Item { number: None, depth: 1, .. }));
        assert!(matches!(&blocks[5], Block::Item { number: Some(2), .. }));
        assert!(matches!(&blocks[6], Block::Quote(q) if q.len() == 1));
        assert!(matches!(&blocks[7], Block::Line(_)));
        assert_eq!(blocks[8], Block::Code { lang: "rust".into(), code: "fn x() {}".into() });
        assert!(matches!(&blocks[9], Block::Quote(q) if q.len() == 2));
    }

    #[test]
    fn what_is_lifted_out_keeps_its_characters() {
        let blocks =
            parse("see [the **docs**](https://example.com/a) at <t:1700000000:R>, `**x**`, <@&3> and \\*not\\*");
        let l = line(&blocks, 0);
        assert_eq!(l[1].atom, Atom::Masked { label: "the **docs**".into(), url: "https://example.com/a".into() });
        assert_eq!(l[3].atom, Atom::Time(1_700_000_000, 'R'));
        assert_eq!(l[5].atom, Atom::Code("**x**".into()));
        assert_eq!(l[7].atom, Atom::Role(3));
        assert_eq!(l[9].atom, Atom::Text("*".into()));
    }

    #[test]
    fn links_keep_clear_of_brackets_and_spoilers() {
        let l = parse("<https://a.example/x> ||https://b.example||");
        let l = line(&l, 0);
        assert_eq!(l[0].atom, Atom::Link("https://a.example/x".into()));
        assert_eq!(l[2].atom, Atom::Link("https://b.example".into()));
        assert!(l[2].style.spoiler);
    }
}
