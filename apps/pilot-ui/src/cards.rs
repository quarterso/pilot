//! The example cards of the start and examples pages. The recent files are the kit's own (`recent_by_day`, `info_card`).
//!
//! An example's words may need more than one row, which the kit's card does not give, so it is put together here from the kit's
//! pieces (`fill_card`, `icon_tile`), at the width of the kit's card so that both grids line up. Nothing here draws a line.

use gpui::{AnyElement, FontWeight, SharedString, Stateful, Div, Window, div, prelude::*, px};
use quarter_kit::pieces::{fill_card, icon_tile};
use quarter_kit::tokens::colour;
use quarter_kit::{c, icon, scale};
use quarter_shell::theme::Theme;

/// How many cards sit side by side on a page, from the width of the window. The rail and the page's own padding are taken off.
pub fn columns(window: &Window) -> usize {
    let room = f32::from(window.viewport_size().width) - 72. - 80.;
    if room >= 880. { 3 } else if room >= 560. { 2 } else { 1 }
}

/// One example card: an icon tile on white, a bold title and a grey line.
pub fn card(t: &Theme, id: impl Into<gpui::ElementId>, title: impl Into<SharedString>, about: impl Into<SharedString>, icon_name: &str) -> Stateful<Div> {
    let title = title.into();
    fill_card(t, id, true)
        .role(gpui::Role::Button)
        .aria_label(title.clone())
        .flex_row()
        .flex_1()
        .min_w_0()
        .items_start()
        .gap(px(scale::S3))
        .p(px(scale::S3))
        .child(icon_tile(t, icon_name).bg(c(colour(t, "pill"))))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(title))
                .child(div().pr(px(6.)).text_size(px(scale::LABEL)).text_color(c(t.ink_2)).child(about.into())),
        )
}

/// Cards in rows of `columns` equal ones. The last row is filled up with empty places, padded as a card is, so its cards are as wide as the rest.
pub fn grid(columns: usize, cards: Vec<Stateful<Div>>) -> Div {
    let mut rows: Vec<AnyElement> = vec![];
    let mut cards = cards.into_iter().map(|x| x.into_any_element()).peekable();
    while cards.peek().is_some() {
        let mut row: Vec<AnyElement> = cards.by_ref().take(columns).collect();
        while row.len() < columns {
            row.push(div().flex_1().min_w_0().p(px(scale::S3)).into_any_element());
        }
        rows.push(div().flex().gap(px(scale::S3)).children(row).into_any_element());
    }
    div().flex().flex_col().gap(px(scale::S3)).children(rows)
}

/// A finding or a check as a calm row: a round tile tinted by how it grades with its icon in it, a bold title, and a grey
/// detail. No card around it.
pub fn finding(t: &Theme, name: &str, ink: &'static str, bg: &'static str, title: impl Into<SharedString>, detail: impl Into<SharedString>) -> Div {
    div().flex().flex_none().items_start().gap(px(scale::S3)).py(px(8.))
        .child(div().flex().flex_none().items_center().justify_center().size(px(36.)).rounded_full().bg(c(bg)).child(icon(name, 18., c(ink))))
        .child(
            div().flex().flex_col().flex_1().min_w_0().gap_0p5()
                .child(div().font_weight(FontWeight::SEMIBOLD).line_height(gpui::relative(1.3)).child(title.into()))
                .child(div().text_size(px(scale::LABEL)).text_color(c(t.ink_2)).line_height(gpui::relative(1.45)).child(detail.into())),
        )
}

/// The numbers of a design as one soft card of equal columns, four across: a name, a big value and a small line under it.
pub fn stat_card(t: &Theme, items: Vec<(&'static str, String, String)>) -> Div {
    if items.is_empty() {
        return div();
    }
    let cols = items.len().clamp(1, 4);
    let mut cells = items.into_iter().map(|(name, value, more)| {
        div().flex().flex_col().flex_1().min_w_0()
            .child(div().text_size(px(scale::NOTE)).text_color(c(t.ink_3)).child(name))
            .child(div().text_size(px(scale::TITLE)).font_weight(FontWeight::SEMIBOLD).child(value))
            .when(!more.is_empty(), |d| d.child(div().text_size(px(scale::NOTE)).text_color(c(t.ink_3)).child(more)))
    }).peekable();
    let mut rows: Vec<Div> = vec![];
    while cells.peek().is_some() {
        let mut row: Vec<Div> = cells.by_ref().take(cols).collect();
        while row.len() < cols {
            row.push(div().flex_1().min_w_0());
        }
        rows.push(div().flex().items_start().gap(px(scale::S5)).children(row));
    }
    div().flex().flex_none().flex_col().gap(px(scale::S3)).m(px(scale::S3)).p(px(scale::S4)).rounded(px(quarter_kit::tokens::tokens().radius_card)).bg(c(colour(t, "fill"))).children(rows)
}
