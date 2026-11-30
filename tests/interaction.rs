//! Milestone 7: input through the UI changes the game and the view. No window
//! and no GPU: a `Session` on the real assets, fed what the window would send.

use crate::common;

use common::{click, hover, pixel_of, press, session, session_at, type_char};
use hexlords::state::Hex;
use turbo_ferret::{Point, SpecialKey};

const START: Hex = Hex::new(50, 50);

#[test]
fn the_view_starts_on_the_cursor() {
    let s = session();
    assert_eq!(s.screen.game.map.cursor, START);
    assert_eq!(s.screen.view.center(), START);
    assert_eq!(s.screen.view.zoom_level(), 1);
    assert!(s.screen.game.selected().is_none());
}

#[test]
fn the_hex_under_the_pointer_becomes_the_cursor() {
    let mut s = session();
    for hex in [Hex::new(48, 52), Hex::new(53, 45), Hex::new(50, 50), Hex::new(47, 57)] {
        let p = pixel_of(&s, hex);
        hover(&mut s, p);
        assert_eq!(s.screen.game.map.cursor, hex);
    }
    // The view does not follow the pointer, and hovering selects nothing.
    assert_eq!(s.screen.view.center(), START);
    assert!(s.screen.game.selected().is_none());
    // Outside the map widget the cursor stays.
    hover(&mut s, Point::new(900, 600));
    assert_eq!(s.screen.game.map.cursor, Hex::new(47, 57));
}

#[test]
fn hovering_works_in_framebuffer_pixels() {
    let mut s = session_at(2048, 1536, 192);
    let hex = Hex::new(52, 47);
    let p = pixel_of(&s, hex);
    hover(&mut s, p);
    assert_eq!(s.screen.game.map.cursor, hex);
}

#[test]
fn click_to_select_click_to_move() {
    let mut s = session();
    let &[cav] = s.screen.game.map.units_at(START) else { panic!("the demo unit") };
    let p = pixel_of(&s, START);
    click(&mut s, p);
    assert_eq!(s.screen.game.selected(), Some(cav));
    assert_eq!(s.screen.game.map.cursor, START);
    // The range follows the selected unit.
    assert!(s.screen.game.can_move_to(Hex::new(50, 53)));
    assert!(!s.screen.game.can_move_to(Hex::new(51, 51)));

    let target = Hex::new(50, 53);
    let p = pixel_of(&s, target);
    click(&mut s, p);
    assert_eq!(s.screen.game.map.cursor, target);
    assert_eq!(s.screen.game.map.units_at(target), [cav]);
    assert_eq!(s.screen.game.map.units().get(cav).unwrap().movement, 14);
    // With moves left, it stays selected, its range from where it went
    // (the owner's word, 2026-11-21).
    assert_eq!(s.screen.game.selected(), Some(cav), "still selected");
    assert!(s.screen.game.can_move_to(Hex::new(50, 54)));
}

#[test]
fn clicking_the_selected_unit_again_keeps_it_and_esc_drops_it() {
    let mut s = session();
    let p = pixel_of(&s, START);
    click(&mut s, p);
    assert!(s.screen.game.selected().is_some());
    click(&mut s, p);
    assert!(s.screen.game.selected().is_some(), "a click on a stack is to take it");
    press(&mut s, SpecialKey::Esc);
    assert!(s.screen.game.selected().is_none());
}

