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
    StrikethroughStyle, StyledText, TextRun, UnderlineStyle, div, font,
};

use crate::palette::Palette;
use crate::zoom::{chat_px, px};

/// What mentions and custom emoji are drawn with.
pub struct Names<'a> {
    pub users: &'a HashMap<i64, User>,
    pub convs: &'a HashMap<i64, Conversation>,
    pub me: i64,
    /// The server's own emoji: name and picture's full address.
    pub emoji: &'a HashMap<String, String>,
    pub roles: &'a [flaq_core::models::Role],
    /// The message's spoilers are shown.
    pub revealed: bool,
}

struct Piece {
    text: String,
    run: TextRun,
    link: Option<String>,
    /// An emoji drawn in place of `text`.
    picture: Option<Picture>,
}

#[derive(Clone)]
enum Picture {
    /// A standard emoji, by its name in the pack (emoji.rs).
    Emoji(String),
    /// A custom emoji, by its picture's full address (pictures.rs).
    Custom(String),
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

fn piece(span: &Span, names: &Names, p: &Palette, mono: &SharedString, weight: FontWeight) -> Piece {
    let f = base_font(span, weight);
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
        Atom::Role(id) => {
            let role = names.roles.iter().find(|r| r.id == *id);
            let name = role.map_or_else(|| tr!("deleted-role"), |r| r.name.clone());
            let mut piece = mention(format!("@{name}"), false);
            if let Some(color) = role.filter(|r| r.color != 0).map(|r| gpui_kit::rgb(r.color as u32)) {
                piece.run.color = color.into();
                piece.run.background_color = Some(Hsla::from(color).opacity(0.15));
            }
            piece
        }
        Atom::Masked { label, url } => {
            let mut r = run(label.len(), f, p.accent);
            r.underline = Some(UnderlineStyle { thickness: px(1.), color: Some(p.accent), wavy: false });
            Piece { link: Some(url.clone()), ..Piece::new(label.clone(), r) }
        }
        Atom::Time(unix, style) => {
            let text = crate::time::stamp(*unix, *style);
            let mut r = run(text.len(), f, p.ink);
            r.background_color = Some(p.field);
            Piece::new(text, r)
        }
        Atom::Emoji(name) => {
            let text = match crate::emoji_picker::standard(name) {
                Some(e) => e.to_owned(),
                None => format!(":{name}:"),
            };
            let picture = names.emoji.get(name).cloned().map(Picture::Custom);
            Piece { picture, ..Piece::new(text.clone(), run(text.len(), f, p.ink)) }
        }
    };
    if span.style.strike {
        out.run.strikethrough = Some(StrikethroughStyle { thickness: px(1.), color: Some(out.run.color) });
    }
    if span.style.underline && out.run.underline.is_none() {
        out.run.underline = Some(UnderlineStyle { thickness: px(1.), color: Some(out.run.color), wavy: false });
    }
    if span.style.spoiler {
        // Hidden behind a bar until the message's spoilers are shown.
        let bar = if names.revealed { p.field } else { p.line_strong };
        out.run.background_color = Some(bar);
        if !names.revealed {
            out.run.color = p.line_strong;
            out.link = None;
        }
    }
    out
}

/// The pieces again, each emoji in their text its own piece with its picture.
fn with_emoji(pieces: Vec<Piece>) -> Vec<Piece> {
    let mut out = Vec::with_capacity(pieces.len());
    for piece in pieces {
        if piece.picture.is_some() {
            out.push(piece);
            continue;
        }
        for part in crate::emoji::parts(&piece.text) {
            let (text, picture) = match part {
                crate::emoji::Part::Text(t) => (t, None),
                crate::emoji::Part::Emoji(name) => (String::new(), Some(Picture::Emoji(name))),
            };
            let run = TextRun { len: text.len(), ..piece.run.clone() };
            out.push(Piece { text, run, link: piece.link.clone(), picture });
        }
    }
    out
}

/// Discord draws a message of nothing but emoji, up to this many, large.
const JUMBO: usize = 27;

