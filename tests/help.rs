//! The help window: F1 or `?` opens it and closes it again, and so do Esc,
//! its button and its title bar's close button. It says every key, the ones
//! all windows share and the scene's own. No window and no GPU: a `Session`
//! on the real assets.

use crate::common;

use common::{click, hover, pixel_of, press, session, session_at, type_char, widget};
use hexlords::gui::RootCommand;
use hexlords::help::{command_key, fullscreen_keys};
use hexlords::screen::{HELP_CLOSE_ID, HELP_ID};
use hexlords::session::Session;
use hexlords::state::Hex;
use turbo_ferret::widgets::Window;
use turbo_ferret::{Modifiers, Point, Rect, SpecialKey, TbId};

fn help_window(s: &Session) -> Option<Rect> {
    let id = s.screen.ui.find(s.screen.ui.root(), TbId::new(HELP_ID))?;
    Some(Rect::from_origin_size(s.screen.ui.to_root(id, Point::ZERO), s.screen.ui.rect(id).size()))
}

fn f1(s: &mut Session) -> bool {
    press(s, SpecialKey::F1)
}

#[test]
fn f1_opens_the_help_and_closes_it_again() {
    let mut s = session();
    assert!(!s.screen.help_open() && help_window(&s).is_none());
    assert!(f1(&mut s), "F1 is the window's key");
    assert!(s.screen.help_open());
    // In the middle of the window under the menu bar (the Help menu stays
    // at hand), inside it.
    let r = help_window(&s).expect("the help window");
    let bar = s.screen.area(widget(&s, "menu_bar")).bottom();
    assert!(r.x > 0 && r.y >= bar && r.right() < 1024 && r.bottom() < 768, "{r:?} under {bar}");
    assert!((r.x + r.w / 2 - 512).abs() <= 1, "{r:?}");
    assert!(((r.y - bar) - (768 - r.bottom())).abs() <= 2, "{r:?} under {bar}");
    // The keyboard stays with the map: the arrows still move the cursor.
    assert_eq!(s.screen.ui.focused(), Some(s.screen.map_widget()));
    let cursor = s.screen.game.map.cursor;
    press(&mut s, SpecialKey::Left);
    assert_ne!(s.screen.game.map.cursor, cursor);
    f1(&mut s);
    assert!(!s.screen.help_open() && help_window(&s).is_none());
    // `?` does the same, for keyboards whose F1 is the system's.
    assert!(type_char(&mut s, '?'));
    assert!(s.screen.help_open());
    type_char(&mut s, '?');
    assert!(!s.screen.help_open());
}

#[test]
fn esc_and_the_buttons_close_it() {
    let mut s = session();
    f1(&mut s);
    press(&mut s, SpecialKey::Esc);
    assert!(!s.screen.help_open(), "Esc");
    // Esc with the help closed is the scene's, as before.
    press(&mut s, SpecialKey::Esc);
    assert!(!s.screen.help_open());

    f1(&mut s);
    let close = s.screen.area(widget(&s, HELP_CLOSE_ID));
    click(&mut s, Point::new(close.x + close.w / 2, close.y + close.h / 2));
    assert!(!s.screen.help_open(), "its Close button");
    assert_eq!(s.screen.ui.focused(), Some(s.screen.map_widget()));

    f1(&mut s);
    let win = widget(&s, HELP_ID);
    let x = s.screen.ui.get::<Window>(win).and_then(|w| w.close_button()).expect("a close button");
    let x = s.screen.area(x);
    click(&mut s, Point::new(x.x + x.w / 2, x.y + x.h / 2));
    s.frame(16);
    assert!(!s.screen.help_open(), "the title bar's close button");
    // And F1 opens it again after that.
    f1(&mut s);
    assert!(s.screen.help_open());
}

#[test]
fn a_click_beside_it_goes_to_the_map() {
    let mut s = session();
    f1(&mut s);
    // A hex in view beside the window (however big the help has grown).
    let window = help_window(&s).unwrap();
    let beside = |hex: &Hex| {
        let p = pixel_of(&s, *hex);
        s.screen.map_rect().contains(p) && !window.contains(p)
    };
    let hex = (30..50).rev().map(|col| Hex::new(48, col)).find(beside).expect("a hex beside the window");
    let p = pixel_of(&s, hex);
    hover(&mut s, p);
    assert_eq!(s.screen.game.map.cursor, hex);
    // Its buttons are no one else's: the scene hears nothing of them.
    let close = s.screen.area(widget(&s, HELP_CLOSE_ID));
    let c = Point::new(close.x + close.w / 2, close.y + close.h / 2);
    s.screen.ui.pointer_move(c, Modifiers::NONE);
    s.screen.ui.pointer_down(c, 1, Modifiers::NONE);
    s.screen.ui.pointer_up(c, Modifiers::NONE);
    assert_eq!(s.screen.pump_shared(), Vec::<RootCommand>::new());
}

