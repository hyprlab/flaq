//! Message text, drawn from flaq_core::markup's blocks with Flaq's look
//! (docs/DESIGN.md): bold, italic, strike, inline and block
//! code, links, quotes, and mentions with today's names.

use std::collections::HashMap;

use flaq_core::markup::{Atom, Block, Line, Span};
use flaq_core::models::{Conversation, User};
use gpui_kit::component::theme::Theme;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Div, ElementId, Font, FontStyle, FontWeight, Hsla, InteractiveText, SharedString,
    StrikethroughStyle, StyledText, TextRun, UnderlineStyle, div, font, px,
};

use crate::palette::Palette;

/// What mentions and custom emoji are drawn with.
pub struct Names<'a> {
    pub users: &'a HashMap<i64, User>,
    pub convs: &'a HashMap<i64, Conversation>,
    pub me: i64,
    /// The server's own emoji: name and picture's full address.
    pub emoji: &'a HashMap<String, String>,
}

struct Piece {
    text: String,
    run: TextRun,
    link: Option<String>,
    /// A custom emoji drawn in place of `text`.
    picture: Option<String>,
}

impl Piece {
    fn new(text: String, run: TextRun) -> Self {
        Self { text, run, link: None, picture: None }
    }
}

fn base_font(span: &Span, weight: FontWeight) -> Font {
    let mut f = font("Inter");
    f.weight = if span.style.bold { FontWeight::BOLD } else { weight };
    if span.style.italic {
        f.style = FontStyle::Italic;
    }
    f
}

fn run(len: usize, font: Font, color: Hsla) -> TextRun {
    TextRun { len, font, color, background_color: None, underline: None, strikethrough: None }
}

fn piece(span: &Span, names: &Names, p: &Palette, mono: &SharedString) -> Piece {
    let f = base_font(span, FontWeight::NORMAL);
    let mention = |text: String, me: bool| {
        let mut r =
            run(text.len(), Font { weight: FontWeight::SEMIBOLD, ..f.clone() }, if me { p.ink } else { p.mention_ink });
        r.background_color = Some(if me { gpui_kit::rgba(0xFFC40047).into() } else { p.wash });
        Piece::new(text, r)
    };
    let mut out = match &span.atom {
        Atom::Text(t) => Piece::new(t.clone(), run(t.len(), f, p.ink)),
        Atom::Code(code) => {
            let mut r = run(code.len(), Font { family: mono.clone(), ..font("") }, p.code_ink);
            r.background_color = Some(p.field);
            Piece::new(code.clone(), r)
        }
        Atom::Link(url) => {
            let mut r = run(url.len(), f, p.accent);
            r.underline = Some(UnderlineStyle { thickness: px(1.), color: Some(p.accent), wavy: false });
            Piece { link: Some(url.clone()), ..Piece::new(url.clone(), r) }
        }
        Atom::User(id) => {
            // Translators: a mention of someone this app doesn't know, after an @.
            let name = names.users.get(id).map_or_else(|| tr!("someone"), |u| u.display_name.clone());
            mention(format!("@{name}"), *id == names.me)
        }
        Atom::Channel(id) => {
            // Translators: a link to a channel you can't see, after a #, written as a channel's name is.
            let name = names.convs.get(id).map_or_else(|| tr!("private-channel"), |c| c.name.clone());
            mention(format!("#{name}"), false)
        }
        Atom::All(word) => mention(format!("@{word}"), true),
        Atom::Emoji(name) => {
            let text = match crate::emoji_picker::standard(name) {
                Some(e) => e.to_owned(),
                None => format!(":{name}:"),
            };
            let picture = names.emoji.get(name).cloned();
            Piece { picture, ..Piece::new(text.clone(), run(text.len(), f, p.ink)) }
        }
    };
    if span.style.strike {
        out.run.strikethrough = Some(StrikethroughStyle { thickness: px(1.), color: Some(out.run.color) });
    }
    out
}

