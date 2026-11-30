//! A click on the map with a stack selected, where the person's intent
//! could be two things (the owner, 2026-11-21: "switching stacks is legit
//! but so is combining them ... a popup to ask intent"; "a popup ...
//! explaining the units' current mission and asking for permission to
//! override"; "I don't seem to be able to attack an enemy stack at one of
//! my rally points").

use crate::common;

use common::{assets, click, pixel_of, press, push_widget, type_char};
use hexlords::city_windows::CITY_RALLY_ID;
use hexlords::game::Game;
use hexlords::options_window::Options;
use hexlords::orders::{Event, Order, RallyPoint};
use hexlords::patrol_window::PATROL_OK_ID;
use hexlords::session::{MISSION_ASK_ID, MISSION_GO_ID, MISSION_KEEP_ID, MISSION_TAKE_ID, Session, unit_button_id};
use hexlords::setup::{Fog, Setup};
use hexlords::state::scenario::{self, Scenario};
use hexlords::state::{Hex, Sends, Side, TileType, UnitId};
use turbo_ferret::{Size, SpecialKey};

const REDHOLD: Hex = Hex::new(5, 5);
const POINT: Hex = Hex::new(10, 5);

/// 30 x 30 grass: red's Redhold, blue's Bluemoor far off. Soldiers go 6
/// hexes a turn; levies are weak.
fn game() -> Game {
    let mut rows = vec!["g".repeat(30); 30];
    rows[5] = format!("{}c{}c{}", "g".repeat(5), "g".repeat(19), "g".repeat(4));
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit soldiers\nname Soldiers\nstrength 3\nmoves 12\nenter grass 2, city 1\n\
                 unit levy\nname Levy\nstrength 1\nmoves 12\nenter grass 2, city 1\n";
    let cities = "city 5 5\nname Redhold\nside red\ncity 5 25\nname Bluemoor\nside blue\n";
    let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
    let game = Game::from_scenario(Scenario { map, assets: None, warnings });
    let mut setup = Setup::solo(&game.map, Some(Side::Red), "passive");
    setup.combat.chance = 0;
    game.with_setup(setup)
}

fn put(game: &mut Game, side: Side, kind: &str, hex: Hex) -> UnitId {
    let kind = game.map.units().kind_named(kind).unwrap();
    let id = game.map.new_unit_of(side, kind).unwrap();
    game.map.place_unit(id, hex).unwrap();
    id
}

fn session(game: Game, options: Options) -> Session {
    Session::with_options(&assets(), Size::new(1024, 768), 96, game, options).expect("the session starts")
}

fn click_hex(s: &mut Session, hex: Hex) {
    s.screen.view.center_on(hex);
    let p = pixel_of(s, hex);
    click(s, p);
}

fn pos(s: &Session, id: UnitId) -> Hex {
    s.screen.game.map.units().get(id).unwrap().pos()
}

/// What the window that asks says.
fn asks(s: &Session) -> Vec<String> {
    if !s.asks_mission() {
        return Vec::new();
    }
    common::descendants(s, MISSION_ASK_ID).into_iter().filter_map(|w| s.screen.ui.text(w).map(str::to_string)).collect()
}

#[test]
fn a_click_on_another_stack_in_reach_asks_join_or_take_and_enter_joins_a_stack_the_person_chose() {
    let mut game = game();
    let (a, b) = (
        put(&mut game, Side::Red, "soldiers", Hex::new(10, 5)),
        put(&mut game, Side::Red, "soldiers", Hex::new(10, 8)),
    );
    let mut s = session(game, Options::manual());
    click_hex(&mut s, Hex::new(10, 5));
    click_hex(&mut s, Hex::new(10, 8));
    let says = asks(&s);
    assert!(says.iter().any(|t| t == "Join the stack at row 10, column 8, or take that stack?"), "{says:?}");
    assert_eq!(pos(&s, a), Hex::new(10, 5), "nothing yet");
    // The person chose this stack: Enter joins.
    press(&mut s, SpecialKey::Enter);
    assert!(!s.asks_mission());
    assert_eq!((pos(&s, a), pos(&s, b)), (Hex::new(10, 8), Hex::new(10, 8)), "together");
}

