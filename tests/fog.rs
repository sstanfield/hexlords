//! What a side sees: with fog of war (set with the game), what is near its
//! units and cities, the rest dimmed, with no units and no holders shown;
//! and, fog or not, of the other sides' stacks and cities only what shows
//! from outside (a banner and how many, a city's walls and garrison), never
//! what is in them or what they build.

use crate::common;

use common::{assets, choose, click, pixel_of};
use hexlords::agents;
use hexlords::game::{CITY_SIGHT, Game, UNIT_SIGHT, UNSEEN};
use hexlords::info;
use hexlords::options_window::Options;
use hexlords::orders::{Event, Order};
use hexlords::screen::Scene;
use hexlords::session::{ALL_CITIES_ID, MENU_CITIES_ID, Session};
use hexlords::setup::{Controller, Fog, Setup};
use hexlords::showing::WAY_MS;
use hexlords::state::scenario::{self, Scenario};
use hexlords::state::{Hex, Sends, Side, TileType, UnitId};
use turbo_ferret::Size;

const REDHOLD: Hex = Hex::new(5, 5);
const BLUEMOOR: Hex = Hex::new(5, 25);
const SCOUT: Hex = Hex::new(15, 15);

/// 30 x 30 grass: red's Redhold with soldiers, blue's Bluemoor with two
/// soldiers, far apart, and a red scout in the middle.
fn game(fog: Fog, red: Controller) -> Game {
    let mut rows = vec!["g".repeat(30); 30];
    rows[5] = format!("{}c{}c{}", "g".repeat(5), "g".repeat(19), "g".repeat(4));
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit soldiers\nname Soldiers\nstrength 3\nmoves 12\nprice 5\nenter grass 2, city 1\n";
    let cities = "city 5 5\nname Redhold\nside red\nincome 12\nproduce soldiers 1\ngarrison soldiers\n\
                  city 5 25\nname Bluemoor\nside blue\nincome 9\nproduce soldiers 1\ngarrison soldiers 2\n";
    let (mut map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
    let kind = map.units().kind_named("soldiers").unwrap();
    let scout = map.new_unit_of(Side::Red, kind).unwrap();
    map.place_unit(scout, SCOUT).unwrap();
    let game = Game::from_scenario(Scenario { map, assets: None, warnings });
    let mut setup = Setup::solo(&game.map, Some(Side::Red), "passive");
    setup.set_players(&format!("red={}", if red == Controller::Person { "person" } else { "passive" })).unwrap();
    setup.fog = fog;
    game.with_setup(setup)
}

#[test]
fn a_side_sees_near_its_units_and_cities() {
    assert_eq!((UNIT_SIGHT, CITY_SIGHT), (2, 3));
    let foggy = game(Fog::On, Controller::Person);
    let sight = foggy.sight(Side::Red);
    let far =
        |from: Hex, d: u32| (0..30).flat_map(|r| (0..30).map(move |c| Hex::new(r, c))).find(|h| from.distance(*h) == d);
    // Two hexes from a unit, three from a city.
    assert!(sight.sees(SCOUT) && sight.sees(far(SCOUT, 2).unwrap()));
    assert!(!sight.sees(Hex::new(15, 19)));
    assert!(sight.sees(Hex::new(5, 8)) && !sight.sees(Hex::new(5, 9)));
    assert!(!sight.sees(BLUEMOOR));
    // Blue sees its own, and not red's.
    let blue = foggy.sight(Side::Blue);
    assert!(blue.sees(BLUEMOOR) && !blue.sees(REDHOLD) && !blue.sees(SCOUT));
    // No fog: all of it.
    let clear = game(Fog::Off, Controller::Person);
    assert!(clear.sight(Side::Red).sees(BLUEMOOR));
}

fn session(game: Game) -> Session {
    common::with_game(&assets(), Size::new(1024, 768), 96, game).expect("the session starts")
}

fn look(s: &mut Session, hex: Hex) {
    s.screen.view.center_on(hex);
    let p = pixel_of(s, hex);
    click(s, p);
}

#[test]
fn in_the_fog_the_panels_tell_no_more_than_is_seen() {
    let mut s = session(game(Fog::On, Controller::Person));
    assert_eq!(Scene::viewer(&s), Some(Side::Red));
    assert!(s.sight().sees(SCOUT) && !s.sight().sees(BLUEMOOR));
    // Blue's city, in the fog: where it is, its walls and taxes, and who
    // held it at the start (blue's capital); not who is in it, what it
    // builds.
    look(&mut s, BLUEMOOR);
    assert_eq!(s.hex_title(), "Row 5, column 25: city (Bluemoor), not seen");
    assert_eq!(s.city(), ["Bluemoor", "Not seen", "Held by blue at the start", "Walls 0, taxes 9"]);
    assert!(s.stack().is_empty());
    // Red's own: all of it, in the sidebar (briefly: its production is O's).
    look(&mut s, REDHOLD);
    assert_eq!(s.city()[..2], ["Redhold", "Held by red"]);
    assert_eq!(s.stack().len(), 1);
}

#[test]
fn the_other_sides_stacks_show_how_many_and_no_more() {
    let mut game = game(Fog::Off, Controller::Person);
    // Blue's two soldiers come out to the field, in sight.
    let blue = game.map.units_at(BLUEMOOR).to_vec();
    for id in &blue {
        game.map.move_unit(*id, Hex::new(15, 17)).unwrap();
    }
    let mut s = session(game);
    look(&mut s, Hex::new(15, 17));
    assert_eq!(s.hex_title(), "Row 15, column 17: grass, 2 units (blue)");
    assert!(s.stack().is_empty(), "no slots for blue's units: what they are is not shown");
    // Its city: from outside, the garrison's size, not what it builds.
    look(&mut s, BLUEMOOR);
    assert_eq!(s.city(), ["Bluemoor", "Held by blue", "Walls 0, taxes 9", "No garrison"]);
}

#[test]
fn with_nobody_at_the_screen_all_is_seen() {
    let s = session(game(Fog::On, Controller::Computer("passive".to_string())));
    assert_eq!(s.seer(), Side::Grey);
    assert_eq!(Scene::viewer(&s), None);
    assert!(s.sight().sees(BLUEMOOR));
}

/// A road through water: red's Redhold at its west end, Bluemoor at its
/// east, red's soldiers in Redhold; blue's in the middle of it, out of
/// sight, if `ambush`.
fn road(ambush: bool) -> Game {
    let mut rows = vec!["w".repeat(30); 30];
    rows[5] = format!("{}c{}c{}", "g".repeat(5), "g".repeat(18), "g".repeat(5));
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit soldiers\nname Soldiers\nstrength 3\nmoves 20\nenter grass 2, city 1\n";
    let cities = "city 5 5\nname Redhold\nside red\ngarrison soldiers 2\ncity 5 24\nname Bluemoor\nside blue\n";
    let (mut map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
    if ambush {
        let kind = map.units().kind_named("soldiers").unwrap();
        let blue = map.new_unit_of(Side::Blue, kind).unwrap();
        map.place_unit(blue, Hex::new(5, 10)).unwrap();
    }
    let game = Game::from_scenario(Scenario { map, assets: None, warnings });
    let mut setup = Setup::solo(&game.map, Some(Side::Red), "passive");
    setup.fog = Fog::On;
    game.with_setup(setup)
}

#[test]
fn an_order_into_the_fog_goes_and_meets_what_it_meets() {
    let mut s = session(road(true));
    look(&mut s, REDHOLD);
    let beyond = Hex::new(5, 12);
    assert!(!s.sight().sees(Hex::new(5, 10)));
    // The reach marked goes on past the unseen soldier, as if nobody were
    // there; and so does the order.
    assert!(s.screen.game.can_move_to(beyond) && Scene::marked(&s, beyond));
    look(&mut s, beyond);
    // It met blue on the way: a battle there, unlooked for; nobody got to
    // (5, 12).
    let surprise = s
        .screen
        .game
        .history()
        .iter()
        .any(|r| matches!(r.event, Event::Surprise { side: Side::Red, at } if at == Hex::new(5, 10)));
    let battle =
        s.screen.game.history().iter().any(|r| matches!(r.event, Event::Battle { at, .. } if at == Hex::new(5, 10)));
    assert!(surprise && battle, "{:?}", s.screen.game.history());
    assert!(s.screen.game.map.units_at(beyond).is_empty());
    // The log says so.
    let log = info::log(&s.screen.game, Side::Red, 0);
    let lines: Vec<&String> = log.iter().flat_map(|(_, entries)| entries).flat_map(|e| &e.lines).collect();
    assert!(lines.iter().any(|l| l.contains("ran into others they had not seen")), "{lines:?}");
}

/// The owner's word, 2026-11-22: "you should only see what the unit can
/// see at the time and leave ghosts vs leave a lingering visibility trail
/// ... you can do the same in both modes (turn or round)". (Until then
/// what a unit saw on its way stayed seen till its turn ended.)
#[test]
fn a_unit_sees_what_is_in_its_sight_now_and_remembers_the_stacks_it_passed() {
    let mut game = game(Fog::On, Controller::Person);
    let scout = game.map.units_at(SCOUT)[0];
    let end = Hex::new(15, 20);
    // Its way (the same in a copy); blue's soldiers stand beside the
    // middle of it, out of sight of both its ends.
    let way = way_of(&game.clone().apply(Order::Move { units: vec![scout], to: end }).unwrap(), scout);
    assert_eq!(way.len(), 6, "{way:?}");
    let hidden = |n: &Hex| !way.contains(n) && n.distance(end) > UNIT_SIGHT && n.distance(SCOUT) > UNIT_SIGHT;
    let off = game.map.neighbours(way[2]).chain(game.map.neighbours(way[3])).find(hidden).unwrap();
    let kind = game.map.units().kind_named("soldiers").unwrap();
    let blue = game.map.new_unit_of(Side::Blue, kind).unwrap();
    game.map.place_unit(blue, off).unwrap();
    game.apply(Order::Move { units: vec![scout], to: end }).unwrap();
    // What it sees is what is near it now: not where it set off from, nor
    // the hexes it passed, nor the soldiers beside them.
    let sight = game.sight(Side::Red);
    assert!(sight.sees(end) && sight.sees(way[4]));
    assert!(!sight.sees(SCOUT) && !sight.sees(way[1]) && !sight.sees(off), "what it passed is seen no longer");
    // It remembers the soldiers where it saw them.
    let ghost = game.ghost_at(Side::Red, off).expect("the stack it passed is remembered");
    assert_eq!((ghost.side, ghost.count), (Side::Blue, 1));
    // And a move that showed them cannot be taken back.
    assert!(!game.can_undo());
}

#[test]
fn a_stack_seen_is_remembered_where_it_was_seen_last() {
    let mut game = road(false);
    let kind = game.map.units().kind_named("soldiers").unwrap();
    let blue = game.map.new_unit_of(Side::Blue, kind).unwrap();
    game.map.place_unit(blue, Hex::new(5, 7)).unwrap();
    // Red sees it (two hexes from its city); something is done, and it is
    // noted.
    game.apply(Order::EndTurn).unwrap();
    assert!(
        game.sight(Side::Red).sees(Hex::new(5, 7)) && game.ghost_at(Side::Red, Hex::new(5, 7)).is_some(),
        "noted as it is"
    );
    // Blue goes off east, into the fog: red remembers it where it went out
    // of sight.
    game.apply(Order::Move { units: vec![blue], to: Hex::new(5, 16) }).unwrap();
    let ghost = *game.ghost_at(Side::Red, Hex::new(5, 9)).expect("where it went into the fog");
    assert_eq!((ghost.side, ghost.count), (Side::Blue, 1));
    assert!(!game.sight(Side::Red).sees(ghost.at));
    game.apply(Order::EndTurn).unwrap();
    // Red goes to look: the hex in sight, empty, it is forgotten.
    let red = game.map.units_at(REDHOLD)[0];
    game.apply(Order::Move { units: vec![red], to: Hex::new(5, 8) }).unwrap();
    assert!(game.ghost_at(Side::Red, Hex::new(5, 9)).is_none());
    // The view of each side has its own memory only.
    let kind = game.map.units().kind_named("soldiers").unwrap();
    let other = game.map.new_unit_of(Side::Blue, kind).unwrap();
    game.map.place_unit(other, Hex::new(5, 9)).unwrap();
    game.apply(Order::EndTurn).unwrap();
    assert!(!game.ghosts(Side::Blue).is_empty() || !game.ghosts(Side::Red).is_empty());
    assert!(game.view_for(Side::Blue).ghosts(Side::Red).is_empty());
}

#[test]
fn what_was_seen_cannot_be_unseen_by_an_undo() {
    // A move that shows nothing new can be taken back.
    let mut game = road(false);
    let id = game.map.units_at(REDHOLD)[0];
    game.apply(Order::Move { units: vec![id], to: Hex::new(5, 8) }).unwrap();
    assert!(game.can_undo());
    game.apply(Order::Undo).unwrap();
    // One that shows another side's unit cannot.
    let kind = game.map.units().kind_named("soldiers").unwrap();
    let blue = game.map.new_unit_of(Side::Blue, kind).unwrap();
    game.map.place_unit(blue, Hex::new(5, 14)).unwrap();
    game.apply(Order::Move { units: vec![id], to: Hex::new(5, 12) }).unwrap();
    assert!(game.sight(Side::Red).sees(Hex::new(5, 14)));
    assert!(!game.can_undo());
}

#[test]
fn a_march_into_the_fog_meets_what_is_there() {
    // Sent far east with a standing order, the soldiers walk into blue's
    // unseen on the road: a battle, not a stop.
    let mut game = road(true);
    let id = game.map.units_at(REDHOLD)[0];
    let events = game.apply(Order::GoTo { units: vec![id], to: Hex::new(5, 20), via: Vec::new() }).unwrap();
    assert!(events.iter().any(|e| matches!(e, Event::Surprise { .. })), "{events:?}");
    assert!(!events.iter().any(|e| matches!(e, Event::Stalled { .. })));
}

#[test]
fn the_computer_knows_what_a_person_in_its_place_would() {
    let mut game = game(Fog::On, Controller::Person);
    let bluemoor = game.map.city_at(BLUEMOOR).unwrap().id;
    game.apply(hexlords::orders::Order::EndTurn).unwrap();
    assert_eq!(game.player(), Side::Blue);
    game.apply(hexlords::orders::Order::Build { city: bluemoor, what: Some(0) }).unwrap();
    game.apply(hexlords::orders::Order::EndTurn).unwrap();
    // Red's view: its own all there; blue's soldiers in their city out of
    // sight; who holds it, as at the start (its capital, known to all); what
    // blue builds, blue's gold: not told.
    let view = game.view_for(Side::Red);
    assert_eq!(view.map.units().of_side(Side::Red).count(), game.map.units().of_side(Side::Red).count());
    assert_eq!(view.map.units().of_side(Side::Blue).count(), 0);
    let city = view.map.city_at(BLUEMOOR).unwrap();
    assert_eq!((city.side, city.building), (Side::Blue, None));
    assert_eq!(view.gold(Side::Blue), 0);
    assert_eq!(view.gold(Side::Red), game.gold(Side::Red));
    assert!(view.history().is_empty());
    // A blue unit in sight is in it.
    let kind = game.map.units().kind_named("soldiers").unwrap();
    let near = game.map.new_unit_of(Side::Blue, kind).unwrap();
    game.map.place_unit(near, Hex::new(15, 16)).unwrap();
    let view = game.view_for(Side::Red);
    assert_eq!(view.map.units().of_side(Side::Blue).map(|u| u.id()).collect::<Vec<_>>(), [near]);
    // Without fog, every unit is in it; what nobody is told is not, fog or no
    // fog (what the others build, their gold).
    let mut clear = self::game(Fog::Off, Controller::Person);
    clear.apply(hexlords::orders::Order::EndTurn).unwrap();
    let bluemoor = clear.map.city_at(BLUEMOOR).unwrap().id;
    clear.apply(hexlords::orders::Order::Build { city: bluemoor, what: Some(0) }).unwrap();
    let view = clear.view_for(Side::Red);
    assert_eq!(view.map.units().iter().count(), clear.map.units().iter().count());
    let city = view.map.city_at(BLUEMOOR).unwrap();
    assert_eq!((city.side, city.building, city.units.len()), (Side::Blue, None, 0));
    assert_eq!(view.gold(Side::Blue), 0);
}

// What is remembered of a city.

#[test]
fn a_city_is_remembered_as_it_was_seen_last() {
    let mut game = game(Fog::On, Controller::Person);
    let scout = game.map.units_at(SCOUT)[0];
    let redhold = game.map.city_at(REDHOLD).unwrap().id;
    let bluemoor = game.map.city_at(BLUEMOOR).unwrap().id;
    // The scout looks at Bluemoor: blue's.
    game.map.move_unit(scout, Hex::new(5, 23)).unwrap();
    game.apply(Order::Build { city: redhold, what: None }).unwrap();
    assert_eq!(game.sight(Side::Red).held(BLUEMOOR), Some((Side::Blue, 1)));
    // It goes; green takes Bluemoor out of red's sight.
    game.map.move_unit(scout, SCOUT).unwrap();
    game.map.city_mut(bluemoor).unwrap().side = Side::Green;
    game.apply(Order::Build { city: redhold, what: None }).unwrap();
    let sight = game.sight(Side::Red);
    let city = game.map.cities().get(bluemoor).unwrap();
    assert!(!sight.sees(BLUEMOOR));
    assert_eq!(sight.holder(city), Side::Blue, "as it was seen");
    let known = info::Known::of(city, Side::Red, &sight);
    let walls = game.map.cities().get(bluemoor).unwrap().walls;
    assert_eq!(known, info::Known::Fog(Some((Side::Blue, 1)), Some(walls)), "and its walls, as seen");
    assert_eq!(info::city_lines_for(&game.map, city, 10, known)[1..3], ["Not seen since round 1", "Held by blue then"]);
    assert_eq!(game.view_for(Side::Red).map.city_at(BLUEMOOR).map(|c| c.side), Some(Side::Blue));
    // Red's own city taken out of its sight: it is told who took it.
    for id in game.map.units_at(REDHOLD).to_vec() {
        game.map.kill_unit(id);
    }
    game.map.city_mut(redhold).unwrap().side = Side::Green;
    game.apply(Order::Move { units: vec![scout], to: Hex::new(15, 16) }).unwrap();
    let sight = game.sight(Side::Red);
    assert!(!sight.sees(REDHOLD));
    assert_eq!(sight.holder(game.map.cities().get(redhold).unwrap()), Side::Green);
}

/// With fog of war, each side knows the others' capitals, and who holds
/// them, as they were at the start: a map of the land tells it (the
/// owner's word, 2026-11-29). Who takes one later out of its sight, it is
/// not told. With total fog, it knows nothing of land it has not seen.
#[test]
fn the_others_capitals_are_known_as_they_were_at_the_start() {
    let mut game = game(Fog::On, Controller::Person);
    let redhold = game.map.city_at(REDHOLD).unwrap().id;
    let bluemoor = game.map.city_at(BLUEMOOR).unwrap().id;
    assert_eq!(game.capital_city(Side::Blue), Some(bluemoor));
    let sight = game.sight(Side::Red);
    assert!(!sight.sees(BLUEMOOR));
    assert_eq!(sight.held(BLUEMOOR), Some((Side::Blue, 0)), "known, not seen");
    assert_eq!(sight.holder(game.map.cities().get(bluemoor).unwrap()), Side::Blue);
    assert_eq!(game.view_for(Side::Red).map.city_at(BLUEMOOR).map(|c| c.side), Some(Side::Blue));
    // Blue knows red's.
    assert_eq!(game.sight(Side::Blue).held(REDHOLD), Some((Side::Red, 0)));
    // Green takes Bluemoor out of red's sight: still blue's, to red.
    game.map.city_mut(bluemoor).unwrap().side = Side::Green;
    game.apply(Order::Build { city: redhold, what: None }).unwrap();
    assert_eq!(game.sight(Side::Red).holder(game.map.cities().get(bluemoor).unwrap()), Side::Blue);
    // Total fog: nothing of it.
    let total = self::game(Fog::Total, Controller::Person);
    let city = total.map.cities().get(bluemoor).unwrap();
    assert_eq!((total.sight(Side::Red).held(BLUEMOOR), total.sight(Side::Red).holder(city)), (None, Side::Grey));
}

// Total fog of war: land never seen is black.

#[test]
fn land_never_seen_is_not_known_and_once_seen_stays_known() {
    let mut game = game(Fog::Total, Controller::Person);
    let sight = game.sight(Side::Red);
    assert!(sight.knows(REDHOLD) && sight.knows(Hex::new(5, 8)) && sight.knows(SCOUT));
    assert!(!sight.knows(BLUEMOOR) && !sight.knows(Hex::new(15, 18)));
    assert!(sight.frontier(&game.map).contains(&Hex::new(15, 17)));
    // Fog of war of the other kind knows the whole map.
    assert!(game_knows_all(Fog::On));
    // The scout goes east and back: what it saw stays known, dimmed.
    let scout = game.map.units_at(SCOUT)[0];
    game.apply(Order::Move { units: vec![scout], to: Hex::new(15, 17) }).unwrap();
    game.apply(Order::Move { units: vec![scout], to: SCOUT }).unwrap();
    game.apply(Order::EndTurn).unwrap();
    while game.player() != Side::Red {
        game.apply(Order::EndTurn).unwrap();
    }
    let sight = game.sight(Side::Red);
    assert!(sight.knows(Hex::new(15, 19)) && !sight.sees(Hex::new(15, 19)));
    assert!(!sight.knows(Hex::new(15, 20)));
}

fn game_knows_all(fog: Fog) -> bool {
    let game = game(fog, Controller::Person);
    let sight = game.sight(Side::Red);
    sight.knows(BLUEMOOR) && sight.known_count().is_none() && sight.frontier(&game.map).is_empty()
}

#[test]
fn no_order_goes_into_land_never_seen_nor_through_it() {
    let mut game = game(Fog::Total, Controller::Person);
    let scout = game.map.units_at(SCOUT)[0];
    // Three hexes east: in reach over the grass, but never seen.
    let beyond = Hex::new(15, 18);
    assert!(!game.sight(Side::Red).knows(beyond));
    assert_eq!(game.apply(Order::Move { units: vec![scout], to: beyond }), Err(UNSEEN.to_string()));
    assert_eq!(game.apply(Order::Toward { units: vec![scout], to: BLUEMOOR }), Err(UNSEEN.to_string()));
    assert_eq!(game.apply(Order::GoTo { units: vec![scout], to: BLUEMOOR, via: Vec::new() }), Err(UNSEEN.to_string()));
    let redhold = game.map.city_at(REDHOLD).unwrap().id;
    assert_eq!(game.apply(Order::Rally { city: redhold, to: Sends::Route(vec![beyond]) }), Err(UNSEEN.to_string()));
    // Known land the way to which is not known: no way there.
    let why = game.apply(Order::GoTo { units: vec![scout], to: Hex::new(5, 7), via: Vec::new() }).unwrap_err();
    assert!(why.contains("cannot get there"), "{why}");
    // Selected, it can go to the edge of what is known, and no farther.
    assert!(game.select_unit(scout));
    assert!(game.can_move_to(Hex::new(15, 17)) && !game.can_move_to(beyond));
}

#[test]
fn a_move_that_showed_land_never_seen_cannot_be_undone() {
    for (fog, undone) in [(Fog::On, true), (Fog::Total, false)] {
        let mut game = game(fog, Controller::Person);
        let scout = game.map.units_at(SCOUT)[0];
        // A step east shows land three hexes east of where it stood.
        game.apply(Order::Move { units: vec![scout], to: Hex::new(15, 16) }).unwrap();
        assert_eq!(game.can_undo(), undone, "{fog:?}");
        // The step back shows nothing new.
        game.apply(Order::Move { units: vec![scout], to: SCOUT }).unwrap();
        assert!(game.can_undo(), "{fog:?}");
    }
}

#[test]
fn the_computer_is_told_nothing_of_land_never_seen() {
    let game = game(Fog::Total, Controller::Person);
    let view = game.view_for(Side::Red);
    let bluemoor = view.map.city_at(BLUEMOOR).unwrap();
    assert_eq!((bluemoor.side, bluemoor.name.as_str(), bluemoor.income, bluemoor.walls), (Side::Grey, "", 0, 0));
    assert_eq!(view.map.tile(BLUEMOOR).map(|t| t.kind), Some(TileType::Grass));
    assert!(!view.sight(Side::Red).knows(BLUEMOOR) && view.sight(Side::Red).knows(REDHOLD));
    let text = agents::describe(&view, Side::Red);
    assert!(text.lines().any(|l| l == "fog total"), "{text}");
    assert!(!text.contains("Bluemoor") && text.contains("name Redhold"), "{text}");
    let bluemoor_row = text.lines().nth(6 + usize::from(BLUEMOOR.row)).unwrap();
    assert_eq!(bluemoor_row.chars().nth(usize::from(BLUEMOOR.col)), Some('?'));
    assert_eq!(bluemoor_row.chars().nth(5), Some('g'));
}

#[test]
fn on_the_screen_land_never_seen_says_nothing() {
    let mut s = session(game(Fog::Total, Controller::Person));
    look(&mut s, BLUEMOOR);
    assert_eq!(s.hex_title(), "Row 5, column 25: never seen");
    assert!(s.city().is_empty(), "no city panel: it is not known to be there");
    choose(&mut s, MENU_CITIES_ID, ALL_CITIES_ID);
    assert_eq!(s.city_list().map(|l| l.rows().len()), Some(1), "Redhold only");
}

/// The review, 2026-11-28: with total fog the cities list's map shows the
/// land the side knows, but was drawn again only when a city's holder or
/// the chosen city changed: land explored while it was open stayed black.
#[test]
fn the_cities_lists_map_shows_land_explored_while_it_is_open() {
    let mut s = session(game(Fog::Total, Controller::Person));
    choose(&mut s, MENU_CITIES_ID, ALL_CITIES_ID);
    let (before, known) = (s.city_list().unwrap().pictures(), s.sight().known_count());
    let scout = s.screen.game.map.units_at(SCOUT)[0];
    s.screen.game.apply(Order::GoTo { units: vec![scout], to: Hex::new(15, 17), via: Vec::new() }).unwrap();
    s.pump();
    assert!(s.sight().known_count() > known, "the scout saw new land");
    assert!(s.city_list().is_some_and(|l| l.pictures() > before), "and the list's map shows it");
}

// What units see as they go at the end of their side's turn (the owner, of
// a city's new unit sent off: "it leaves much of its path still in the
// dark").

/// Where Redhold sends its riders: 30 hexes east, three turns' ride.
const FAR: Hex = Hex::new(5, 35);

/// 20 x 40 grass: red's Redhold (5, 5) building riders (a turn each; they
/// go 10 hexes a turn) and gold for them; blue's Bluemoor far to the south
/// east. With total fog, red has seen the land along row 5 to FAR (its
/// lookouts there are gone before the game goes on).
fn sending(fog: Fog) -> Game {
    let mut rows = vec!["g".repeat(40); 20];
    rows[5] = format!("{}c{}", "g".repeat(5), "g".repeat(34));
    rows[18] = format!("{}c{}", "g".repeat(35), "g".repeat(4));
    let terrain = format!("20\n40\n{}\n", rows.join("\n"));
    let units = "unit riders\nname Riders\nstrength 3\nmoves 20\nprice 5\nenter grass 2, city 1\n";
    let cities = "city 5 5\nname Redhold\nside red\nproduce riders 1\ncity 18 35\nname Bluemoor\nside blue\n";
    let (mut map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
    let kind = map.units().kind_named("riders").unwrap();
    let lookouts: Vec<_> = (9..=FAR.col)
        .step_by(4)
        .map(|col| {
            let id = map.new_unit_of(Side::Red, kind).unwrap();
            map.place_unit(id, Hex::new(5, col)).unwrap();
            id
        })
        .collect();
    let game = Game::from_scenario(Scenario { map, assets: None, warnings });
    let mut setup = Setup::solo(&game.map, Some(Side::Red), "passive");
    (setup.fog, setup.gold) = (fog, 100);
    let mut game = game.with_setup(setup);
    for id in lookouts {
        game.map.kill_unit(id);
    }
    let redhold = game.map.city_at(REDHOLD).unwrap().id;
    game.apply(Order::Build { city: redhold, what: Some(0) }).unwrap();
    game.apply(Order::Rally { city: redhold, to: Sends::Route(vec![FAR]) }).unwrap();
    game
}

/// The way `unit` went, of what happened.
fn way_of(events: &[Event], unit: UnitId) -> Vec<Hex> {
    let way = events.iter().rev().find_map(|e| match e {
        Event::Moved { unit: u, way, .. } if *u == unit => Some(way.clone()),
        _ => None,
    });
    way.unwrap_or_else(|| panic!("it went nowhere: {events:?}"))
}

/// The hexes of `way` red does not see.
fn unseen(game: &Game, way: &[Hex]) -> Vec<Hex> {
    let sight = game.sight(Side::Red);
    way.iter().copied().filter(|h| !sight.sees(*h)).collect()
}

#[test]
fn a_citys_new_unit_sent_off_sees_as_it_goes_and_no_longer_what_it_passed() {
    for fog in [Fog::On, Fog::Total] {
        let mut game = sending(fog);
        assert!(game.sight(Side::Red).knows(FAR), "{fog:?}");
        // Built as red's second turn begins, the rider waits in Redhold
        // through it (the city builds no more), and goes as it ends.
        game.apply(Order::EndTurn).unwrap();
        game.apply(Order::EndTurn).unwrap();
        let rider = game.map.units_at(REDHOLD)[0];
        let redhold = game.map.city_at(REDHOLD).unwrap().id;
        game.apply(Order::Build { city: redhold, what: None }).unwrap();
        let first = way_of(&game.apply(Order::EndTurn).unwrap(), rider);
        assert!(first.len() > 8, "{fog:?}: ten hexes, {first:?}");
        // Red sees where the rider is now, and Redhold's own sight: not the
        // middle of its way. With total fog the land stays known.
        let gone = unseen(&game, &first);
        assert!(!gone.is_empty() && !gone.contains(first.last().unwrap()), "{fog:?}: {gone:?}");
        let near = |h: &Hex| h.distance(REDHOLD) <= CITY_SIGHT || h.distance(*first.last().unwrap()) <= UNIT_SIGHT;
        assert!(gone.iter().all(|h| !near(h)) && first.iter().all(|h| near(h) || gone.contains(h)), "{fog:?}");
        assert!(gone.iter().all(|h| game.sight(Side::Red).knows(*h)), "{fog:?}");
    }
}

#[test]
fn a_patrol_sees_as_it_goes_too() {
    let mut game = sending(Fog::On);
    let kind = game.map.units().kind_named("riders").unwrap();
    let rider = game.map.new_unit_of(Side::Red, kind).unwrap();
    game.map.place_unit(rider, Hex::new(12, 5)).unwrap();
    let (west, east) = (Hex::new(12, 5), Hex::new(12, 25));
    // Its first ride is at once, in red's turn; the next as red's next turn
    // ends.
    game.apply(Order::Patrol { units: vec![rider], waypoints: vec![west, east], attack: None }).unwrap();
    game.apply(Order::EndTurn).unwrap();
    game.apply(Order::EndTurn).unwrap();
    let way = way_of(&game.apply(Order::EndTurn).unwrap(), rider);
    assert!(way.len() > 8, "{way:?}");
    let gone = unseen(&game, &way);
    assert!(gone.contains(&way[0]) && !gone.contains(way.last().unwrap()), "where it is, not where it was: {gone:?}");
}

#[test]
fn what_a_citys_new_unit_sees_goes_with_it_as_it_is_shown_going() {
    let mut game = sending(Fog::On);
    game.apply(Order::EndTurn).unwrap();
    game.apply(Order::EndTurn).unwrap();
    let rider = game.map.units_at(REDHOLD)[0];
    // (The rules' chance is the game's: its way is the same in a copy.)
    let way = way_of(&game.clone().apply(Order::EndTurn).unwrap(), rider);
    let options = Options { show_moves: true, show_own_moves: true, ..Options::manual() };
    let mut s = Session::with_options(&assets(), Size::new(1024, 768), 96, game, options).unwrap();
    s.end_turn();
    assert_eq!(s.screen.game.map.units().get(rider).map(|u| u.pos()), way.last().copied());
    let (middle, end) = (way[way.len() / 2], *way.last().unwrap());
    assert!(middle.distance(end) > UNIT_SIGHT && middle.distance(REDHOLD) > CITY_SIGHT);
    // As it sets off, neither the middle of its way nor the far end is
    // shown; half way, the middle is, where it is; once it is there, the
    // far end, and the middle no longer.
    s.frame(1000);
    assert!(!Scene::sight(&s).sees(end) && !Scene::sight(&s).sees(middle), "not shown yet");
    s.frame(1000 + WAY_MS / 2);
    assert!(Scene::sight(&s).sees(middle) && !Scene::sight(&s).sees(end), "half way");
    s.frame(1000 + WAY_MS + 1);
    assert!(Scene::sight(&s).sees(end) && !Scene::sight(&s).sees(middle), "there");
}

/// The review, 2026-11-28: the rally points' window counted every unit on a
/// point's hex, a hex in the fog too: a blue stack where red cannot see
/// showed as "1 there" in red's window.
#[test]
fn the_rally_points_window_does_not_count_who_stands_in_the_fog() {
    use hexlords::orders::RallyPoint;
    let mut s = session(game(Fog::On, Controller::Person));
    let at = Hex::new(5, 24);
    assert!(!s.sight().sees(at));
    s.screen.game.apply(Order::RallyPoint { n: 0, point: Some(RallyPoint { at, defend: false }) }).unwrap();
    let kind = s.screen.game.map.units().kind_named("soldiers").unwrap();
    let blue = s.screen.game.map.new_unit_of(Side::Blue, kind).unwrap();
    s.screen.game.map.place_unit(blue, at).unwrap();
    s.toggle_rally_window();
    s.pump();
    let line = s.rally_window().map(|w| w.line(0).to_string()).unwrap();
    assert_eq!(line, "0: row 5, column 24", "nobody it sees is there");
    // A unit of its own there sees the hex: all who stand there count.
    let red = s.screen.game.map.new_unit_of(Side::Red, kind).unwrap();
    s.screen.game.map.place_unit(red, at).unwrap();
    s.pump();
    let line = s.rally_window().map(|w| w.line(0).to_string()).unwrap();
    assert!(line.ends_with(", 2 there"), "{line}");
}

/// Red's Redhold and blue's Bluemoor, far apart; Fallow, nobody's and
/// empty, in the middle of the east; a red rider on `at`. Fog of war.
fn fallow(at: Hex) -> (Game, UnitId) {
    let mut rows = vec!["g".repeat(30); 30];
    rows[5] = format!("{}c{}c{}", "g".repeat(5), "g".repeat(19), "g".repeat(4));
    rows[15] = format!("{}c{}", "g".repeat(25), "g".repeat(4));
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit riders\nname Riders\nstrength 3\nmoves 12\nenter grass 2, city 1\n";
    let cities = "city 5 5\nname Redhold\nside red\ncity 5 25\nname Bluemoor\nside blue\ncity 15 25\nname Fallow\n";
    let (mut map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
    let kind = map.units().kind_named("riders").unwrap();
    let rider = map.new_unit_of(Side::Red, kind).unwrap();
    map.place_unit(rider, at).unwrap();
    let game = Game::from_scenario(Scenario { map, assets: None, warnings });
    let mut setup = Setup::solo(&game.map, Some(Side::Red), "passive");
    setup.fog = Fog::On;
    (game.with_setup(setup), rider)
}

/// A city taken that the side did not see showed who held it and that
/// nobody stood in it: the move cannot be undone, as no move that showed
/// what was not seen can. (It could: once taken the city is the side's,
/// and the others' cities newly seen left it out, so a rider scouted a
/// city in the fog and took the step back.) One it saw can be.
#[test]
fn a_city_taken_in_the_fog_cannot_be_undone() {
    const FALLOW: Hex = Hex::new(15, 25);
    let (mut game, rider) = fallow(Hex::new(15, 19));
    assert!(!game.sight(Side::Red).sees(FALLOW));
    let events = game.apply(Order::Move { units: vec![rider], to: FALLOW }).unwrap();
    assert!(events.iter().any(|e| matches!(e, Event::Taken { from: Side::Grey, by: Side::Red, .. })), "{events:?}");
    assert!(!game.can_undo(), "it showed the city's holder");
    // Seen before: nothing new.
    let (mut game, rider) = fallow(Hex::new(15, 23));
    assert!(game.sight(Side::Red).sees(FALLOW));
    let events = game.apply(Order::Move { units: vec![rider], to: FALLOW }).unwrap();
    assert!(events.iter().any(|e| matches!(e, Event::Taken { .. })), "{events:?}");
    assert!(game.can_undo());
    game.apply(Order::Undo).unwrap();
    assert_eq!(game.map.city_at(FALLOW).map(|c| c.side), Some(Side::Grey));
}

/// Flyers see as far as a city (the owner's word, 2026-11-28: "make flying
/// units see as far as cities in FOW games. They are in the air so would
/// have more visibility"); a stack with one as far as it; and on its way.
#[test]
fn a_flyer_sees_as_far_as_a_city_and_so_does_its_stack() {
    let mut rows = vec!["g".repeat(30); 30];
    rows[5] = format!("{}c{}c{}", "g".repeat(5), "g".repeat(19), "g".repeat(4));
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit soldiers\nname Soldiers\nstrength 3\nmoves 12\nprice 5\nenter grass 2, city 1\n\
                 unit hawks\nname Hawks\nstrength 2\nmoves 12\nprice 5\ntravels air\nenter grass 1, city 1, water 1\n";
    let cities = "city 5 5\nname Redhold\nside red\nincome 12\ngarrison soldiers\n\
                  city 5 25\nname Bluemoor\nside blue\nincome 9\ngarrison soldiers 2\n";
    let build = |kinds: &[&str], at: Hex| {
        let (mut map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
        let mut ids = Vec::new();
        for name in kinds {
            let kind = map.units().kind_named(name).unwrap();
            let id = map.new_unit_of(Side::Red, kind).unwrap();
            map.place_unit(id, at).unwrap();
            ids.push(id);
        }
        let game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let mut setup = Setup::solo(&game.map, Some(Side::Red), "passive");
        setup.fog = Fog::On;
        (game.with_setup(setup), ids)
    };
    assert_eq!(hexlords::game::AIR_SIGHT, CITY_SIGHT);
    let three = Hex::new(15, 18);
    assert_eq!(SCOUT.distance(three), 3);
    // Soldiers alone see two hexes; hawks, or soldiers with hawks, three.
    for (kinds, sees) in [(&["soldiers"][..], false), (&["hawks"][..], true), (&["soldiers", "hawks"][..], true)] {
        let (game, ids) = build(kinds, SCOUT);
        assert_eq!(game.sight(Side::Red).sees(three), sees, "{kinds:?}");
        assert_eq!(game.sight_of(&ids), if sees { CITY_SIGHT } else { UNIT_SIGHT }, "{kinds:?}");
    }
    // On its way: hawks that fly past a hex three off it saw what was
    // there, and remember the stack they passed.
    let (mut game, ids) = build(&["hawks"], Hex::new(20, 10));
    let kind = game.map.units().kind_named("soldiers").unwrap();
    let blue = game.map.new_unit_of(Side::Blue, kind).unwrap();
    game.map.place_unit(blue, Hex::new(17, 15)).unwrap();
    assert!(!game.sight(Side::Red).sees(Hex::new(17, 15)));
    game.apply(Order::Move { units: ids.clone(), to: Hex::new(20, 20) }).unwrap();
    let way = game.map.units().get(ids[0]).unwrap().pos();
    assert!(way.distance(Hex::new(17, 15)) > 3, "it ends out of sight of the stack: {way:?}");
    assert!(
        game.sight(Side::Red).ghosts().iter().any(|g| g.at == Hex::new(17, 15) && g.side == Side::Blue),
        "seen on the way, remembered"
    );
}