/// A line with custom emoji in it: its words and pictures laid out one by
/// one, wrapping between words. A line of nothing but emoji draws them
/// large, as Discord does.
fn with_pictures(pieces: Vec<Piece>, cx: &App) -> AnyElement {
    let only_emoji = pieces.iter().all(|p| p.picture.is_some() || p.text.trim().is_empty());
    let size = if only_emoji { 48. } else { 22. };
    let mut out = div().flex().flex_wrap().items_center();
    for piece in pieces {
        if let Some(url) = piece.picture {
            out = out.child(crate::emoji::custom(&url, size, cx).mx(px(1.)));
            continue;
        }
        // Each word keeps its run, with the space after it, so lines break between words.
        for word in piece.text.split_inclusive(' ') {
            // A space at a word's end would be dropped at the wrap: kept as a no-break one.
            let shown = word.replace(' ', "\u{a0}");
            let run = TextRun { len: shown.len(), ..piece.run.clone() };
            let runs = crate::emoji::with_emoji_font(&shown, vec![run]);
            let text = StyledText::new(shown).with_runs(runs);
            out = out.child(div().whitespace_nowrap().child(text));
        }
    }
    out.into_any_element()
}

fn line(id: ElementId, spans: &Line, names: &Names, p: &Palette, mono: &SharedString, cx: &App) -> AnyElement {
    let pieces: Vec<Piece> = spans.iter().map(|s| piece(s, names, p, mono)).collect();
    if pieces.is_empty() {
        return div().h(px(22.5)).into_any_element();
    }
    if pieces.iter().any(|p| p.picture.is_some()) {
        return with_pictures(pieces, cx);
    }
    let mut text = String::new();
    let (mut runs, mut links, mut ranges) = (Vec::new(), Vec::new(), Vec::new());
    for piece in pieces {
        if let Some(url) = piece.link {
            ranges.push(text.len()..text.len() + piece.text.len());
            links.push(url);
        }
        text.push_str(&piece.text);
        runs.push(piece.run);
    }
    let runs = crate::emoji::with_emoji_font(&text, runs);
    let styled = StyledText::new(text).with_runs(runs);
    if ranges.is_empty() {
        return div().child(styled).into_any_element();
    }
    InteractiveText::new(id, styled)
        .on_click(ranges, move |ix, window, cx| crate::links::open(&links[ix], window, cx))
        .into_any_element()
}

/// The body of a message: its blocks, stacked.
pub fn body(id: impl Into<SharedString>, blocks: &[Block], names: &Names, cx: &App) -> Div {
    let p = crate::palette::palette(cx);
    let mono = Theme::global(cx).mono_font_family.clone();
    let id: SharedString = id.into();
    let key = |n: usize| ElementId::Name(format!("{id}-{n}").into());
    let mut out = div().flex().flex_col().text_size(px(15.)).line_height(px(22.5)).text_color(p.ink);
    for (n, block) in blocks.iter().enumerate() {
        out = out.child(match block {
            Block::Line(spans) => line(key(n), spans, names, &p, &mono, cx),
            Block::Quote(lines) => div()
                .my(px(4.))
                .pl(px(12.))
                .border_l(px(3.))
                .border_color(p.line_strong)
                .text_color(p.muted)
                .children(
                    lines.iter().enumerate().map(|(i, l)| line(key(n * 1000 + i), l, names, &muted(p), &mono, cx)),
                )
                .into_any_element(),
            Block::Pre(code) => div()
                .my(px(6.))
                .px(px(12.))
                .py(px(10.))
                .rounded(px(10.))
                .bg(p.field)
                .border_1()
                .border_color(p.line)
                .font_family(mono.clone())
                .text_size(px(13.))
                .line_height(px(19.5))
                .child(code.clone())
                .into_any_element(),
        });
    }
    out
}

/// Quotes draw their text muted.
fn muted(p: Palette) -> Palette {
    Palette { ink: p.muted, ..p }
}
