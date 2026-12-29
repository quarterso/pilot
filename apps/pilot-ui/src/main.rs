//! Pilot by Quarter: the window. Open a flight log and see what happened.
//!
//! `pilot-app [FILE]` opens a log, a rocket (.ork), an aircraft (.plane) or a folder of flights. The engine lives in
//! `apps/pilot`.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod book;
mod cards;
mod check;
mod checks;
mod day;
mod earlier;
#[cfg(test)]
mod first_run;
mod flights;
mod fresh;
mod gps;
mod kept;
mod plane;
mod rocket;
mod sensors;
mod since;
mod state;
mod steps;
mod track;
mod vibes;
mod view;

use std::path::PathBuf;

use gpui::{App, WindowOptions, prelude::*, px, size};
use quarter_settings::{Control, Item, Page, Scope, Section};
use state::Pilot;

/// The soft grey fill of cards, tiles and quiet controls: what separates things, in place of a line.
pub fn fill(t: &quarter_shell::theme::Theme) -> gpui::Hsla {
    quarter_kit::c(quarter_kit::tokens::colour(t, "fill"))
}

const fn item(key: &'static str, title: &'static str, about: &'static str, control: Control) -> Item {
    Item { key, title, about, scope: Scope::App, control }
}

pub const PAGES: &[Page] = &[
    Page {
        id: "flights",
        title: "Flights",
        icon: "plane",
        sections: &[Section { title: "Comparison", items: &[item("compare.before", "Suggest the previous log", "The log before this one in the same folder, by file name.", Control::Switch { on: true })] }],
    },
    Page { id: "about", title: "About", icon: "info", sections: &[] },
];

fn main() {
    quarter_kit::timing::start();
    // Kernel and Hub ask what changed in a file of ours as `pilot-app --explain NAME BEFORE AFTER`: answered, no window.
    let asked: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if let Some(code) = quarter_explain::serve(&asked, pilot::explain::parts, Some(pilot::explain::params)) {
        std::process::exit(code);
    }
    env_logger::init();
    if let Some(d) = quarter_kit::settings::quarter_dir() {
        quarter_kit::crash::watch(d.join("Pilot"), "Pilot", env!("CARGO_PKG_VERSION"));
    }
    let file = std::env::args_os().nth(1).map(PathBuf::from).and_then(|f| std::path::absolute(f).ok());
    gpui_platform::application().with_assets(quarter_kit::Assets(&[])).run(move |cx: &mut App| {
        if let Err(e) = quarter_kit::load_fonts(cx) {
            eprintln!("pilot: could not load the fonts: {e}");
        }
        quarter_kit::settings::init("Pilot", PAGES, cx);
        quarter_kit::status::set_app_version(env!("CARGO_PKG_VERSION"));
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let bounds = quarter_kit::place::window_bounds("Pilot", size(px(1360.), px(860.)), cx);
        cx.open_window(
            WindowOptions { window_bounds: Some(bounds), window_min_size: Some(size(px(960.), px(600.))), ..quarter_kit::window_options("Pilot", "quarter.pilot") },
            move |window, cx| {
                cx.new(|cx| {
                    quarter_kit::place::remember("Pilot", window, cx);
                    Pilot::new(file, window, cx)
                })
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

#[cfg(test)]
mod save_tests {
    /// Every save dialog of this app starts where the kit says (next to the open file, then where the last file was used) and
    /// what it writes goes through the kit for its ending: one helper for all apps, in crates/kit/src/save.rs.
    #[test]
    fn every_save_dialog_starts_where_the_kit_says_and_adds_its_ending() {
        for (name, src) in [("plane.rs", include_str!("plane.rs")), ("rocket.rs", include_str!("rocket.rs")), ("book.rs", include_str!("book.rs")), ("check.rs", include_str!("check.rs"))] {
            let src = src.split("#[cfg(test)]").next().unwrap();
            assert_eq!(src.matches("prompt_for_new_path(").count(), src.matches("quarter_kit::save::dir(").count(), "{name}: a dialog starts somewhere else");
            assert!(src.contains("quarter_kit::save::with_extension(") || src.contains("quarter_kit::save::with_one_of(") || src.contains("with_type(") || src.contains("with_end("), "{name}: no ending is added");
        }
    }
}
