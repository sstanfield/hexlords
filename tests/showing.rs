//! Moves shown as they happen (the owner's word, 2026-11-21): "when units
//! move the player should see them moving and visibility opening up ...
//! This seeing movement should also apply to enemies, any units that you
//! can see ... the map should center on the action and show it ... Any
//! [battle] your side is in should open the combat dialog". An option, on
//! at first; the game's state changes at once, and only the screen shows
//! it going.

use crate::common;

use common::{assets, click, pixel_of, push_widget};
use hexlords::battle_window::BATTLE_CLOSE_ID;
use hexlords::game::Game;
use hexlords::options_window::Options;
use hexlords::orders::{Event, Order};
use hexlords::screen::Scene;
use hexlords::session::{BEGIN_TURN_ID, END_TURN_ID, GAME_OVER_ID, Session};
use hexlords::setup::{Fog, Setup};
use hexlords::showing::{STEP_MS, WAY_MS};
use hexlords::state::scenario::{self, Scenario};
use hexlords::state::{Hex, Side, TileType, UnitId};
use turbo_ferret::Size;

const REDHOLD: Hex = Hex::new(5, 5);

/// 30 x 30 grass: red's Redhold (a levy in it) and Redfar, blue's
/// Bluemoor; soldiers go 6 hexes a turn.
fn game(fog: Fog, blue: &str, place: impl FnOnce(&mut Game)) -> Game {
    let mut rows = vec!["g".repeat(30); 30];
    rows[5] = format!("{}c{}c{}", "g".repeat(5), "g".repeat(14), "g".repeat(9));
    rows[25] = format!("{}c{}", "g".repeat(25), "g".repeat(4));
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit soldiers\nname Soldiers\nstrength 3\nmoves 12\nenter grass 2, city 1\n\
                 unit levy\nname Levy\nstrength 1\nmoves 12\nenter grass 2, city 1\n";
    let cities = "city 5 5\nname Redhold\nside red\ngarrison levy\n\
                  city 25 25\nname Redfar\nside red\n\
                  city 5 20\nname Bluemoor\nside blue\n";
    let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
    let mut game = Game::from_scenario(Scenario { map, assets: None, warnings });
    place(&mut game);
    let mut setup = Setup::solo(&game.map, Some(Side::Red), "passive");
    setup.set_players(&format!("blue={blue}")).unwrap();
    (setup.fog, setup.combat.chance) = (fog, 0);
    game.with_setup(setup)
}

fn put(game: &mut Game, side: Side, kind: &str, hex: Hex) -> UnitId {
    let kind = game.map.units().kind_named(kind).unwrap();
    let id = game.map.new_unit_of(side, kind).unwrap();
    game.map.place_unit(id, hex).unwrap();
    id
}

fn session(game: Game) -> Session {
    let options = Options { show_moves: true, show_own_moves: true, ..Options::manual() };
    Session::with_options(&assets(), Size::new(1024, 768), 96, game, options).expect("the session starts")
}

fn click_hex(s: &mut Session, hex: Hex) {
    s.screen.view.center_on(hex);
    let p = pixel_of(s, hex);
    click(s, p);
}

/// The units shown going, and where (the hex they are nearest).
fn going(s: &Session) -> Vec<(Vec<UnitId>, Hex)> {
    Scene::moving(s).into_iter().map(|m| (m.units, m.hex)).collect()
}

#[test]
fn a_stack_moved_is_shown_going_hex_by_hex_while_the_game_has_it_there() {
    let mut a = None;
    let mut s = session(game(Fog::Off, "passive", |g| a = Some(put(g, Side::Red, "soldiers", Hex::new(10, 5)))));
    let a = a.unwrap();
    click_hex(&mut s, Hex::new(10, 5));
    let to = Hex::new(10, 8);
    click_hex(&mut s, to);
    assert_eq!(s.screen.game.map.units().get(a).unwrap().pos(), to, "the game has it there at once");
    s.frame(1000);
    assert_eq!(going(&s), [(vec![a], Hex::new(10, 5))], "it sets off");
    s.frame(1000 + STEP_MS + STEP_MS / 2 + 1);
    let shown = going(&s);
    assert!(shown.len() == 1 && shown[0].1 != Hex::new(10, 5) && shown[0].1 != to, "on its way: {shown:?}");
    s.frame(1000 + WAY_MS + 1);
    assert!(going(&s).is_empty(), "there");
}

#[test]
fn the_fog_opens_as_the_stack_goes() {
    let mut s = session(game(Fog::On, "passive", |g| {
        put(g, Side::Red, "soldiers", Hex::new(10, 5));
    }));
    let beyond = Hex::new(10, 13);
    click_hex(&mut s, Hex::new(10, 5));
    click_hex(&mut s, Hex::new(10, 11));
    assert!(s.sight().sees(beyond), "the side sees it now");
    s.frame(1000);
    assert!(!Scene::sight(&s).sees(beyond), "but it is not shown yet");
    s.frame(1000 + WAY_MS + 1);
    assert!(Scene::sight(&s).sees(beyond), "once the stack is there");
}

#[test]
fn the_computer_plays_an_order_at_a_time_its_stacks_shown_going() {
    let mut s = session(game(Fog::Off, "simple", |g| {
        put(g, Side::Blue, "soldiers", Hex::new(12, 20));
        put(g, Side::Blue, "soldiers", Hex::new(12, 20));
    }));
    s.end_turn();
    let mut seen_going = false;
    let mut t = 0;
    while s.screen.game.player() == Side::Blue && t < 120_000 {
        t += 50;
        s.frame(t);
        let blue = going(&s).iter().any(|(units, _)| units.iter().all(|u| u.side == Side::Blue));
        seen_going |= blue;
    }
    assert!(seen_going, "blue's stack was shown going in blue's turn");
    assert_eq!(s.screen.game.player(), Side::Red, "and red's turn came");
    assert!(t > STEP_MS, "not at once");
}