/// A line with emoji in it: its words and pictures laid out one by one,
/// wrapping between words. A line of nothing but emoji draws them large.
fn with_pictures(id: ElementId, pieces: Vec<Piece>, cx: &App) -> AnyElement {
    let pictures = pieces.iter().filter(|p| p.picture.is_some()).count();
    let only_emoji = pictures <= JUMBO && pieces.iter().all(|p| p.picture.is_some() || p.text.trim().is_empty());
    let size = if only_emoji { 48. } else { 22. };
    let mut out = div().flex().flex_wrap().items_center();
    for (n, piece) in pieces.into_iter().enumerate() {
        match piece.picture {
            Some(Picture::Emoji(name)) => out = out.child(crate::emoji::picture(&name, size).mx(px(1.))),
            Some(Picture::Custom(url)) => out = out.child(crate::emoji::custom(&url, size, cx).mx(px(1.))),
            None => {
                // Each word keeps its run, with the space after it, so lines break between words.
                for (w, word) in piece.text.split_inclusive(' ').enumerate() {
                    // A space at a word's end would be dropped at the wrap: kept as a no-break one.
                    let shown = word.replace(' ', "\u{a0}");
                    let run = TextRun { len: shown.len(), ..piece.run.clone() };
                    let text = StyledText::new(shown).with_runs(vec![run]);
                    let word = div().whitespace_nowrap().child(text);
                    out = out.child(match piece.link.clone() {
                        Some(url) => word
                            .id(ElementId::Name(format!("{id}-{n}-{w}").into()))
                            .cursor_pointer()
                            .on_click(move |_, window, cx| crate::links::open(&url, window, cx))
                            .into_any_element(),
                        None => word.into_any_element(),
                    });
                }
            }
        }
    }
    out.into_any_element()
}

fn line(id: ElementId, spans: &Line, names: &Names, p: &Palette, mono: &SharedString, cx: &App) -> AnyElement {
    weighted(id, spans, names, p, mono, FontWeight::NORMAL, cx)
}

/// A line whose plain text is `weight`: a heading's is bold.
fn weighted(
    id: ElementId,
    spans: &Line,
    names: &Names,
    p: &Palette,
    mono: &SharedString,
    weight: FontWeight,
    cx: &App,
) -> AnyElement {
    let pieces: Vec<Piece> = spans.iter().map(|s| piece(s, names, p, mono, weight)).collect();
    if pieces.is_empty() {
        return div().h(px(22.5)).into_any_element();
    }
    let pieces = with_emoji(pieces);
    if pieces.iter().any(|p| p.picture.is_some()) {
        return with_pictures(id, pieces, cx);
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
    let mut out = div().flex().flex_col().text_size(chat_px(15.)).line_height(chat_px(22.5)).text_color(p.ink);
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
            Block::Pre(code) => code_block(&p, &mono, "", code),
            Block::Code { lang, code } => code_block(&p, &mono, lang, code),
            Block::Heading(level, l) => {
                let (size, height) = match level {
                    1 => (24., 32.),
                    2 => (20., 28.),
                    _ => (17., 24.),
                };
                div()
                    .mt(px(6.))
                    .text_size(chat_px(size))
                    .line_height(chat_px(height))
                    .child(weighted(key(n), l, names, &p, &mono, FontWeight::EXTRA_BOLD, cx))
                    .into_any_element()
            }
            Block::Subtext(l) => div()
                .text_size(chat_px(12.5))
                .line_height(chat_px(18.))
                .child(line(key(n), l, names, &muted(p), &mono, cx))
                .into_any_element(),
            Block::Item { number, depth, line: l } => {
                let marker = number.map_or_else(|| "•".to_owned(), |n| format!("{n}."));
                div()
                    .flex()
                    .pl(px(6. + f32::from(*depth) * 20.))
                    .child(div().w(px(22.)).flex_none().text_color(p.muted).child(marker))
                    .child(div().flex_1().min_w_0().child(line(key(n), l, names, &p, &mono, cx)))
                    .into_any_element()
            }
        });
    }
    out
}

/// A code block, colored for its language (highlight.rs), named in its corner.
fn code_block(p: &Palette, mono: &SharedString, lang: &str, code: &str) -> AnyElement {
    let font = Font { family: mono.clone(), ..font("") };
    let runs = crate::highlight::runs(code, lang, &font, p);
    div()
        .relative()
        .my(px(6.))
        .px(px(12.))
        .py(px(10.))
        .rounded(px(10.))
        .bg(p.field)
        .border_1()
        .border_color(p.line)
        .font_family(mono.clone())
        .text_size(chat_px(13.))
        .line_height(chat_px(19.5))
        .children((!lang.is_empty()).then(|| {
            div().absolute().top(px(6.)).right(px(10.)).text_size(px(11.)).text_color(p.faint).child(lang.to_owned())
        }))
        .child(StyledText::new(code.to_owned()).with_runs(runs))
        .into_any_element()
}

/// Quotes draw their text muted.
fn muted(p: Palette) -> Palette {
    Palette { ink: p.muted, ..p }
}
