//! What the composer offers as you type, as Discord does: after `@` people,
//! roles, @everyone and @here; after `#` channels; after `:` and two letters
//! emoji. The composer finds the word at the cursor and asks the workspace
//! (Suggest), which answers with what fits (autocomplete.rs); Up and Down
//! choose, Enter or a click puts it in place of the word, Escape closes.
//! (Tab is the text box's own, bound inside gpui-kit to indenting.) The
//! formatting buttons wrap what is selected in Discord's marks.

use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, Hsla, KeyDownEvent, Window, div};

use crate::composer::Composer;
use crate::palette::Palette;
use crate::ui::{clickable, icon};
use crate::zoom::px;

/// One thing the composer can put in place of the word being typed.
#[derive(Clone)]
pub struct Suggestion {
    pub label: String,
    pub detail: String,
    /// What replaces the word, a space after it.
    pub insert: String,
    pub icon: Option<&'static str>,
    /// A standard emoji's picture (emoji.rs), or a custom one's address.
    pub emoji: Option<String>,
    pub picture: Option<String>,
    pub color: Option<Hsla>,
}

/// The word at the cursor that asks for suggestions: its kind (@ # :) and
/// what follows it; None for anything else.
pub struct Suggest(pub Option<(char, String)>);

/// Where the word being completed starts, and its kind.
pub fn word_at(text: &str, cursor: usize) -> Option<(usize, char, String)> {
    let before = text.get(..cursor)?;
    let start =
        before.rfind(char::is_whitespace).map_or(0, |i| i + before[i..].chars().next().map_or(1, char::len_utf8));
    let word = &before[start..];
    let kind = word.chars().next()?;
    let query = word[kind.len_utf8()..].to_owned();
    let ok = match kind {
        '@' | '#' => query.chars().all(|c| c.is_alphanumeric() || "._-".contains(c)),
        // A bot's command, at the very start.
        '/' => start == 0 && query.chars().all(|c| c.is_alphanumeric() || "_-".contains(c)),
        ':' => query.chars().count() >= 2 && query.chars().all(|c| c.is_alphanumeric() || "_+-".contains(c)),
        _ => false,
    };
    ok.then_some((start, kind, query))
}

impl Composer {
    /// After each change: the word at the cursor, asked about or not.
    pub fn look_for_word(&mut self, cx: &mut Context<Self>) {
        let (text, cursor) = {
            let input = self.input.read(cx);
            (input.value().to_string(), input.cursor())
        };
        let found = word_at(&text, cursor);
        self.word = found.as_ref().map(|(start, kind, _)| (*start, *kind));
        if found.is_none() {
            self.suggestions.clear();
        }
        cx.emit(Suggest(found.map(|(_, kind, query)| (kind, query))));
    }

    pub fn set_suggestions(&mut self, list: Vec<Suggestion>, cx: &mut Context<Self>) {
        self.suggestions = list;
        self.picked = 0;
        cx.notify();
    }

    /// Puts the chosen suggestion in place of the word.
    pub fn accept(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(s), Some((start, _))) = (self.suggestions.get(ix).cloned(), self.word) else { return };
        self.input.update(cx, |input, cx| {
            let cursor = input.cursor();
            input.set_selected_range(start..cursor, cx);
            input.replace(format!("{} ", s.insert), window, cx);
        });
        (self.word, self.suggestions) = (None, Vec::new());
        cx.notify();
    }

    /// Up, Down and Escape while suggestions show: true when used.
    pub fn suggestion_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let n = self.suggestions.len();
        if n == 0 {
            return false;
        }
        match ev.keystroke.key.as_str() {
            "up" => self.picked = (self.picked + n - 1) % n,
            "down" => self.picked = (self.picked + 1) % n,
            // Enter reaches submit, which takes the suggestion instead of sending.
            "enter" => return false,
            "escape" => self.suggestions.clear(),
            _ => return false,
        }
        cx.notify();
        true
    }

    /// The list over the composer.
    pub fn render_suggestions(&self, p: &Palette, cx: &mut Context<Self>) -> Option<Div> {
        if self.suggestions.is_empty() {
            return None;
        }
        let rows = self.suggestions.iter().enumerate().map(|(ix, s)| {
            let face = match (&s.picture, &s.emoji, s.icon) {
                (Some(url), _, _) => crate::emoji::custom(url, 20., cx).into_any_element(),
                (_, Some(name), _) => crate::emoji::picture(name, 20.).into_any_element(),
                (_, _, Some(glyph)) => icon(glyph, 18., s.color.unwrap_or(p.muted)).into_any_element(),
                _ => div().size(px(18.)).into_any_element(),
            };
            clickable(div().id(("suggest", ix as u64)), p.hover)
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(10.))
                .py(px(6.))
                .rounded(px(8.))
                .when(ix == self.picked, |d| d.bg(p.selected))
                .on_click(cx.listener(move |this, _, window, cx| this.accept(ix, window, cx)))
                .child(face)
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(s.color.unwrap_or(p.ink))
                        .child(s.label.clone()),
                )
                .child(div().ml_auto().text_size(px(12.5)).text_color(p.faint).child(s.detail.clone()))
        });
        Some(
            div()
                .absolute()
                .bottom_full()
                .left_0()
                .right_0()
                .mb(px(6.))
                .p(px(6.))
                .rounded(px(12.))
                .bg(p.surface)
                .border_1()
                .border_color(p.line_strong)
                .shadow_lg()
                .flex()
                .flex_col()
                .children(rows),
        )
    }

    /// A formatting button: the selection between Discord's marks, or the
    /// marks alone with the cursor between them.
    pub fn wrap(&mut self, open: &str, close: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| {
            let chosen = input.selected_value().to_string();
            input.replace(format!("{open}{chosen}{close}"), window, cx);
            if chosen.is_empty() {
                let at = input.cursor() - close.len();
                input.set_selected_range(at..at, cx);
            }
            input.focus(window, cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::word_at;

    #[test]
    fn the_word_at_the_cursor() {
        assert_eq!(word_at("hi @ad", 6), Some((3, '@', "ad".into())));
        assert_eq!(word_at("#gen", 4), Some((0, '#', "gen".into())));
        assert_eq!(word_at("so :ta", 6), Some((3, ':', "ta".into())));
        assert_eq!(word_at("so :t", 5), None);
        assert_eq!(word_at("at 10:30", 8), None);
        assert_eq!(word_at("plain", 5), None);
    }
}
