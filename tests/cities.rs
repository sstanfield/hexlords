//! The windows about cities: the list of every city and of the player's, with
//! a minimap that shows where the chosen one is; a city in full, where its
//! holder sets what it builds; and the turns that build it. No window and no
//! GPU: a `Session` on the real assets, fed what the window would send.

use crate::common;

use common::{assets, choose, click, descendants, pixel_of, press, type_char, widget};
use hexlords::city_windows::CityList;
use hexlords::city_windows::{
    BUILD_NOTHING_ID, CITY_WINDOW_ID, LIST_CLOSE_ID, LIST_DETAILS_ID, LIST_GOTO_ID, LIST_WINDOW_ID, build_id, row_id,
};
use hexlords::game::{Game, Sight};
use hexlords::session::{ALL_CITIES_ID, CITY_DETAILS_ID, MENU_CITIES_ID, MY_CITIES_ID, Session};
use hexlords::setup::Setup;
use hexlords::state::scenario::{self, Scenario};
use hexlords::state::{Hex, Side};
use turbo_ferret::widgets::{ImageWidget, Window};
use turbo_ferret::{Point, Rect, Size, SpecialKey, TbId, Visibility};

const WRENFOLD: Hex = Hex::new(10, 8);
const LOW_TARN: Hex = Hex::new(10, 16);
const HIGHCLIFF: Hex = Hex::new(3, 3);

/// Wrenfold, green's, with three units (the game starts there, so the player
/// is green); Low Tarn, nobody's; Highcliff, blue's.
fn session_at(w: i32, h: i32, dpi: i32) -> Session {
    let mut rows = vec!["g".repeat(20); 20];
    rows[3] = "gggcgggggggggggggggg".to_string();
    rows[10] = "ggggggggcGGWGgggcggg".to_string();
    let terrain = format!("20\n20\n{}\n", rows.join("\n"));
    let units = "unit riders\nname Riders\nimage units/lightcavalry.png\nstrength 4\nmoves 10\nprice 9\n\
                 enter grass 2, city 1, road 1, bridge 1\n\
                 unit militia\nname Militia\nimage units/militia.png\nstrength 2\nmoves 8\nenter grass 2, city 1, road 1\n";
    let cities = "city 10 8\nname Wrenfold\nside green\nwalls 1\nproduce riders 2\nproduce militia 1\n\
                  garrison militia 2\ngarrison riders\n\
                  city 10 16\nname Low Tarn\n\
                  city 3 3\nname Highcliff\nside blue\nproduce militia 1\n";
    let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
    let game = Game::from_scenario(Scenario { map, assets: None, warnings });
    common::with_game(&assets(), Size::new(w, h), dpi, game).unwrap()
}

fn session() -> Session {
    session_at(1024, 768, 96)
}

/// The same game, with a person playing `side` and the computer passing the
/// others' turns.
fn session_as(side: Side) -> Session {
    let s = session();
    let game = std::mem::replace(&mut { s }.screen.game, common::grassland());
    let setup = Setup::solo(&game.map, Some(side), "passive");
    let mut s = common::with_game(&assets(), Size::new(1024, 768), 96, game.with_setup(setup)).unwrap();
    // The computer's turns before the person's (the frames would play them,
    // the log open), and the person's started.
    s.wait_for_turn();
    s.start_turn();
    s
}

/// The whole widget in window pixels.
fn frame(s: &Session, name: &str) -> Rect {
    let id = widget(s, name);
    Rect::from_origin_size(s.screen.ui.to_root(id, Point::ZERO), s.screen.ui.rect(id).size())
}

fn exists(s: &Session, name: &str) -> bool {
    s.screen.ui.find(s.screen.ui.root(), TbId::new(name)).is_some()
}

fn push(s: &mut Session, name: &str) {
    let r = s.screen.area(widget(s, name));
    click(s, Point::new(r.x + r.w / 2, r.y + r.h / 2));
}

fn pressed(s: &Session, name: &str) -> bool {
    s.screen.ui.value(widget(s, name)).as_int() == 1
}

fn disabled(s: &Session, name: &str) -> bool {
    s.screen.ui.node(widget(s, name)).is_some_and(|n| n.is_disabled())
}

fn city_id(s: &Session, hex: Hex) -> hexlords::state::CityId {
    s.screen.game.map.city_at(hex).unwrap().id
}