#[test]
fn it_says_every_key_of_the_game() {
    let s = session();
    let help = s.screen.help();
    let titles: Vec<&str> = help.iter().map(|section| section.title.as_str()).collect();
    assert_eq!(titles, ["The map", "The game", "Units", "Cities", "View", "The window"]);
    let keys: Vec<&str> = help.iter().flat_map(|section| section.rows.iter().map(|(keys, _)| keys.as_str())).collect();
    for expected in ["Arrow keys", "-  /  =", "0 to 9", "F1  or  ?", fullscreen_keys(), &format!("{}+Q", command_key())]
    {
        assert!(keys.contains(&expected), "{expected} is not in {keys:?}");
    }
    assert!(keys.iter().any(|k| k.contains(&format!("{}+T", command_key()))), "{keys:?}");
    assert!(keys.contains(&"E"), "the production window: {keys:?}");
}

#[test]
fn the_window_shows_every_line_and_fits_a_small_screen() {
    let mut s = session();
    f1(&mut s);
    let texts: Vec<String> = {
        let root = widget(&s, HELP_ID);
        let mut out = Vec::new();
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            if let Some(text) = s.screen.ui.text(id) {
                out.push(text.to_string());
            }
            stack.extend(s.screen.ui.children(id).iter().copied());
        }
        out
    };
    for section in s.screen.help() {
        assert!(texts.contains(&section.title), "{}", section.title);
        for (keys, what) in &section.rows {
            assert!(texts.contains(keys) && texts.contains(what), "{keys}: {what}");
        }
    }
    // The rows are inside the window, under its title.
    let win = help_window(&s).unwrap();
    let close = s.screen.area(widget(&s, HELP_CLOSE_ID));
    assert!(win.contains(Point::new(close.x, close.y)) && close.bottom() <= win.bottom(), "{close:?} {win:?}");
    // A window too small for it: the help stays inside it.
    let mut small = session_at(500, 300, 96);
    f1(&mut small);
    let r = help_window(&small).unwrap();
    assert!(r.x >= 0 && r.y >= 0 && r.right() <= 500 && r.bottom() <= 300, "{r:?}");
}

/// On a HiDPI screen (twice the pixels) the help stays under the menu bar
/// too: its sections scroll when they do not fit (they once covered the
/// menus there).
#[test]
fn the_help_fits_under_the_menu_bar_on_a_hidpi_screen() {
    let mut s = common::session_at(2048, 1536, 192);
    assert!(f1(&mut s));
    let r = help_window(&s).expect("the help window");
    let bar = s.screen.area(widget(&s, "menu_bar")).bottom();
    assert!(r.y >= bar && r.bottom() <= 1536, "{r:?} under {bar}");
}

/// In a browser Ctrl+T and Ctrl+N are the browser's, and nothing is kept:
/// the game's help and the watched game's do not send the player to them
/// (the review, 2026-11-29); elsewhere they say the keys.
#[test]
fn in_a_browser_the_help_leaves_out_the_browsers_keys() {
    let text = |sections: Vec<hexlords::help::HelpSection>| -> String {
        sections.iter().flat_map(|s| s.rows.iter().map(|(k, w)| format!("{k} {w}\n"))).collect()
    };
    for sections in [hexlords::session::help_section_for(true), hexlords::simulation::help_section_for(true)] {
        let text = text(sections);
        for key in ['T', 'N', 'S'] {
            assert!(!text.contains(&format!("{}+{key}", command_key())), "{key}: {text}");
        }
    }
    let desktop = text(hexlords::session::help_section_for(false));
    assert!(desktop.contains(&format!("{}+T", command_key())) && desktop.contains(&format!("{}+N", command_key())));
    let watched = text(hexlords::simulation::help_section_for(false));
    assert!(watched.contains(&format!("{}+S", command_key())));
}