#[test]
fn a_battle_the_computer_fights_against_the_person_is_played_out_before_it_goes_on() {
    let mut s = session(game(Fog::Off, "simple", |g| {
        for _ in 0..3 {
            put(g, Side::Blue, "soldiers", Hex::new(5, 9));
        }
    }));
    s.end_turn();
    let mut t = 0;
    while s.battle().is_none() && t < 60_000 {
        t += 50;
        s.frame(t);
    }
    let battle = s.battle().expect("the battle's window opened");
    assert!(!battle.done(), "it is played out");
    assert_eq!(s.screen.game.player(), Side::Blue, "in blue's turn, which waits for it");
    let fought = s.screen.game.history().iter().any(|r| matches!(r.event, Event::Battle { at: REDHOLD, .. }));
    assert!(fought);
    while s.battle().is_some_and(|b| !b.done()) && t < 120_000 {
        t += 50;
        s.frame(t);
    }
    // It waits for the person to close the window (the owner's word,
    // 2026-11-22: "let the user dismiss the box ... before moving on. The
    // user can miss details otherwise"; it went on by itself after a
    // moment before), however long that takes.
    for _ in 0..200 {
        t += 50;
        s.frame(t);
    }
    assert!(s.battle().is_some_and(|b| b.done()));
    assert_eq!(s.screen.game.player(), Side::Blue, "still, with the window open");
    // Enter closes it (as Close and Esc do), and the game goes on.
    assert!(common::press(&mut s, turbo_ferret::SpecialKey::Enter));
    s.pump();
    assert!(s.battle().is_none(), "closed");
    for _ in 0..200 {
        t += 50;
        s.frame(t);
    }
    assert_eq!(s.screen.game.player(), Side::Red, "then on");
}

/// Without a window nothing is kept for showing: the headless games and
/// the agents pay nothing for it.
#[test]
fn a_game_keeps_what_happens_only_when_watched() {
    let mut a = None;
    let mut game = game(Fog::Off, "passive", |g| a = Some(put(g, Side::Red, "soldiers", Hex::new(10, 5))));
    let a = a.unwrap();
    game.apply(Order::Move { units: vec![a], to: Hex::new(10, 6) }).unwrap();
    assert!(game.take_happened().is_empty());
    game.watch(true);
    game.apply(Order::Move { units: vec![a], to: Hex::new(10, 7) }).unwrap();
    let happened = game.take_happened();
    let way = vec![Hex::new(10, 6), Hex::new(10, 7)];
    assert!(matches!(&happened[..], [(None, Event::Moved { way: w, .. })] if *w == way), "{happened:?}");
    assert!(game.view_for(Side::Red).take_happened().is_empty(), "nor does an agent's view");
}

/// 30 x 30 grass: red's Redhold and Greenwood's and Bluemoor's levies;
/// `players` says who plays each side.
fn three_sides(players: &str, place: impl FnOnce(&mut Game)) -> Game {
    let mut rows = vec!["g".repeat(30); 30];
    rows[5] = format!("{}c{}c{}", "g".repeat(5), "g".repeat(14), "g".repeat(9));
    rows[25] = format!("{}c{}", "g".repeat(25), "g".repeat(4));
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit soldiers\nname Soldiers\nstrength 3\nmoves 12\nenter grass 2, city 1\n\
                 unit levy\nname Levy\nstrength 1\nmoves 12\nenter grass 2, city 1\n";
    let cities = "city 5 5\nname Redhold\nside red\ngarrison levy\n\
                  city 25 25\nname Greenwood\nside green\ngarrison levy\n\
                  city 5 20\nname Bluemoor\nside blue\ngarrison levy\n";
    let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
    let mut game = Game::from_scenario(Scenario { map, assets: None, warnings });
    place(&mut game);
    let mut setup = Setup::solo(&game.map, Some(Side::Red), "passive");
    setup.set_players(players).unwrap();
    setup.combat.chance = 0;
    game.with_setup(setup)
}

/// The review (2026-11-21): in hotseat, the next person's turn began, with
/// no cover over it, while the computer's last moves were still being
/// shown: the map showed it as that side knows it, and the person at the
/// screen could end its turn. The screen stays the last person's until the
/// turn is handed over.
#[test]
fn a_turn_is_handed_over_once_the_one_before_has_been_shown() {
    let mut s = session(three_sides("red=person,green=passive,blue=person", |g| {
        let id = put(g, Side::Green, "soldiers", Hex::new(15, 15));
        g.map.unit_mut(id).unwrap().marauding = true;
    }));
    // (In hotseat the first person is handed the game too.)
    push_widget(&mut s, BEGIN_TURN_ID);
    assert!(!s.covered());
    s.end_turn();
    let (mut t, mut held) = (0, false);
    while !s.covered() && t < 20_000 {
        t += 16;
        s.frame(t);
        if s.screen.game.player() == Side::Blue && !s.covered() {
            held = true;
            assert_eq!(s.seer(), Side::Red, "still the last person's screen");
            push_widget(&mut s, END_TURN_ID);
            push_widget(&mut s, END_TURN_ID);
            assert_eq!(s.screen.game.player(), Side::Blue, "blue's turn is not the screen's to end yet");
        }
    }
    assert!(held, "green's marauders were shown going in blue's turn");
    assert!(s.covered() && s.screen.game.player() == Side::Blue, "then blue's turn, covered");
}

/// The review (2026-11-21): played an order at a time, the computer's last
/// order could be taken back by the person's Undo.
#[test]
fn undo_takes_back_nothing_in_the_computers_turn() {
    let mut blue = Vec::new();
    let mut s = session(three_sides("red=person,green=passive,blue=simple", |g| {
        blue.push(put(g, Side::Blue, "soldiers", Hex::new(12, 20)));
        blue.push(put(g, Side::Blue, "soldiers", Hex::new(12, 20)));
    }));
    s.end_turn();
    let (mut t, mut tried) = (0, false);
    while s.screen.game.player() != Side::Red && t < 60_000 {
        t += 16;
        s.frame(t);
        let game = &s.screen.game;
        if game.player() == Side::Blue && game.can_undo() {
            let at = |s: &Session| -> Vec<Hex> {
                blue.iter().filter_map(|id| s.screen.game.map.units().get(*id)).map(|u| u.pos()).collect()
            };
            let before = at(&s);
            s.undo();
            assert_eq!(at(&s), before, "blue's move stands");
            tried = true;
        }
    }
    assert!(tried, "blue moved");
}