#[test]
fn all_cities_lists_every_city_and_rings_the_chosen_one() {
    let mut s = session();
    assert_eq!(s.screen.game.player(), Side::Green);
    assert!(!exists(&s, LIST_WINDOW_ID));
    choose(&mut s, MENU_CITIES_ID, ALL_CITIES_ID);
    let list = s.city_list().expect("the list is open");
    assert!(!list.own());
    assert_eq!(list.rows(), ["Wrenfold (green)", "Low Tarn (nobody's)", "Highcliff (blue)"]);
    // The selected hex's city is the chosen one; its row is marked.
    assert_eq!(list.chosen(), Some(city_id(&s, WRENFOLD)));
    assert!(pressed(&s, &row_id(0)) && !pressed(&s, &row_id(1)));
    // Another row: another city.
    push(&mut s, &row_id(2));
    assert_eq!(s.city_list().unwrap().chosen(), Some(city_id(&s, HIGHCLIFF)));
    assert!(pressed(&s, &row_id(2)) && !pressed(&s, &row_id(0)));
    // The minimap beside the list has a picture its own size.
    let images: Vec<_> = descendants(&s, LIST_WINDOW_ID)
        .into_iter()
        .filter_map(|id| s.screen.ui.get::<ImageWidget>(id).map(|w| (id, w.image().size())))
        .collect();
    assert_eq!(images.len(), 1);
    let (id, size) = images[0];
    assert_eq!(size, s.screen.ui.rect(id).size());
    assert!(size.w > 100 && size.h > 80, "{size:?}");
    // The button again closes it.
    choose(&mut s, MENU_CITIES_ID, ALL_CITIES_ID);
    assert!(s.city_list().is_none() && !exists(&s, LIST_WINDOW_ID));
}

/// The review, 2026-11-28: the list of the player's cities stays open while
/// the others play, and a city lost meanwhile went on saying what its new
/// holder builds there.
#[test]
fn my_cities_does_not_say_what_a_lost_city_builds_for_its_new_holder() {
    let mut s = session();
    choose(&mut s, MENU_CITIES_ID, MY_CITIES_ID);
    assert_eq!(s.city_list().unwrap().rows(), ["Wrenfold: building nothing"]);
    let wrenfold = city_id(&s, WRENFOLD);
    s.screen.game.map.city_mut(wrenfold).unwrap().side = Side::Blue;
    assert!(s.screen.game.map.set_production(wrenfold, Some(0)));
    s.pump();
    let rows = s.city_list().unwrap().rows();
    assert_eq!(rows, ["Wrenfold (blue)"], "as the list of all cities has it");
}

#[test]
fn my_cities_lists_the_players_with_what_they_build() {
    let mut s = session();
    choose(&mut s, MENU_CITIES_ID, MY_CITIES_ID);
    let list = s.city_list().unwrap();
    assert!(list.own());
    assert_eq!(list.rows(), ["Wrenfold: building nothing"]);
    let title = s.screen.ui.text(widget(&s, LIST_WINDOW_ID)).unwrap().to_string();
    assert_eq!(title, "Green's cities");
    // From one list to the other.
    choose(&mut s, MENU_CITIES_ID, ALL_CITIES_ID);
    assert_eq!(s.city_list().unwrap().rows().len(), 3);
    // A side with no city has a word for it.
    choose(&mut s, MENU_CITIES_ID, ALL_CITIES_ID);
    let root = s.screen.root_window();
    let area = s.screen.map_rect();
    let list = CityList::open(
        &mut s.screen.ui,
        root,
        &s.screen.game.map,
        true,
        Side::Purple,
        (area, (0.0, 0.0)),
        &Sight::all(),
    );
    assert!(list.rows().is_empty());
    let says: Vec<String> =
        descendants(&s, LIST_WINDOW_ID).into_iter().filter_map(|id| s.screen.ui.text(id).map(str::to_string)).collect();
    assert!(says.iter().any(|t| t == "You hold no city."), "{says:?}");
}