#[test]
fn clicking_beyond_reach_sends_them_there_or_says_why_not() {
    let mut s = session();
    let &[cav] = s.screen.game.map.units_at(START) else { panic!() };
    // Zoom out twice: at the start zoom everything in view is within reach.
    type_char(&mut s, '-');
    type_char(&mut s, '-');
    let p = pixel_of(&s, START);
    click(&mut s, p);
    assert_eq!(s.screen.game.selected(), Some(cav));
    // A mountain next door (the C++ teleported there): it says why not, and
    // the rider stays selected, where it was.
    let p = pixel_of(&s, Hex::new(51, 51));
    click(&mut s, p);
    assert_eq!(s.screen.game.map.cursor, Hex::new(51, 51), "the click still moves the cursor");
    assert_eq!(s.screen.game.selected(), Some(cav));
    // A window says the order was refused, and why.
    assert_eq!(
        s.refusal(),
        Some(vec!["They cannot go there.".to_string(), "Test Cav cannot get there.".to_string(), "OK".to_string()])
    );
    assert_eq!(s.screen.game.map.units_at(START), [cav]);
    // Grass too far for a turn: it goes there, over the turns (Go to), as
    // far as it gets this turn; nothing stays selected.
    let p = pixel_of(&s, Hex::new(50, 68));
    click(&mut s, p);
    let unit = s.screen.game.map.units().get(cav).unwrap();
    assert_eq!(unit.goto(), Some(Hex::new(50, 68)));
    assert_ne!(unit.pos(), START);
    assert_eq!(s.screen.game.selected(), None);
    // Undo: back where it was, with its points, and selected.
    s.screen.ui.key(Some('z'), SpecialKey::None, turbo_ferret::Modifiers::CTRL, true);
    s.screen.ui.key(Some('z'), SpecialKey::None, turbo_ferret::Modifiers::CTRL, false);
    s.pump();
    let unit = s.screen.game.map.units().get(cav).unwrap();
    assert_eq!((unit.pos(), unit.movement, unit.goto()), (START, 20, None));
    assert_eq!(s.screen.game.selected(), Some(cav));
    // The edge of the range is still a move: ten grass steps up.
    let p = pixel_of(&s, Hex::new(40, 50));
    click(&mut s, p);
    assert_eq!(s.screen.game.map.units_at(Hex::new(40, 50)), [cav]);
    assert_eq!(s.screen.game.map.units().get(cav).unwrap().movement, 0);
}

/// The plan's flow, by keyboard: select the unit, go three hexes east, move.
#[test]
fn enter_selects_and_moves_at_the_cursor() {
    let mut s = session();
    let &[cav] = s.screen.game.map.units_at(START) else { panic!() };
    assert!(press(&mut s, SpecialKey::Enter));
    assert_eq!(s.screen.game.selected(), Some(cav));
    for _ in 0..3 {
        press(&mut s, SpecialKey::Right);
    }
    assert_eq!(s.screen.game.map.cursor, Hex::new(50, 53));
    assert!(s.screen.game.can_move_to(s.screen.game.map.cursor));
    press(&mut s, SpecialKey::Enter);
    assert_eq!(s.screen.game.map.units_at(Hex::new(50, 53)), [cav]);
    assert_eq!(s.screen.game.map.units().get(cav).unwrap().movement, 14);
    // Still selected, with moves left; Enter on its hex keeps it.
    assert_eq!(s.screen.game.selected(), Some(cav));
    press(&mut s, SpecialKey::Enter);
    assert_eq!(s.screen.game.selected(), Some(cav));
    press(&mut s, SpecialKey::Enter);
    assert_eq!(s.screen.game.selected(), Some(cav));
    press(&mut s, SpecialKey::Esc);
}

#[test]
fn the_arrows_move_the_cursor() {
    let mut s = session();
    press(&mut s, SpecialKey::Left);
    assert_eq!(s.screen.game.map.cursor, Hex::new(50, 49));
    press(&mut s, SpecialKey::Up);
    assert_eq!(s.screen.game.map.cursor, Hex::new(49, 49));
    press(&mut s, SpecialKey::Right);
    press(&mut s, SpecialKey::Right);
    assert_eq!(s.screen.game.map.cursor, Hex::new(49, 51));
    press(&mut s, SpecialKey::Down);
    assert_eq!(s.screen.game.map.cursor, Hex::new(50, 51));
    // Small steps stay in view: the view has not moved.
    assert_eq!(s.screen.view.center(), START);
}

#[test]
fn the_view_follows_the_cursor_when_it_leaves() {
    let mut s = session();
    // 19 columns count as shown: nine steps left stay in view, the tenth leaves.
    for _ in 0..9 {
        press(&mut s, SpecialKey::Left);
    }
    assert_eq!((s.screen.game.map.cursor, s.screen.view.center()), (Hex::new(50, 41), START));
    press(&mut s, SpecialKey::Left);
    assert_eq!((s.screen.game.map.cursor, s.screen.view.center()), (Hex::new(50, 40), Hex::new(50, 40)));
    // 12 rows count as shown (under the menu bar): six steps down stay, the
    // seventh leaves. Only the row of the center changes.
    assert_eq!(s.screen.view.rows_displayed(), 12);
    for _ in 0..6 {
        press(&mut s, SpecialKey::Down);
    }
    assert_eq!(s.screen.view.center(), Hex::new(50, 40));
    press(&mut s, SpecialKey::Down);
    assert_eq!((s.screen.game.map.cursor, s.screen.view.center()), (Hex::new(57, 40), Hex::new(57, 40)));
}