#[test]
fn with_the_screens_choice_enter_takes_the_other_stack() {
    let mut game = game();
    let a = put(&mut game, Side::Red, "soldiers", Hex::new(10, 5));
    let b = put(&mut game, Side::Red, "soldiers", Hex::new(10, 8));
    // The screen selects the stack nearest the cursor (Redhold, empty: a;
    // Options: its first).
    let mut s = session(game, Options { next_after_move: true, ..Options::default() });
    assert_eq!(s.screen.game.selection(), [a]);
    click_hex(&mut s, Hex::new(10, 8));
    assert!(s.asks_mission());
    press(&mut s, SpecialKey::Enter);
    assert_eq!(s.screen.game.selection(), [b], "taken");
    assert_eq!(pos(&s, a), Hex::new(10, 5), "nobody moved");
    // Never mind: nothing.
    click_hex(&mut s, Hex::new(10, 5));
    push_widget(&mut s, MISSION_KEEP_ID);
    assert_eq!(s.screen.game.selection(), [b]);
}

#[test]
fn defenders_at_a_rally_point_say_so_before_new_orders() {
    let mut game = game();
    game.apply(Order::RallyPoint { n: 0, point: Some(RallyPoint { at: POINT, defend: true }) }).unwrap();
    let a = put(&mut game, Side::Red, "soldiers", REDHOLD);
    let b = put(&mut game, Side::Red, "soldiers", REDHOLD);
    game.apply(Order::GoTo { units: vec![a, b], to: POINT, via: Vec::new() }).unwrap();
    let mut s = session(game, Options::manual());
    assert!(s.next_turn());
    click_hex(&mut s, POINT);
    assert_eq!(s.screen.game.selection().len(), 2);
    let to = Hex::new(12, 6);
    click_hex(&mut s, to);
    let says = asks(&s);
    assert!(says.iter().any(|t| t == "These 2 units are defending rally point 0."), "{says:?}");
    // Keep their orders: nothing.
    push_widget(&mut s, MISSION_KEEP_ID);
    assert_eq!(pos(&s, a), POINT);
    // Send them: they go.
    click_hex(&mut s, to);
    push_widget(&mut s, MISSION_GO_ID);
    assert_eq!((pos(&s, a), pos(&s, b)), (to, to));
}

/// The question counts those the orders are whose: one defender taken along
/// with two that wait is "1 of these 3 units", not "These 3 units" (it once
/// said all of the selected were defending).
#[test]
fn the_question_counts_only_those_with_orders() {
    let mut game = game();
    let ids: Vec<UnitId> = (0..3).map(|_| put(&mut game, Side::Red, "soldiers", REDHOLD)).collect();
    game.apply(Order::Defend { units: vec![ids[0]], on: true }).unwrap();
    let mut s = session(game, Options::manual());
    for id in &ids {
        if !s.screen.game.selection().contains(id) {
            s.screen.game.toggle_unit(*id);
        }
    }
    assert_eq!(s.screen.game.selection().len(), 3);
    click_hex(&mut s, Hex::new(12, 6));
    let says = asks(&s);
    assert!(says.iter().any(|t| t == "1 of these 3 units is defending Redhold."), "{says:?}");
    // Two of the three.
    push_widget(&mut s, MISSION_KEEP_ID);
    s.screen.game.apply(Order::Defend { units: vec![ids[1]], on: true }).unwrap();
    for id in &ids {
        if !s.screen.game.selection().contains(id) {
            s.screen.game.toggle_unit(*id);
        }
    }
    click_hex(&mut s, Hex::new(12, 6));
    let says = asks(&s);
    assert!(says.iter().any(|t| t == "2 of these 3 units are defending Redhold."), "{says:?}");
}