#[test]
fn details_open_ones_own_city_in_production_and_go_to_shows_it_on_the_map() {
    let mut s = session();
    choose(&mut s, MENU_CITIES_ID, ALL_CITIES_ID);
    // Low Tarn, nobody's: Details opens nothing (the sidebar says what is
    // seen of it).
    push(&mut s, &row_id(1));
    push(&mut s, LIST_DETAILS_ID);
    assert!(s.city_window().is_none() && s.production().is_none());
    // Wrenfold, the player's: in the production panel, chosen there.
    let own = s.city_list().unwrap().cities().iter().position(|c| *c == city_id(&s, WRENFOLD)).unwrap();
    push(&mut s, &row_id(own));
    push(&mut s, LIST_DETAILS_ID);
    let window = s.city_window().expect("Wrenfold in production");
    assert_eq!((window.city(), window.embedded()), (city_id(&s, WRENFOLD), true));
    assert_eq!(s.production().and_then(|p| p.chosen_city()), Some(city_id(&s, WRENFOLD)));
    assert!(s.city_list().is_none(), "the panel's own list stands for it");
    // Go to: the cursor and the view go there, and the panels are about it.
    type_char(&mut s, 'e');
    choose(&mut s, MENU_CITIES_ID, ALL_CITIES_ID);
    push(&mut s, &row_id(1));
    push(&mut s, LIST_GOTO_ID);
    assert_eq!(s.screen.game.map.cursor, LOW_TARN);
    assert!(s.screen.view.shows(LOW_TARN));
    assert_eq!(s.shown(), LOW_TARN);
    assert_eq!(s.city()[0], "Low Tarn");
    // Without a chosen city the buttons do nothing.
    choose(&mut s, MENU_CITIES_ID, MY_CITIES_ID);
    choose(&mut s, MENU_CITIES_ID, MY_CITIES_ID);
    assert!(s.city_list().is_none());
}

#[test]
fn the_player_sets_what_a_city_builds_and_the_turns_build_it() {
    let mut s = session();
    push(&mut s, CITY_DETAILS_ID);
    assert_eq!(s.city_window().unwrap().city(), city_id(&s, WRENFOLD));
    let says = |s: &Session| -> Vec<String> {
        descendants(s, CITY_WINDOW_ID).into_iter().filter_map(|id| s.screen.ui.text(id).map(str::to_string)).collect()
    };
    let lines = says(&s);
    for line in ["Held by green, walls 1, at row 10, column 8", "Garrison: 2 Militia, 1 Riders", "Building nothing"] {
        assert!(lines.iter().any(|t| t == line), "{line} is not in {lines:?}");
    }
    assert!(pressed(&s, BUILD_NOTHING_ID) && !disabled(&s, &build_id(0)));
    // Riders, two turns.
    push(&mut s, &build_id(0));
    assert!(pressed(&s, &build_id(0)) && !pressed(&s, BUILD_NOTHING_ID));
    assert_eq!(s.screen.game.map.city_at(WRENFOLD).unwrap().building, Some(0));
    // A round: the turn ends, the others play theirs, the next starts (at
    // the capital, Wrenfold, on the map: its window again).
    assert!(s.next_turn());
    assert!(s.city_window().is_none());
    push(&mut s, CITY_DETAILS_ID);
    assert_eq!(s.city_window().unwrap().city(), city_id(&s, WRENFOLD));
    // (A queue of one, repeating: the line says which item.)
    assert!(says(&s).iter().any(|t| t.starts_with("Building Riders, 1 of 2 turns done")), "{:?}", says(&s));
    assert!(s.next_turn());
    push(&mut s, CITY_DETAILS_ID);
    assert_eq!(s.screen.game.map.units_at(WRENFOLD).len(), 4, "the rider is done");
    assert!(says(&s).iter().any(|t| t == "Garrison: 2 Militia, 2 Riders"), "{:?}", says(&s));
    // The panels under the map show it too: a fourth slot.
    assert_eq!(s.stack().len(), 4);
    // Nothing: the work stops.
    push(&mut s, BUILD_NOTHING_ID);
    assert_eq!(s.screen.game.map.city_at(WRENFOLD).unwrap().building, None);
}