#[test]
fn the_cursor_stops_at_the_map_edge_and_the_view_does_not_jump() {
    let mut s = session();
    for _ in 0..120 {
        press(&mut s, SpecialKey::Left);
        press(&mut s, SpecialKey::Up);
    }
    assert_eq!(s.screen.game.map.cursor, Hex::new(0, 0));
    // The view came along in steps and now rests in the corner, its edges on
    // the map's. More presses against the edge change nothing (the C++
    // recentered on every one).
    let edges = |s: &hexlords::session::Session| {
        let ([x, y], (hw, hh)) = (s.screen.view.middle(), s.screen.view.half_extent());
        [x - hw, x + hw, y + hh, y - hh]
    };
    let [left, _, top, _] = edges(&s);
    assert!((left + 0.5).abs() < 1e-3 && (top - 1.0).abs() < 1e-3, "{:?}", edges(&s));
    let center = s.screen.view.center();
    for _ in 0..5 {
        press(&mut s, SpecialKey::Left);
        press(&mut s, SpecialKey::Up);
    }
    assert_eq!((s.screen.game.map.cursor, s.screen.view.center()), (Hex::new(0, 0), center));
    for _ in 0..250 {
        press(&mut s, SpecialKey::Right);
        press(&mut s, SpecialKey::Down);
    }
    assert_eq!(s.screen.game.map.cursor, Hex::new(99, 99));
    let [_, right, _, bottom] = edges(&s);
    assert!((right - 149.0).abs() < 1e-3 && (bottom + 198.0).abs() < 1e-3, "{:?}", edges(&s));
}

#[test]
fn minus_and_equals_zoom_and_center_on_the_cursor() {
    let mut s = session();
    let hex = Hex::new(47, 55);
    let p = pixel_of(&s, hex);
    hover(&mut s, p);
    assert_eq!(s.screen.view.center(), START);

    assert!(type_char(&mut s, '-'));
    assert_eq!((s.screen.view.zoom_level(), s.screen.view.center()), (2, hex));
    for _ in 0..5 {
        type_char(&mut s, '-');
    }
    assert_eq!(s.screen.view.zoom_level(), 4, "the widest level");
    // At the last level the key does nothing at all: with the cursor somewhere
    // else, the view does not jump to it.
    let other = Hex::new(40, 62);
    let p = pixel_of(&s, other);
    hover(&mut s, p);
    assert!(type_char(&mut s, '-'));
    assert_eq!((s.screen.view.zoom_level(), s.screen.view.center()), (4, hex));
    let p = pixel_of(&s, hex);
    hover(&mut s, p);
    for _ in 0..10 {
        type_char(&mut s, '=');
    }
    assert_eq!((s.screen.view.zoom_level(), s.screen.view.center()), (0, hex), "the closest level");
    // Zooming changes neither the cursor nor the selection.
    assert_eq!(s.screen.game.map.cursor, hex);
    assert!(s.screen.game.selected().is_none());
}

#[test]
fn picking_follows_the_zoom_and_the_center() {
    let mut s = session();
    type_char(&mut s, '=');
    press(&mut s, SpecialKey::Left);
    type_char(&mut s, '-');
    type_char(&mut s, '-');
    assert_eq!((s.screen.view.zoom_level(), s.screen.view.center()), (2, Hex::new(50, 49)));
    for hex in [Hex::new(44, 40), Hex::new(57, 58), Hex::new(50, 49)] {
        let p = pixel_of(&s, hex);
        hover(&mut s, p);
        assert_eq!(s.screen.game.map.cursor, hex);
    }
}

/// The button pressed on the map, the pointer moved through `path`, and the
/// button let go at its end; the session hears of each step.
fn drag_through(s: &mut hexlords::session::Session, from: Point, path: &[Point]) {
    use turbo_ferret::Modifiers;
    s.screen.ui.pointer_move(from, Modifiers::NONE);
    s.screen.ui.pointer_down(from, 1, Modifiers::NONE);
    s.pump();
    for p in path {
        s.screen.ui.pointer_move(*p, Modifiers::NONE);
        s.pump();
    }
    s.screen.ui.pointer_up(*path.last().unwrap_or(&from), Modifiers::NONE);
    s.pump();
}