#[test]
fn a_unit_on_its_way_says_where_before_new_orders() {
    let mut game = game();
    let far = Hex::new(25, 5);
    game.apply(Order::RallyPoint { n: 0, point: Some(RallyPoint { at: far, defend: false }) }).unwrap();
    let a = put(&mut game, Side::Red, "soldiers", REDHOLD);
    game.apply(Order::GoTo { units: vec![a], to: far, via: Vec::new() }).unwrap();
    let mut s = session(game, Options::manual());
    assert!(s.next_turn());
    let at = pos(&s, a);
    click_hex(&mut s, at);
    click_hex(&mut s, Hex::new(at.row, at.col + 3));
    let says = asks(&s);
    assert!(says.iter().any(|t| t == "This unit is on the way to rally point 0 (row 25, column 5)."), "{says:?}");
    press(&mut s, SpecialKey::Enter);
    assert_eq!(pos(&s, a), Hex::new(at.row, at.col + 3), "sent");
}

#[test]
fn a_click_on_a_rally_point_with_a_stack_there_asks_send_or_take() {
    let mut game = game();
    game.apply(Order::RallyPoint { n: 0, point: Some(RallyPoint { at: POINT, defend: false }) }).unwrap();
    let rallied = put(&mut game, Side::Red, "soldiers", POINT);
    let a = put(&mut game, Side::Red, "soldiers", Hex::new(12, 9));
    let mut s = session(game, Options::manual());
    click_hex(&mut s, Hex::new(12, 9));
    click_hex(&mut s, POINT);
    let says = asks(&s);
    assert!(says.iter().any(|t| t == "Send it to rally point 0, or take the stack there?"), "{says:?}");
    // Take the stack there: the rally's stack is selected, to move it out.
    push_widget(&mut s, MISSION_TAKE_ID);
    assert_eq!(s.screen.game.selection(), [rallied]);
    assert_eq!(pos(&s, a), Hex::new(12, 9));
}

#[test]
fn an_enemy_stack_on_a_rally_point_is_attacked_by_a_click() {
    let mut game = game();
    game.apply(Order::RallyPoint { n: 0, point: Some(RallyPoint { at: POINT, defend: true }) }).unwrap();
    let a = put(&mut game, Side::Red, "soldiers", Hex::new(12, 5));
    let levy = put(&mut game, Side::Blue, "levy", POINT);
    let mut s = session(game, Options::manual());
    let before = s.screen.game.history().len();
    click_hex(&mut s, Hex::new(12, 5));
    click_hex(&mut s, POINT);
    let fought = s.screen.game.history()[before..].iter().any(|r| matches!(r.event, Event::Battle { .. }));
    assert!(fought, "a battle (it stood beside the point instead)");
    assert!(s.screen.game.map.units().get(levy).is_none(), "the levy fell");
    assert_eq!(pos(&s, a), POINT);
}

/// The review (2026-11-21): a city's Send to begun while the window asked
/// about a stack's orders left it open, and Enter (the pick's) sent the
/// stack instead.
#[test]
fn a_pick_ends_the_question_about_a_stacks_orders() {
    let mut game = game();
    let a = put(&mut game, Side::Red, "soldiers", REDHOLD);
    let b = put(&mut game, Side::Red, "soldiers", REDHOLD);
    game.apply(Order::Defend { units: vec![a, b], on: true }).unwrap();
    let mut s = session(game, Options::manual());
    click_hex(&mut s, REDHOLD);
    click_hex(&mut s, Hex::new(8, 5));
    assert!(s.asks_mission());
    type_char(&mut s, 'o');
    push_widget(&mut s, CITY_RALLY_ID);
    assert!(s.picking().is_some() && !s.asks_mission(), "the pick's, not the question's");
    s.screen.game.set_cursor(Hex::new(9, 9));
    press(&mut s, SpecialKey::Enter);
    assert_eq!(pos(&s, a), REDHOLD, "the defenders stay");
    // (The pick's: the city sends there, or says why not: it builds nothing.)
    let sends = s.screen.game.map.city_at(REDHOLD).unwrap().sends.clone();
    let city_refused = s.refusal().is_some_and(|r| r[0] == "The city's new units cannot go there.");
    assert!(sends != Sends::Stay || city_refused, "{sends:?} {:?}", s.refusal());
}