/// The review (2026-11-21): the battle that put the person out (and ended
/// the game) was never played out: they were out, so nobody's battles were.
#[test]
fn the_battle_that_puts_the_person_out_is_played_out() {
    let mut rows = vec!["g".repeat(30); 30];
    rows[5] = format!("{}c{}c{}", "g".repeat(5), "g".repeat(14), "g".repeat(9));
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit soldiers\nname Soldiers\nstrength 3\nmoves 12\nenter grass 2, city 1\n\
                 unit levy\nname Levy\nstrength 1\nmoves 12\nenter grass 2, city 1\n";
    let cities =
        "city 5 5\nname Redhold\nside red\ngarrison levy\ncity 5 20\nname Bluemoor\nside blue\ngarrison levy\n";
    let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
    let mut game = Game::from_scenario(Scenario { map, assets: None, warnings });
    for _ in 0..3 {
        put(&mut game, Side::Blue, "soldiers", Hex::new(5, 8));
    }
    let mut setup = Setup::solo(&game.map, Some(Side::Red), "passive");
    setup.set_players("blue=simple").unwrap();
    (setup.fog, setup.combat.chance) = (Fog::On, 0);
    let mut s = session(game.with_setup(setup));
    s.end_turn();
    let (mut t, mut seen) = (0, false);
    let over = |s: &Session| s.screen.ui.find(s.screen.ui.root(), turbo_ferret::TbId::new(GAME_OVER_ID)).is_some();
    while t < 60_000 && !over(&s) {
        t += 16;
        s.frame(t);
        seen |= s.battle().is_some();
    }
    assert_eq!(s.screen.game.winner(), Some(Side::Blue));
    assert!(seen, "the battle was played out before the game's end was said");
}

/// The review (2026-11-21): with moves not shown, the battles against the
/// person still to be played out were dropped by the person's first order.
#[test]
fn an_order_of_the_persons_leaves_the_battles_still_to_be_played_out() {
    // Red's Redhold and Redfar each with a levy, blue's soldiers beside
    // each; Redrest, out of reach, and a red unit far off.
    let mut rows = vec!["g".repeat(30); 30];
    rows[5] = format!("{}c{}c{}", "g".repeat(5), "g".repeat(14), "g".repeat(9));
    rows[15] = format!("{}c{}", "g".repeat(2), "g".repeat(27));
    rows[25] = format!("{}c{}", "g".repeat(25), "g".repeat(4));
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit soldiers\nname Soldiers\nstrength 3\nmoves 12\nenter grass 2, city 1\n\
                 unit levy\nname Levy\nstrength 1\nmoves 12\nenter grass 2, city 1\n";
    let cities = "city 5 5\nname Redhold\nside red\ngarrison levy\ncity 25 25\nname Redfar\nside red\ngarrison levy\n\
                  city 15 2\nname Redrest\nside red\ncity 5 20\nname Bluemoor\nside blue\n";
    let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
    let mut game = Game::from_scenario(Scenario { map, assets: None, warnings });
    for _ in 0..3 {
        put(&mut game, Side::Blue, "soldiers", Hex::new(5, 8));
        put(&mut game, Side::Blue, "soldiers", Hex::new(25, 22));
    }
    let red = put(&mut game, Side::Red, "soldiers", Hex::new(0, 29));
    let mut setup = Setup::solo(&game.map, Some(Side::Red), "passive");
    setup.set_players("blue=simple").unwrap();
    setup.combat.chance = 0;
    let game = game.with_setup(setup);
    let options = Options { show_moves: false, ..Options::manual() };
    let mut s = Session::with_options(&assets(), Size::new(1024, 768), 96, game, options).unwrap();
    let before = s.screen.game.history().len();
    s.end_turn();
    let mut t = 0;
    while s.battle().is_none() && t < 20_000 {
        t += 16;
        s.frame(t);
    }
    let history = s.screen.game.history();
    let battles = (before..history.len()).filter(|i| matches!(history[*i].event, Event::Battle { .. })).count();
    assert!(battles >= 2, "two battles against red ({battles})");
    push_widget(&mut s, BATTLE_CLOSE_ID);
    s.start_turn();
    s.screen.game.apply(Order::Move { units: vec![red], to: Hex::new(1, 29) }).unwrap();
    let mut again = false;
    for _ in 0..200 {
        t += 16;
        s.frame(t);
        again |= s.battle().is_some();
    }
    assert!(again, "the second battle is played out");
}

/// The view goes to the middle of what is seen of a stack's way, and
/// nowhere when none of it is (it went to the middle of the way in the fog,
/// and showed where the stack went).
#[test]
fn the_view_goes_to_what_is_seen_of_a_way_and_not_into_the_fog() {
    let (game, _) = Game::load(&assets().join("maps").join("continent")).unwrap();
    let way: Vec<Hex> = (10..20).map(|col| Hex::new(30, col)).collect();
    let half = hexlords::game::Sight::by_hand(&game.map, &|h: Hex| h.col < 14, None, Vec::new());
    assert_eq!(hexlords::showing::view_on(&way, &half), Some(Hex::new(30, 12)));
    let none = hexlords::game::Sight::by_hand(&game.map, &|_| false, None, Vec::new());
    assert_eq!(hexlords::showing::view_on(&way, &none), None);
}