#[test]
fn only_the_holder_sets_what_a_city_builds() {
    let mut s = session();
    choose(&mut s, MENU_CITIES_ID, ALL_CITIES_ID);
    push(&mut s, &row_id(2));
    push(&mut s, LIST_DETAILS_ID);
    // Another side's city: no city in full; what shows of it from outside
    // is the sidebar's.
    assert!(s.city_window().is_none(), "blue's Highcliff");
    push(&mut s, LIST_GOTO_ID);
    assert_eq!(s.city()[..2], ["Highcliff", "Held by blue"]);
    // When a person plays blue, on blue's turn, they can.
    let mut s = session_as(Side::Blue);
    assert_eq!(s.screen.game.player(), Side::Blue, "green, the computer, has passed");
    choose(&mut s, MENU_CITIES_ID, ALL_CITIES_ID);
    push(&mut s, &row_id(2));
    push(&mut s, LIST_DETAILS_ID);
    assert_eq!(s.city_window().map(|w| w.city()), Some(city_id(&s, HIGHCLIFF)));
    assert!(!disabled(&s, &build_id(0)));
    push(&mut s, &build_id(0));
    assert_eq!(s.screen.game.map.city_at(HIGHCLIFF).unwrap().building, Some(0));
}

#[test]
fn esc_and_the_close_buttons_shut_the_windows_one_at_a_time() {
    let mut s = session();
    push(&mut s, CITY_DETAILS_ID);
    choose(&mut s, MENU_CITIES_ID, ALL_CITIES_ID);
    assert!(s.production().is_some() && s.city_list().is_some());
    // Esc: the list, on top, then production (and the city in it).
    press(&mut s, SpecialKey::Esc);
    assert!(s.city_list().is_none() && s.production().is_some());
    press(&mut s, SpecialKey::Esc);
    assert!(s.production().is_none() && s.city_window().is_none());
    // The help, if it is open, goes first.
    choose(&mut s, MENU_CITIES_ID, ALL_CITIES_ID);
    press(&mut s, SpecialKey::F1);
    press(&mut s, SpecialKey::Esc);
    assert!(!s.screen.help_open() && s.city_list().is_some());
    // The close buttons, and the list's title bar's.
    push(&mut s, LIST_CLOSE_ID);
    assert!(s.city_list().is_none());
    push(&mut s, CITY_DETAILS_ID);
    push(&mut s, hexlords::production_window::PRODUCTION_CLOSE_ID);
    assert!(s.production().is_none() && s.city_window().is_none() && !exists(&s, CITY_WINDOW_ID));
    choose(&mut s, MENU_CITIES_ID, ALL_CITIES_ID);
    let x = s.screen.ui.get::<Window>(widget(&s, LIST_WINDOW_ID)).and_then(|w| w.close_button()).unwrap();
    let r = s.screen.area(x);
    click(&mut s, Point::new(r.x + r.w / 2, r.y + r.h / 2));
    s.frame(16);
    assert!(s.city_list().is_none());
}

#[test]
fn the_sidebar_has_the_city_briefly_and_ones_own_has_its_production_a_button_away() {
    let mut s = session();
    let visible = |s: &Session| s.screen.ui.node(widget(s, CITY_DETAILS_ID)).map(|n| n.visibility());
    // Wrenfold, the player's: its lines (the owner's word, 2026-11-24: the
    // sidebar "Does not need to display city production info. Can keep
    // basic city info"), and Production (O), which opens it there.
    assert_eq!(s.city()[0], "Wrenfold");
    assert!(!s.city().iter().any(|l| l.starts_with("Can build")), "{:?}", s.city());
    assert_eq!(visible(&s), Some(Visibility::Visible));
    push(&mut s, CITY_DETAILS_ID);
    assert_eq!(s.production().and_then(|p| p.chosen_city()), Some(city_id(&s, WRENFOLD)));
    type_char(&mut s, 'e');
    // Low Tarn, nobody's: its lines from outside, and nothing to open.
    s.screen.view.center_on(LOW_TARN);
    let p = pixel_of(&s, LOW_TARN);
    click(&mut s, p);
    assert_eq!(s.city()[0], "Low Tarn");
    assert_eq!(visible(&s), Some(Visibility::Gone), "nothing more to open: what shows is all");
    // No city: neither.
    let p = pixel_of(&s, Hex::new(15, 5));
    click(&mut s, p);
    assert!(s.city().is_empty());
    assert_eq!(visible(&s), Some(Visibility::Gone));
}