/// The review (2026-11-21): the question outlived a change of selection
/// (Undo, a unit's box, Done), and then took Enter, meant for the stack
/// selected now.
#[test]
fn another_selection_ends_the_question_about_a_stacks_orders() {
    // Undo: the stack moved before is selected again.
    let mut g = game();
    let a = put(&mut g, Side::Red, "soldiers", REDHOLD);
    g.apply(Order::Defend { units: vec![a], on: true }).unwrap();
    let w = put(&mut g, Side::Red, "soldiers", Hex::new(15, 15));
    let mut s = session(g, Options::manual());
    click_hex(&mut s, Hex::new(15, 15));
    click_hex(&mut s, Hex::new(15, 17));
    click_hex(&mut s, REDHOLD);
    click_hex(&mut s, Hex::new(8, 5));
    assert!(s.asks_mission());
    s.undo();
    s.pump();
    assert!(!s.asks_mission(), "undo: gone");
    s.screen.game.set_cursor(Hex::new(16, 15));
    press(&mut s, SpecialKey::Enter);
    assert_eq!(pos(&s, w), Hex::new(16, 15), "Enter moves the stack selected now");

    // A unit's box: some of the stack.
    let mut g = game();
    let a = put(&mut g, Side::Red, "soldiers", REDHOLD);
    let b = put(&mut g, Side::Red, "soldiers", REDHOLD);
    g.apply(Order::Defend { units: vec![a, b], on: true }).unwrap();
    let mut s = session(g, Options::manual());
    click_hex(&mut s, REDHOLD);
    click_hex(&mut s, Hex::new(8, 5));
    assert!(s.asks_mission());
    push_widget(&mut s, &unit_button_id(0));
    assert!(!s.asks_mission(), "a box: gone");

    // Done: the next stack is selected.
    let mut g = game();
    let a = put(&mut g, Side::Red, "soldiers", REDHOLD);
    g.apply(Order::Defend { units: vec![a], on: true }).unwrap();
    let b = put(&mut g, Side::Red, "soldiers", Hex::new(15, 15));
    let mut s = session(g, Options::default());
    click_hex(&mut s, REDHOLD);
    click_hex(&mut s, Hex::new(8, 5));
    assert!(s.asks_mission());
    type_char(&mut s, 'd');
    assert_eq!(s.screen.game.selection(), [b]);
    assert!(!s.asks_mission(), "Done: gone");
    s.screen.game.set_cursor(Hex::new(15, 17));
    press(&mut s, SpecialKey::Enter);
    assert_eq!(pos(&s, b), Hex::new(15, 17));
}

/// The review (2026-11-21): a stack the screen chose, dropped (Esc) and
/// chosen again by the person, was still the screen's choice: Enter took
/// the other stack instead of joining it.
#[test]
fn a_stack_chosen_again_by_the_person_is_theirs() {
    let mut game = game();
    let a = put(&mut game, Side::Red, "soldiers", Hex::new(10, 5));
    let b = put(&mut game, Side::Red, "soldiers", Hex::new(10, 8));
    let mut s = session(game, Options { next_after_move: true, ..Options::default() });
    assert_eq!(s.screen.game.selection(), [a], "the screen chose a");
    press(&mut s, SpecialKey::Esc);
    click_hex(&mut s, Hex::new(10, 5));
    click_hex(&mut s, Hex::new(10, 8));
    assert!(s.asks_mission());
    press(&mut s, SpecialKey::Enter);
    assert_eq!((pos(&s, a), pos(&s, b)), (Hex::new(10, 8), Hex::new(10, 8)), "joined");
}