/// The owner (2026-11-30): "The battle screen often open before units move
/// which is confusing. Also the results can be on the map before the battle
/// screen finishes giving away the battle." The attackers are shown going up
/// to the city, the battle opens there with the map as it was (its holder,
/// its garrison), and once its window closes the winners step in.
#[test]
fn an_attack_goes_up_to_the_city_before_its_battle_and_the_map_keeps_the_outcome_until_it_is_over() {
    let (mut red, mut levy) = (Vec::new(), None);
    let bluemoor = Hex::new(5, 20);
    let mut s = session(game(Fog::Off, "passive", |g| {
        red = (0..3).map(|_| put(g, Side::Red, "soldiers", Hex::new(5, 15))).collect();
        levy = Some(put(g, Side::Blue, "levy", bluemoor));
    }));
    let levy = levy.unwrap();
    click_hex(&mut s, Hex::new(5, 15));
    click_hex(&mut s, bluemoor);
    let game = &s.screen.game;
    assert_eq!(game.map.city_at(bluemoor).map(|c| c.side), Some(Side::Red), "the game has it taken at once");
    assert!(game.map.units().get(levy).is_none());
    // As it was: blue's, its levy in it.
    let before = |s: &Session| {
        let map = s.shown_map()?;
        Some((map.city_at(bluemoor).map(|c| c.side), map.units().get(levy).is_some()))
    };
    s.frame(1000);
    assert!(s.battle().is_none(), "no battle before they get there");
    assert_eq!(before(&s), Some((Some(Side::Blue), true)), "the map as it was");
    let shown = going(&s);
    assert!(shown.len() == 1 && shown[0].0 == red && shown[0].1 == Hex::new(5, 15), "they set off: {shown:?}");
    // There, beside the city: the battle, the map still as it was.
    s.frame(1000 + WAY_MS + 1);
    assert!(s.battle().is_some(), "the battle opens once they are beside it");
    assert_eq!(going(&s), [(red.clone(), Hex::new(5, 19))], "they wait beside the city");
    assert_eq!(before(&s), Some((Some(Side::Blue), true)));
    let mut t = 1000 + WAY_MS + 1;
    while s.battle().is_some_and(|b| !b.done()) && t < 120_000 {
        t += 50;
        s.frame(t);
    }
    assert_eq!(before(&s), Some((Some(Side::Blue), true)), "until its window is closed");
    assert!(common::press(&mut s, turbo_ferret::SpecialKey::Enter));
    s.pump();
    // Closed: they step in, the levy gone, the city blue's until they are
    // in it (the owner, 2026-12-09: a city took its new holder's color
    // before the stack that took it got there).
    t += 50;
    s.frame(t);
    assert_eq!(before(&s), Some((Some(Side::Blue), false)));
    let shown = going(&s);
    assert!(shown.len() == 1 && shown[0].0 == red, "they step in: {shown:?}");
    // In: the map is the game's.
    s.frame(t + WAY_MS + 1);
    assert!(going(&s).is_empty());
    assert_eq!(before(&s), None);
}

/// While watched, the game keeps the map as it was just before each battle
/// (for the screen to show the battle on), given once with the events;
/// unwatched, and in an agent's view, nothing.
#[test]
fn a_watched_game_keeps_the_map_as_it_was_before_each_battle() {
    let (mut red, mut levy) = (Vec::new(), None);
    let bluemoor = Hex::new(5, 20);
    let mut game = game(Fog::Off, "passive", |g| {
        red = (0..3).map(|_| put(g, Side::Red, "soldiers", Hex::new(5, 19))).collect();
        levy = Some(put(g, Side::Blue, "levy", bluemoor));
    });
    let levy = levy.unwrap();
    game.watch(true);
    game.apply(Order::Move { units: red.clone(), to: bluemoor }).unwrap();
    let happened = game.take_happened();
    let record = happened.iter().find_map(|(r, e)| matches!(e, Event::Battle { .. }).then_some(*r)).flatten();
    let maps = game.take_battle_maps();
    assert_eq!(maps.len(), 1);
    assert_eq!(Some(maps[0].0), record, "with its battle's record");
    // With the way they took to it.
    assert_eq!(maps[0].1.ways, [vec![Hex::new(5, 19), bluemoor]]);
    let before = &maps[0].1.map;
    assert!(before.units().get(levy).is_some() && game.map.units().get(levy).is_none());
    assert_eq!(before.city_at(bluemoor).map(|c| c.side), Some(Side::Blue));
    assert!(game.take_battle_maps().is_empty(), "once");
    assert!(game.view_for(Side::Red).take_battle_maps().is_empty());
    // Not taken, they go with the next events.
    let mut other = self::game(Fog::Off, "passive", |g| {
        put(g, Side::Red, "soldiers", Hex::new(5, 19));
        put(g, Side::Blue, "levy", bluemoor);
    });
    let attackers = other.map.units_at(Hex::new(5, 19)).to_vec();
    other.watch(true);
    other.apply(Order::Move { units: attackers, to: bluemoor }).unwrap();
    other.take_happened();
    other.take_happened();
    assert!(other.take_battle_maps().is_empty());
    // Unwatched: none kept.
    other.watch(false);
    assert!(other.take_battle_maps().is_empty());
}

/// A battle of a Go to (or a patrol, marauding) is shown as a move's is:
/// once, after the stack goes up to it, and not again as another's battle
/// once its window is closed (the review, 2026-11-30: it opened at once,
/// then the stack was seen going up and the hex flashed).
#[test]
fn a_battle_of_marauders_is_shown_once_after_the_way_up() {
    let (mut red, mut levy) = (Vec::new(), None);
    let bluemoor = Hex::new(5, 20);
    let mut s = session(game(Fog::Off, "passive", |g| {
        red = (0..3).map(|_| put(g, Side::Red, "soldiers", Hex::new(5, 15))).collect();
        levy = Some(put(g, Side::Blue, "levy", bluemoor));
    }));
    // Marauding: the computer leads them, and they take Bluemoor.
    click_hex(&mut s, Hex::new(5, 15));
    common::type_char(&mut s, 'u');
    assert!(s.screen.game.map.units().get(levy.unwrap()).is_none(), "fought at once");
    s.frame(1000);
    assert!(s.battle().is_none(), "not before they get there");
    s.frame(1000 + WAY_MS + 1);
    assert!(s.battle().is_some(), "then");
    let mut t = 1000 + WAY_MS + 1;
    while s.battle().is_some_and(|b| !b.done()) && t < 120_000 {
        t += 50;
        s.frame(t);
    }
    assert!(common::press(&mut s, turbo_ferret::SpecialKey::Enter));
    s.pump();
    // Closed: they step in, and that is all (no flash, no map of before
    // the battle: the levy is gone; Bluemoor blue's until they are in it).
    let levy = levy.unwrap();
    for _ in 0..10 {
        t += 50;
        s.frame(t);
        assert!(s.battle().is_none() && s.shown_map().is_none_or(|m| m.units().get(levy).is_none()));
        assert!(Scene::flash(&s).is_none());
    }
    assert!(s.shown_map().is_none(), "in it: the game's map");
    assert!(red.iter().all(|id| s.screen.game.map.units().get(*id).is_some()));
}

