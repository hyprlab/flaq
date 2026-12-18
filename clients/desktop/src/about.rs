//! App settings > About: the app's name and version, its license and who
//! makes it, its updates (update_ui.rs), and the links to its release
//! notes, its source and its issues, as in every Hyprlab app.

use gpui_kit::prelude::*;
use gpui_kit::{
    Context, Div, FontWeight, InteractiveText, SharedString, StyledText, TextRun, UnderlineStyle, div, font,
};

use crate::app::FlaqApp;
use crate::palette::Palette;
use crate::ui::{ghost, mark};
use crate::updates::{self, VERSION};
use crate::zoom::px;

const LICENSE: (&str, &str) = ("GNU AGPL-3.0", "https://www.gnu.org/licenses/agpl-3.0.html");
const MAKER: (&str, &str) = ("Hyprlab", "https://hyprlab.co");
const SOURCE: &str = "https://github.com/hyprlab/flaq";
const ISSUES: &str = "https://github.com/hyprlab/flaq/issues";

impl FlaqApp {
    pub(crate) fn about_app(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(mark(44.))
            .child(
                div().mt(px(8.)).text_size(px(18.)).font_weight(FontWeight::EXTRA_BOLD).child(tr!("Flaq for desktop")),
            )
            .child(div().text_size(px(13.)).text_color(p.muted).child(tr!("Version {version}", version = VERSION)))
            .child(made_by(p))
            .child(self.about_updates(p, cx))
            .child(links(p))
            .child(self.update_prefs(p, cx))
    }
}

/// The license and who makes it, each name a link.
fn made_by(p: &Palette) -> impl IntoElement {
    let text = tr!("Free software under the {license}. Built by {maker}.", license = LICENSE.0, maker = MAKER.0);
    let face = font("Inter");
    let plain = |len| TextRun {
        len,
        font: face.clone(),
        color: p.muted,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let link = |len| TextRun {
        len,
        font: gpui_kit::Font { weight: FontWeight::SEMIBOLD, ..face.clone() },
        color: p.ink,
        background_color: None,
        underline: Some(UnderlineStyle { thickness: px(1.5), color: Some(p.accent), wavy: false }),
        strikethrough: None,
    };
    let mut found: Vec<(usize, &str, &str)> =
        [LICENSE, MAKER].into_iter().filter_map(|(name, url)| text.find(name).map(|at| (at, name, url))).collect();
    found.sort_by_key(|f| f.0);
    let (mut runs, mut ranges, mut urls, mut at) = (Vec::new(), Vec::new(), Vec::new(), 0);
    for (start, name, url) in found {
        if start > at {
            runs.push(plain(start - at));
        }
        runs.push(link(name.len()));
        ranges.push(start..start + name.len());
        urls.push(url);
        at = start + name.len();
    }
    if at < text.len() {
        runs.push(plain(text.len() - at));
    }
    let styled = StyledText::new(SharedString::from(text)).with_runs(runs);
    div().text_size(px(13.)).child(
        InteractiveText::new("about-made-by", styled)
            .on_click(ranges, move |ix, window, cx| crate::links::open(urls[ix], window, cx)),
    )
}

/// What's new in this version, the source, and where to report an issue.
fn links(p: &Palette) -> Div {
    let link = |id: &'static str, label: String, url: String| {
        ghost(p, id, label).on_click(move |_, window, cx| crate::links::open(&url, window, cx))
    };
    let notes = (!updates::dev())
        .then(|| link("about-notes", tr!("What's new in {version}", version = VERSION), updates::notes(VERSION)));
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .mt(px(8.))
        .children(notes)
        .child(link("about-source", tr!("Source code"), SOURCE.into()))
        .child(link("about-issues", tr!("Report an issue"), ISSUES.into()))
}