/// The review (2026-11-21): a march stopped short waits for orders, and yet
/// a click asked whether to end them.
#[test]
fn a_march_stopped_short_is_given_new_orders_without_a_question() {
    let mut game = game();
    let a = put(&mut game, Side::Red, "soldiers", Hex::new(10, 5));
    put(&mut game, Side::Blue, "levy", Hex::new(10, 7));
    game.apply(Order::GoTo { units: vec![a], to: Hex::new(10, 7), via: Vec::new() }).unwrap();
    assert!(game.map.units().get(a).unwrap().stalled);
    let mut s = session(game, Options::manual());
    click_hex(&mut s, Hex::new(10, 5));
    click_hex(&mut s, Hex::new(12, 5));
    assert!(!s.asks_mission());
    assert_eq!(pos(&s, a), Hex::new(12, 5));
}

/// The review (2026-11-21): a patrol the game refused after its window was
/// left with nothing selected; it stays selected, to try again.
#[test]
fn a_patrol_refused_stays_selected() {
    let mut game = game();
    let a = put(&mut game, Side::Red, "soldiers", Hex::new(10, 5));
    let mut s = session(game, Options::manual());
    click_hex(&mut s, Hex::new(10, 5));
    type_char(&mut s, 'p');
    click_hex(&mut s, Hex::new(10, 8));
    assert!(s.patrol_window().is_some());
    // Its waypoint is under water meanwhile (as by another hand): the
    // patrol is refused.
    s.screen.game.map.tile_mut(Hex::new(10, 8)).unwrap().kind = TileType::Water;
    push_widget(&mut s, PATROL_OK_ID);
    assert!(s.refusal().is_some(), "said why");
    assert_eq!(s.screen.game.selection(), [a], "still selected");
}

/// The review (2026-11-21): under fog of war, an enemy on a rally point the
/// side cannot see decided what a click there did (a march bound to the
/// point, or not), which gave it away.
#[test]
fn an_enemy_unseen_on_a_rally_point_changes_nothing() {
    let game = game();
    let mut setup = game.setup().clone();
    setup.fog = Fog::On;
    let mut game = game.with_setup(setup);
    let far = Hex::new(25, 5);
    game.apply(Order::RallyPoint { n: 0, point: Some(RallyPoint { at: far, defend: false }) }).unwrap();
    put(&mut game, Side::Blue, "levy", far);
    assert!(!game.sight(Side::Red).sees(far));
    assert_eq!(game.rally_target(Side::Red, far), Some(0));
}

/// The owner (2026-11-30): "we should have some options and/or hotkeys to
/// make quicker subselections. For instance flip the stack between the
/// currently selected and the unselected units, select all the units except
/// the selected one (used with a modified click maybe?)". Shift+click on a
/// unit's box: all of the stack but it; I: those not selected are, the
/// others not.
#[test]
fn shift_click_takes_all_but_one_and_i_flips_the_selection() {
    let mut game = game();
    let at = Hex::new(10, 10);
    let units: Vec<UnitId> =
        ["soldiers", "soldiers", "levy"].iter().map(|k| put(&mut game, Side::Red, k, at)).collect();
    let mut s = session(game, Options::default());
    click_hex(&mut s, at);
    assert_eq!(s.screen.game.selection(), units.as_slice(), "the whole stack");
    // Shift+click on the levy's box (the third unit): the soldiers.
    let r = s.screen.area(common::widget(&s, &unit_button_id(2)));
    common::shift_click(&mut s, turbo_ferret::Point::new(r.x + r.w / 2, r.y + r.h / 2));
    assert_eq!(s.screen.game.selection(), &units[..2]);
    // I: the levy.
    type_char(&mut s, 'i');
    assert_eq!(s.screen.game.selection(), &units[2..]);
    // Again, from the Units menu: the soldiers.
    common::choose(&mut s, hexlords::session::MENU_UNITS_ID, hexlords::session::INVERT_ID);
    assert_eq!(s.screen.game.selection(), &units[..2]);
    // A plain click on a box still takes it in, or leaves it out.
    push_widget(&mut s, &unit_button_id(2));
    assert_eq!(s.screen.game.selection(), units.as_slice());
    // Everything selected: I leaves nothing selected.
    type_char(&mut s, 'i');
    assert!(s.screen.game.selection().is_empty());
}