/// The window runs the game in a shell (`Shell`, a scene over the new game
/// screen and the game), and draws the map the shell gives it: the map as
/// it was before the battle still to be shown, as the game's session gives
/// it. The shell gave none (the owner, 2026-12-09: a stack that attacked out
/// of a city and lost "does not move on the map at all", and the city took
/// its new holder's color before the attackers got there): the window drew
/// the game's map, where the attackers were dead, so nothing went up to the
/// battle.
#[test]
fn the_window_draws_the_map_before_the_battle_and_the_losers_going_up_to_it() {
    let mut levy = None;
    let mut s = session(game(Fog::Off, "passive", |g| {
        levy = Some(put(g, Side::Red, "levy", REDHOLD));
        for _ in 0..3 {
            put(g, Side::Blue, "soldiers", Hex::new(5, 9));
        }
    }));
    let levy = levy.unwrap();
    // Out of Redhold, against three soldiers: it loses.
    click_hex(&mut s, REDHOLD);
    click_hex(&mut s, Hex::new(5, 9));
    assert!(s.screen.game.map.units().get(levy).is_none(), "dead at once in the game");
    let mut shell = hexlords::shell::Shell::playing(&common::assets(), s);
    shell.frame(1000);
    shell.frame(1000 + 2 * STEP_MS);
    let map = Scene::shown_map(&shell).expect("the map as it was before the battle");
    assert!(map.units().get(levy).is_some(), "the levy on it");
    assert_eq!(map.units_at(Hex::new(5, 9)).len(), 3, "and the soldiers it attacks");
    let moving = Scene::moving(&shell);
    assert!(moving.iter().any(|m| m.units.contains(&levy) && m.hex != REDHOLD), "going up: {moving:?}");
}

/// An empty city taken by moving in keeps its holder's color while the
/// stack that takes it is shown going there (the owner, 2026-12-09: "It
/// changes a neutral city's color before the attacking army takes it").
#[test]
fn a_city_taken_keeps_its_color_until_the_stack_is_shown_in_it() {
    let bluemoor = Hex::new(5, 20);
    let mut red = None;
    let mut s = session(game(Fog::Off, "passive", |g| {
        red = Some(put(g, Side::Red, "soldiers", Hex::new(5, 15)));
        let id = g.map.city_at(bluemoor).map(|c| c.id).unwrap();
        g.map.city_mut(id).unwrap().walls = 2;
    }));
    click_hex(&mut s, Hex::new(5, 15));
    click_hex(&mut s, bluemoor);
    let city = s.screen.game.map.city_at(bluemoor).map(|c| (c.side, c.walls));
    assert_eq!(city, Some((Side::Red, 1)), "taken at once in the game, its walls a level down");
    let holder = |s: &Session| s.shown_map().and_then(|m| m.city_at(bluemoor)).map(|c| c.side);
    s.frame(1000);
    assert_eq!(holder(&s), Some(Side::Blue), "blue's while they set off");
    // (Its walls as they were too: the review, 2026-12-09.)
    assert_eq!(s.shown_map().and_then(|m| m.city_at(bluemoor)).map(|c| c.walls), Some(2));
    s.frame(1000 + 2 * STEP_MS);
    assert!(going(&s).iter().any(|(units, _)| units.contains(&red.unwrap())));
    assert_eq!(holder(&s), Some(Side::Blue), "and on their way");
    s.frame(1000 + WAY_MS + 1);
    assert!(going(&s).is_empty());
    assert_eq!(s.shown_map().map(|_| ()), None, "there: the game's map, the city red's");
}

/// 30 x 30 grass with a lake down column 17 from the top to row 8; red's
/// Redhold, blue's Bluemoor; levies go far (40 hexes of grass).
fn lake(place: impl FnOnce(&mut Game)) -> Game {
    let mut rows = vec!["g".repeat(30); 30];
    for row in rows.iter_mut().take(9) {
        row.replace_range(17..18, "w");
    }
    rows[5].replace_range(5..6, "c");
    rows[25].replace_range(25..26, "c");
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit soldiers\nname Soldiers\nstrength 3\nmoves 12\nenter grass 2, city 1\n\
                 unit levy\nname Levy\nstrength 1\nmoves 80\nenter grass 2, city 1\n";
    let cities = "city 5 5\nname Redhold\nside red\n\ncity 25 25\nname Bluemoor\nside blue\n";
    let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
    let mut game = Game::from_scenario(Scenario { map, assets: None, warnings });
    place(&mut game);
    let mut setup = Setup::solo(&game.map, Some(Side::Red), "passive");
    setup.set_players("blue=passive").unwrap();
    setup.combat.chance = 0;
    game.with_setup(setup)
}

/// The hexes a unit is shown on, frame by frame, until a battle opens.
fn shown_on_until_the_battle(s: &mut Session, unit: UnitId, mut t: u64) -> Vec<Hex> {
    let mut hexes = Vec::new();
    while s.battle().is_none() && t < 20_000 {
        t += 16;
        s.frame(t);
        for (units, hex) in going(s) {
            if units.contains(&unit) && hexes.last() != Some(&hex) {
                hexes.push(hex);
            }
        }
    }
    hexes
}