#[test]
fn a_drag_on_the_map_moves_it_and_is_no_click() {
    let mut s = session();
    let &[cav] = s.screen.game.map.units_at(START) else { panic!() };
    let held = Hex::new(48, 52);
    let at = pixel_of(&s, held);
    // Left and up, in steps: the map goes with the pointer, the hex that was
    // pressed stays under it, and the cursor stays on it.
    let path: Vec<Point> = (1..=8).map(|i| Point::new(at.x - 20 * i, at.y - 10 * i)).collect();
    drag_through(&mut s, at, &path);
    assert_ne!(s.screen.view.center(), START);
    let now = pixel_of(&s, held);
    let end = path[path.len() - 1];
    assert!((now.x - end.x).abs() <= 2 && (now.y - end.y).abs() <= 2, "{now:?} {end:?}");
    assert_eq!(s.screen.game.map.cursor, held);
    // Its release was no click: nothing was chosen.
    assert!(s.screen.game.selected().is_none());
    assert_eq!(s.shown(), START);

    // With the unit selected, a drag does not send it anywhere.
    let p = pixel_of(&s, START);
    click(&mut s, p);
    assert_eq!(s.screen.game.selected(), Some(cav));
    let from = pixel_of(&s, Hex::new(50, 53));
    drag_through(&mut s, from, &[Point::new(from.x + 60, from.y)]);
    assert_eq!(s.screen.game.selected(), Some(cav));
    assert_eq!(s.screen.game.map.units_at(START), [cav]);
    // A hand that shakes a little still clicks: the unit goes.
    let to = pixel_of(&s, Hex::new(50, 53));
    drag_through(&mut s, to, &[Point::new(to.x + 2, to.y + 1)]);
    assert_eq!(s.screen.game.map.units_at(Hex::new(50, 53)), [cav]);
}

#[test]
fn a_drag_off_the_map_takes_the_map_along_and_clicks_nothing() {
    let mut s = session();
    let on_map = pixel_of(&s, Hex::new(48, 52));
    // The map widget holds the pointer while the button is down, wherever it
    // goes: below the map, and off to the right over the minimap.
    drag_through(&mut s, on_map, &[Point::new(400, 700), Point::new(950, 100), Point::new(-20, 300)]);
    assert!(s.screen.game.selected().is_none());
    assert_eq!(s.shown(), START);
    assert_ne!(s.screen.view.center(), START, "the map went with it");
}

#[test]
fn the_overlay_and_the_minimap_follow_changes_to_the_map() {
    use hexlords::state::TileType;
    let mut s = session();
    assert!(s.screen.take_minimap_dirty());
    press(&mut s, SpecialKey::Enter);
    let next_door = Hex::new(50, 51);
    assert!(s.screen.game.can_move_to(next_door));
    s.frame(16);
    assert!(!s.screen.take_minimap_dirty(), "selecting and moving units is not a terrain change");

    // Something changes the terrain (an editor, say): by the next frame the
    // range is right and the minimap is asked to redraw, with nobody told.
    s.screen.game.map.tile_mut(next_door).unwrap().kind = TileType::Water;
    s.frame(32);
    assert!(!s.screen.game.can_move_to(next_door));
    assert!(s.screen.take_minimap_dirty());
    s.frame(48);
    assert!(!s.screen.take_minimap_dirty());

    // The selected unit dies: it is no longer selected.
    let cav = s.screen.game.selected().unwrap();
    s.screen.game.map.kill_unit(cav);
    s.frame(64);
    assert!(s.screen.game.selected().is_none() && s.screen.game.range().is_none());
    assert!(!s.screen.take_minimap_dirty());
}

/// The owner's word, 2026-11-24: "letting 0-9 on the main map jump to
/// them [the rally points] is a great idea ... useful to manage games on
/// huge maps even if not rallying there". A digit takes the view and the
/// cursor to that point; one not set says so under the stack.
#[test]
fn a_digit_goes_to_that_rally_point() {
    use hexlords::orders::{Order, RallyPoint};
    let mut s = session();
    let far = Hex::new(20, 80);
    let point = RallyPoint { at: far, defend: false };
    s.screen.game.apply(Order::RallyPoint { n: 3, point: Some(point) }).unwrap();
    assert!(!s.screen.view.shows(far));
    assert!(!type_char(&mut s, '3'), "the map does not take a digit: the game does");
    assert_eq!(s.screen.game.map.cursor, far);
    assert!(s.screen.view.shows(far) && s.shown() == far);
    // The zoom is as it was: the digits zoom no more.
    let zoom = s.screen.view.zoom_level();
    type_char(&mut s, '1');
    assert_eq!((s.screen.view.zoom_level(), s.screen.game.map.cursor), (zoom, far));
    let line = |s: &hexlords::session::Session| s.screen.ui.text(common::widget(s, "unit_line")).map(str::to_string);
    assert_eq!(line(&s).as_deref(), Some("Rally point 1 is not set: R to place it."));
    // Its flag is the minimap's too (the scene's flags, drawn on both).
    use hexlords::screen::Scene;
    assert_eq!(s.flags(), [(far, 3)]);
}