/// The sidebar is narrow: the rows of its list of what needs orders fit in
/// it, clear of its scroll bar, at 1x and at 2x.
#[test]
fn the_sidebars_list_fits_in_it() {
    for (w, h, dpi) in [(1024, 768, 96), (2048, 1536, 192)] {
        let mut s = session_at(w, h, dpi);
        s.pump();
        s.screen.settle();
        s.frame(0);
        let side = frame(&s, "main_sidebar");
        assert!(!s.orders_rows().is_empty(), "the stack that waits, at least");
        for i in 0..s.orders_rows().len() {
            let r = frame(&s, &hexlords::orders_list::row_id(i));
            let right = side.right() - 8 * dpi / 96;
            assert!(r.w > 0 && side.x <= r.x && r.right() <= right, "row {i} at {w}: {r:?} in {side:?}");
            assert!(r.bottom() <= side.bottom(), "row {i} at {w}: {r:?} in {side:?}");
        }
    }
}

#[test]
fn the_windows_fit_the_map_and_take_the_wheel_from_it() {
    for (w, h, dpi) in [(1024, 768, 96), (2048, 1536, 192)] {
        let mut s = session_at(w, h, dpi);
        choose(&mut s, MENU_CITIES_ID, ALL_CITIES_ID);
        let (list, map) = (frame(&s, LIST_WINDOW_ID), s.screen.map_rect());
        assert!(list.x >= map.x && list.right() <= map.right(), "{w}x{h}: {list:?} {map:?}");
        // The wheel over a window is the window's, not the map's.
        let middle = s.screen.view.middle();
        let over = Point::new(list.x + list.w / 2, list.y + list.h / 2);
        assert!(!s.screen.scroll(over, 0.0, 300.0), "{w}x{h}");
        assert_eq!(s.screen.view.middle(), middle);
        // So over the production panel, which covers the map, the city in
        // it: the wheel scrolls them, the map stays.
        type_char(&mut s, 'e');
        let panel = frame(&s, hexlords::production_window::PRODUCTION_WINDOW_ID);
        assert_eq!(panel, map, "{w}x{h}");
        let city = frame(&s, CITY_WINDOW_ID);
        assert!(city.x > map.x && city.right() <= map.right(), "{w}x{h}: {city:?}");
        let over = Point::new(city.x + city.w / 2, city.y + city.h / 4);
        assert!(!s.screen.scroll(over, 0.0, 300.0), "{w}x{h}");
        assert_eq!(s.screen.view.middle(), middle);
        // And the keyboard is still the map's (the session hands the
        // panel its keys).
        assert_eq!(s.screen.ui.focused(), Some(s.screen.map_widget()));
    }
}

#[test]
fn what_a_city_can_build_shows_its_icon_and_numbers_and_all_about_it_under_the_pointer() {
    let mut s = session();
    push(&mut s, CITY_DETAILS_ID);
    // A button each: the unit's icon, its name, strength and moves.
    let text = |s: &Session, name: &str| s.screen.ui.text(widget(s, name)).unwrap_or("").to_string();
    // (In the production panel, a box as a stack's: its price and turns.)
    assert_eq!(text(&s, &format!("{}_text", build_id(0))), "9g 2t");
    assert_eq!(text(&s, &format!("{}_text", build_id(1))), "0g 1t");
    let icon = widget(&s, &format!("{}_icon", build_id(0)));
    assert!(s.screen.area(icon).w > 0, "the icon has room");
    // Nothing under the pointer, nothing built: a hint.
    assert_eq!(s.city_window().unwrap().details(), ["Point at one: all about it shows here."]);
    // The pointer on Riders: all about them; the window keeps its size.
    let before = frame(&s, CITY_WINDOW_ID);
    let r = s.screen.area(widget(&s, &build_id(0)));
    common::hover(&mut s, Point::new(r.x + r.w / 2, r.y + r.h / 2));
    assert_eq!(frame(&s, CITY_WINDOW_ID), before);
    let details = s.city_window().unwrap().details();
    assert_eq!(details[..2], ["Riders: strength 4, moves 10", "Builds in 2 turns, price 9; upkeep 0"]);
    assert!(details[2].starts_with("Enters: grass 2"), "{details:?}");
    // Away again: what it builds, once it builds something.
    push(&mut s, &build_id(1));
    common::hover(&mut s, Point::new(5, 5));
    assert_eq!(s.city_window().unwrap().details()[0], "Militia: strength 2, moves 8");
}