/// An attack that lost is shown going up to the battle by the way it took,
/// around the lake, not straight over it (the owner, 2026-12-09: "I think I
/// saw a boat move overland"; a lost attack was shown going a hex at a time
/// straight at the hex, over water and mountains alike).
#[test]
fn a_lost_attack_goes_up_by_the_way_it_took() {
    let mut levy = None;
    let mut s = session(lake(|g| {
        levy = Some(put(g, Side::Red, "levy", Hex::new(5, 15)));
        for _ in 0..3 {
            put(g, Side::Blue, "soldiers", Hex::new(5, 19));
        }
    }));
    let levy = levy.unwrap();
    click_hex(&mut s, Hex::new(5, 15));
    click_hex(&mut s, Hex::new(5, 19));
    assert!(s.screen.game.map.units().get(levy).is_none(), "it lost");
    let hexes = shown_on_until_the_battle(&mut s, levy, 1000);
    assert!(s.battle().is_some());
    assert!(hexes.len() > 4, "{hexes:?}");
    let map = &s.screen.game.map;
    assert!(hexes.iter().all(|h| map.tile(*h).unwrap().kind != TileType::Water), "never on the lake: {hexes:?}");
    assert_eq!(hexes.last().unwrap().distance(Hex::new(5, 19)), 1, "beside it");
}

/// Units that went and then died in what was shown at once (a march into
/// a battle it lost) are shown going (the owner, 2026-12-09: a stack that
/// lost "does not move on the map at all"; its move was dropped for its
/// units were gone).
#[test]
fn a_stack_that_went_and_then_lost_is_shown_going() {
    let mut levy = None;
    let mut s = session(game(Fog::Off, "passive", |g| {
        levy = Some(put(g, Side::Red, "levy", Hex::new(10, 10)));
        for _ in 0..3 {
            put(g, Side::Blue, "soldiers", Hex::new(10, 15));
        }
    }));
    let levy = levy.unwrap();
    // Both orders seen at once, as a turn's marches are.
    s.screen.game.apply(Order::Move { units: vec![levy], to: Hex::new(10, 14) }).unwrap();
    s.screen.game.apply(Order::Move { units: vec![levy], to: Hex::new(10, 15) }).unwrap();
    assert!(s.screen.game.map.units().get(levy).is_none(), "it lost");
    let hexes = shown_on_until_the_battle(&mut s, levy, 1000);
    assert_eq!(hexes.first(), Some(&Hex::new(10, 10)), "from where it was: {hexes:?}");
    assert_eq!(hexes.last(), Some(&Hex::new(10, 14)), "to beside the battle");
}

/// Attackers sent from several hexes each go their own way, all of them up
/// to the hex before the battle and in after it (the others went in after
/// the battle, the first stack alone going up to it; and each but the
/// first's way was one step straight from where it was).
#[test]
fn attackers_from_several_hexes_go_up_together_by_their_own_ways() {
    let (mut a, mut b) = (None, None);
    let bluemoor = Hex::new(5, 20);
    let mut game = game(Fog::Off, "passive", |g| {
        a = Some(put(g, Side::Red, "soldiers", Hex::new(5, 16)));
        b = Some(put(g, Side::Red, "soldiers", Hex::new(8, 19)));
        put(g, Side::Blue, "levy", bluemoor);
    });
    let (a, b) = (a.unwrap(), b.unwrap());
    game.watch(true);
    game.apply(Order::Move { units: vec![a, b], to: bluemoor }).unwrap();
    for (_, event) in game.take_happened() {
        if let Event::Moved { way, .. } = event {
            assert!(way.windows(2).all(|w| w[0].distance(w[1]) == 1), "a hex at a time: {way:?}");
        }
    }
    let mut s = session(self::game(Fog::Off, "passive", |g| {
        let a2 = put(g, Side::Red, "soldiers", Hex::new(5, 16));
        let b2 = put(g, Side::Red, "soldiers", Hex::new(8, 19));
        put(g, Side::Blue, "levy", bluemoor);
        assert_eq!((a2, b2), (a, b));
    }));
    s.screen.game.apply(Order::Move { units: vec![a, b], to: bluemoor }).unwrap();
    let mut t = 1000;
    let mut both = false;
    while s.battle().is_none() && t < 20_000 {
        t += 16;
        s.frame(t);
        let shown = going(&s);
        both |= [a, b].iter().all(|u| shown.iter().any(|(units, _)| units.contains(u)));
    }
    assert!(both, "both on their way at once");
    let shown = going(&s);
    for (unit, from) in [(a, Hex::new(5, 16)), (b, Hex::new(8, 19))] {
        let at = shown.iter().find(|(units, _)| units.contains(&unit)).map(|(_, hex)| *hex);
        assert!(at.is_some_and(|h| h != from && h.distance(bluemoor) == 1), "{unit:?} beside it: {shown:?}");
    }
}

/// What the menu bar and the sidebar say of a battle the computer fights
/// against the person waits for it to be shown, as the map does (the
/// owner, 2026-12-09: they gave away its outcome while the stack was
/// still going up to it): the taxes and the upkeep, the cities held, the
/// city in the sidebar, the army.
#[test]
fn the_treasury_and_the_sidebar_keep_a_battles_outcome_until_it_is_shown() {
    let mut s = session(game(Fog::Off, "simple", |g| {
        for _ in 0..3 {
            put(g, Side::Blue, "soldiers", Hex::new(5, 9));
        }
    }));
    let says = |s: &Session, name: &str| s.screen.ui.text(common::widget(s, name)).unwrap_or("").to_string();
    let told = |s: &Session| {
        let bar = ["gold", "gold_in", "gold_out", "cities_held"].map(|name| says(s, name));
        (bar, s.hex_title().to_string(), s.orders_rows().to_vec())
    };
    click_hex(&mut s, REDHOLD);
    let before = told(&s);
    s.end_turn();
    let mut t = 0;
    while s.battle().is_none() && t < 60_000 {
        t += 50;
        s.frame(t);
    }
    assert!(s.battle().is_some(), "the battle's window opened");
    assert_eq!(s.screen.game.map.city_at(REDHOLD).map(|c| c.side), Some(Side::Blue), "taken in the game");
    assert_eq!(told(&s), before, "as before it, while it is played out");
    while s.battle().is_some_and(|b| !b.done()) && t < 120_000 {
        t += 50;
        s.frame(t);
    }
    assert_eq!(told(&s), before, "until its window is closed");
    assert!(common::press(&mut s, turbo_ferret::SpecialKey::Enter));
    s.pump();
    for _ in 0..40 {
        t += 50;
        s.frame(t);
    }
    let after = told(&s);
    assert_ne!(after.0[1..], before.0[1..], "then lost: {after:?}");
    assert_ne!((&after.1, &after.2), (&before.1, &before.2));
}

/// Attackers who fall in a battle their side wins go up to it with the
/// others, and only the others step in (the owner, 2026-12-09: "Dead units
/// seem to get left behind but are in the fight. It looks weird and is a
/// clue to the battle before it resolves").
#[test]
fn attackers_who_fall_in_a_battle_won_go_up_to_it_with_the_others() {
    let bluemoor = Hex::new(5, 20);
    let from = Hex::new(5, 15);
    // (A seed by which red wins and loses some: the battle has chance.)
    let made = (0..200).find_map(|seed| {
        let mut red = Vec::new();
        let mut game = game(Fog::Off, "passive", |g| {
            red = (0..4).map(|_| put(g, Side::Red, "levy", from)).collect();
            for _ in 0..2 {
                put(g, Side::Blue, "levy", bluemoor);
            }
        });
        let mut setup = game.setup().clone();
        (setup.seed, setup.combat.chance) = (seed, 5);
        game = game.with_setup(setup);
        let mut probe = game.clone();
        probe.apply(Order::Move { units: red.clone(), to: bluemoor }).ok()?;
        let fell: Vec<UnitId> = red.iter().copied().filter(|id| probe.map.units().get(*id).is_none()).collect();
        let won = probe.map.city_at(bluemoor).is_some_and(|c| c.side == Side::Red);
        (won && !fell.is_empty()).then_some((game, red, fell))
    });
    let (game, red, fell) = made.expect("a seed where red wins and some fall");
    let mut s = session(game);
    s.screen.game.apply(Order::Move { units: red.clone(), to: bluemoor }).unwrap();
    let mut t = 1000;
    let mut seen_going = Vec::new();
    while s.battle().is_none() && t < 20_000 {
        t += 16;
        s.frame(t);
        for (units, hex) in going(&s) {
            seen_going.extend(fell.iter().filter(|id| units.contains(id)).map(|id| (*id, hex)));
        }
    }
    assert!(s.battle().is_some(), "the battle");
    for id in &fell {
        let hexes: Vec<Hex> = seen_going.iter().filter(|(u, _)| u == id).map(|(_, h)| *h).collect();
        assert!(hexes.contains(&from) && hexes.last().is_some_and(|h| h.distance(bluemoor) == 1), "{id:?}: {hexes:?}");
    }
    // Waiting beside it, all four, while it is fought.
    let beside: Vec<UnitId> = going(&s).into_iter().flat_map(|(units, _)| units).collect();
    assert!(red.iter().all(|id| beside.contains(id)), "{beside:?}");
}

/// An empty city another side takes is shown as a battle its holder lost
/// (the owner, 2026-12-09: "If someone takes an empty city it should still
/// show with an X and act like a loosing battle"): the stack goes up
/// beside it, its hex flashes, the city still its holder's, and the
/// minimap marks it with a battle's cross.
#[test]
fn an_empty_city_taken_is_shown_as_a_battle_its_holder_lost() {
    let redfar = Hex::new(25, 25);
    let mut s = session(game(Fog::Off, "simple", |g| {
        put(g, Side::Blue, "soldiers", Hex::new(25, 21));
    }));
    assert!(s.screen.game.map.units_at(redfar).is_empty(), "empty");
    s.end_turn();
    let mut t = 0;
    let mut flashed = None;
    while flashed.is_none() && t < 60_000 {
        t += 50;
        s.frame(t);
        flashed = Scene::flash(&s).filter(|(hex, _)| *hex == redfar).map(|_| going(&s));
    }
    let shown = flashed.expect("its hex flashes");
    assert_eq!(s.screen.game.map.city_at(redfar).map(|c| c.side), Some(Side::Blue), "taken in the game");
    assert!(shown.iter().any(|(_, h)| h.distance(redfar) == 1), "the stack waits beside it: {shown:?}");
    assert_eq!(s.shown_map().and_then(|m| m.city_at(redfar)).map(|c| c.side), Some(Side::Red), "red's until then");
    assert!(Scene::battles(&s).iter().any(|(h, _)| *h == redfar), "a cross on the minimap");
    // Then in, blue's turn over: on red's, the cross is still there (the
    // owner, 2026-12-09: "I left a city empty and an enemy unit took it
    // but if I was not paying attention I might miss it ... did not show
    // an X on the minimap on my turn").
    while (s.screen.game.player() != Side::Red || s.shown_map().is_some()) && t < 60_000 {
        t += 50;
        s.frame(t);
    }
    assert_eq!(s.screen.game.player(), Side::Red, "red's turn again");
    assert!(Scene::battles(&s).iter().any(|(h, _)| *h == redfar), "the cross, on red's turn");
}

/// With moves not shown, a city of the person's taken empty is marked on
/// the minimap as well, on their turn.
#[test]
fn an_empty_city_taken_is_marked_with_moves_not_shown() {
    let redfar = Hex::new(25, 25);
    let game = game(Fog::Off, "simple", |g| {
        put(g, Side::Blue, "soldiers", Hex::new(25, 21));
    });
    let options = Options { show_moves: false, ..Options::manual() };
    let mut s = Session::with_options(&assets(), Size::new(1024, 768), 96, game, options).unwrap();
    s.end_turn();
    let mut t = 0;
    while s.screen.game.player() != Side::Red && t < 60_000 {
        t += 50;
        s.frame(t);
    }
    assert_eq!(s.screen.game.map.city_at(redfar).map(|c| c.side), Some(Side::Blue), "taken");
    assert!(Scene::battles(&s).iter().any(|(h, _)| *h == redfar), "the cross, on red's turn");
}

/// Blue's orders, given in its turn before the screen sees them: what
/// happened in them is shown as the computer's turn.
fn blues_turn(s: &mut Session, orders: &[Order]) {
    s.end_turn();
    assert_eq!(s.screen.game.player(), Side::Blue);
    for order in orders {
        s.screen.game.apply(order.clone()).unwrap();
    }
}

/// While an empty city taken flashes, the map drawn is the one from before
/// the battle after it, not the game's, which has that battle's outcome
/// (the review, 2026-12-09); the minimap's cross for it comes when it
/// flashes, not while the stack is still on its way.
#[test]
fn an_empty_city_taken_before_a_battle_keeps_the_battles_outcome_hidden() {
    let redfar = Hex::new(25, 25);
    let (mut takers, mut blue, mut levy) = (Vec::new(), Vec::new(), None);
    let mut s = session(game(Fog::Off, "passive", |g| {
        takers = vec![put(g, Side::Blue, "soldiers", Hex::new(25, 21))];
        blue = (0..3).map(|_| put(g, Side::Blue, "soldiers", Hex::new(12, 10))).collect();
        levy = Some(put(g, Side::Red, "levy", Hex::new(12, 12)));
    }));
    let levy = levy.unwrap();
    blues_turn(
        &mut s,
        &[Order::Move { units: takers.clone(), to: redfar }, Order::Move { units: blue.clone(), to: Hex::new(12, 12) }],
    );
    assert!(s.screen.game.map.units().get(levy).is_none(), "the levy fell");
    let mut t = 0;
    let mut crossed_early = false;
    let mut flashed = false;
    while !flashed && t < 20_000 {
        t += 16;
        s.frame(t);
        flashed = Scene::flash(&s).is_some_and(|(hex, _)| hex == redfar);
        crossed_early |= !flashed && Scene::battles(&s).iter().any(|(h, _)| *h == redfar);
    }
    assert!(flashed, "Redfar flashes");
    assert!(!crossed_early, "no cross before it flashes");
    assert!(Scene::battles(&s).iter().any(|(h, _)| *h == redfar), "a cross once it does");
    assert!(s.shown_map().is_some_and(|m| m.units().get(levy).is_some()), "the levy still there");
}

/// The stack that took an empty city and went on is shown going up to it,
/// the flash, then in and on (the review, 2026-12-09: who took it was
/// looked for in the city, and the flash came before it set off).
#[test]
fn a_stack_that_took_an_empty_city_and_went_on_goes_up_to_it_first() {
    let redfar = Hex::new(25, 25);
    let from = Hex::new(25, 22);
    let mut takers = Vec::new();
    let mut s = session(game(Fog::Off, "passive", |g| {
        takers = vec![put(g, Side::Blue, "levy", from)];
    }));
    blues_turn(
        &mut s,
        &[
            Order::Move { units: takers.clone(), to: redfar },
            Order::Move { units: takers.clone(), to: Hex::new(25, 28) },
        ],
    );
    let mut t = 0;
    let mut flashed = None;
    while flashed.is_none() && t < 20_000 {
        t += 16;
        s.frame(t);
        flashed = Scene::flash(&s).filter(|(hex, _)| *hex == redfar).map(|_| going(&s));
    }
    let shown = flashed.expect("Redfar flashes");
    let at = shown.iter().find(|(units, _)| units.contains(&takers[0])).map(|(_, hex)| *hex);
    assert!(at.is_some_and(|h| h != from && h.distance(redfar) == 1), "beside it: {shown:?}");
}

/// Who moves is shown by two options, apart (the owner, 2026-12-09: "Not
/// watching the computers move should be seperate from not animating your
/// moves ... by default they should see it even if they turn off watching
/// the other players"): the person's own stacks going, and the others'.
/// Both on at first.
#[test]
fn ones_own_moves_and_the_others_are_shown_by_options_apart() {
    assert!(Options::default().show_own_moves && Options::default().show_moves, "both at first");
    // Red's soldiers go; then blue's take Redfar.
    let play = |options: Options| {
        let (mut red, mut blue) = (None, None);
        let game = game(Fog::Off, "simple", |g| {
            red = Some(put(g, Side::Red, "soldiers", Hex::new(10, 10)));
            blue = Some(put(g, Side::Blue, "soldiers", Hex::new(25, 21)));
        });
        let (red, blue) = (red.unwrap(), blue.unwrap());
        let mut s = Session::with_options(&assets(), Size::new(1024, 768), 96, game, options).unwrap();
        click_hex(&mut s, Hex::new(10, 10));
        click_hex(&mut s, Hex::new(10, 13));
        assert_eq!(s.screen.game.map.units().get(red).map(|u| u.pos()), Some(Hex::new(10, 13)));
        let own = going(&s).iter().any(|(units, _)| units.contains(&red));
        s.end_turn();
        let (mut t, mut theirs) = (0, false);
        while s.screen.game.player() != Side::Red && t < 60_000 {
            t += 50;
            s.frame(t);
            theirs |= going(&s).iter().any(|(units, _)| units.contains(&blue));
        }
        assert_eq!(s.screen.game.map.city_at(Hex::new(25, 25)).map(|c| c.side), Some(Side::Blue), "blue went");
        (own, theirs)
    };
    let both = Options::default();
    assert_eq!(play(both), (true, true));
    assert_eq!(play(Options { show_moves: false, ..both }), (true, false), "the others not watched");
    assert_eq!(play(Options { show_own_moves: false, ..both }), (false, true), "one's own not shown");
}
