//! What the review of 2026-11-28 found in the rules, after one way to
//! fight and flyers that see as far as a city.

use hexlords::game::Game;
use hexlords::orders::{Event, Order};
use hexlords::setup::{Fog, Mode, Setup};
use hexlords::state::scenario::{self, Scenario};
use hexlords::state::{Hex, Side, UnitId};

fn start(terrain: &str, units: &str, cities: &str, mode: Mode, fog: Fog) -> Game {
    let (map, warnings) = scenario::parse(terrain, Some(units), Some(cities)).unwrap();
    let game = Game::from_scenario(Scenario { map, assets: None, warnings });
    let mut setup = Setup::solo(&game.map, None, "passive");
    setup.set_players("red=passive,blue=passive").unwrap();
    (setup.mode, setup.fog, setup.combat.chance) = (mode, fog, 0);
    game.with_setup(setup)
}

fn put(game: &mut Game, side: Side, kind: &str, hex: Hex) -> UnitId {
    let kind = game.map.units().kind_named(kind).unwrap();
    let id = game.map.new_unit_of(side, kind).unwrap();
    game.map.place_unit(id, hex).unwrap();
    id
}

fn pos(game: &Game, id: UnitId) -> Option<Hex> {
    game.map.units().get(id).map(|u| u.pos())
}

/// 30 x 30 grass, red's city top left and blue's top right, and a strait
/// of land through a lake: rows 16 to 18 are water but for column 8.
/// Soldiers (12 points, 2 a hex: six hexes) and hawks that fly (1 a hex).
fn strait(fog: Fog) -> Game {
    let mut rows = vec!["g".repeat(30); 30];
    rows[1] = format!("gc{}cg", "g".repeat(26));
    for row in rows.iter_mut().take(19).skip(16) {
        *row = format!("{}g{}", "w".repeat(8), "w".repeat(21));
    }
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit soldiers\nname Soldiers\nstrength 5\nmoves 12\nenter grass 2, city 1\n\
                 unit hawks\nname Hawks\nstrength 2\nmoves 12\ntravels air\nenter grass 1, city 1, water 1\n";
    let cities = "city 1 1\nname Redhold\nside red\ncity 1 28\nname Bluemoor\nside blue\n";
    start(&terrain, units, cities, Mode::Turns, fog)
}

/// Finding 1: one order may move units from several hexes (an attack is
/// a stack, from wherever: the computer's players gather one so). With
/// fog of war, `move_units` looked for units it did not see on the way of
/// the first of them only: the others went through another side's stack
/// in the fog as if it were not there, and nobody met it.
#[test]
fn units_sent_from_several_hexes_meet_who_is_on_any_of_their_ways() {
    let mut game = strait(Fog::On);
    let (north, south, to) = (Hex::new(10, 8), Hex::new(20, 8), Hex::new(15, 8));
    let a = put(&mut game, Side::Red, "soldiers", north);
    let b = put(&mut game, Side::Red, "soldiers", south);
    let hidden = Hex::new(17, 8);
    let foe = put(&mut game, Side::Blue, "soldiers", hidden);
    assert!(!game.sight(Side::Red).sees(hidden), "three hexes from the soldiers in the south");
    let events = game.apply(Order::Move { units: vec![a, b], to }).unwrap();
    let met = events.iter().any(|e| matches!(e, Event::Surprise { at, .. } if *at == hidden));
    assert!(
        met && pos(&game, b) != Some(to),
        "the soldiers from the south go through the strait where blue stands: met {met}, they are at {:?}, \
         blue at {:?}: {events:?}",
        pos(&game, b),
        pos(&game, foe)
    );
    // The soldiers from the north, whose way did not go there, stay where
    // they were, their moves kept.
    let north_moves = game.map.units().get(a).map(|u| (u.pos(), u.movement));
    assert_eq!(north_moves, Some((north, 12)));
}

/// Finding 2: with fog of war a stack sees on its way as far as the one of
/// it that sees farthest (`Game::sight_of`), but `move_units` gave that
/// reach to every way of the order: soldiers sent with hawks from another
/// hex saw three hexes around their way, as far as hawks.
#[test]
fn units_sent_from_another_hex_than_a_flyer_see_on_their_way_as_far_as_they_do() {
    let mut game = strait(Fog::On);
    let (hawks, soldiers, to) = (Hex::new(10, 20), Hex::new(8, 8), Hex::new(14, 8));
    let h = put(&mut game, Side::Red, "hawks", hawks);
    let s = put(&mut game, Side::Red, "soldiers", soldiers);
    // Blue three hexes off the soldiers' way (down the column), and out
    // of the hawks' sight.
    let far = Hex::new(9, 5);
    assert_eq!((9..=14).map(|row| far.distance(Hex::new(row, 8))).min(), Some(3));
    assert!(far.distance(to) > 3);
    put(&mut game, Side::Blue, "soldiers", far);
    assert!(!game.sight(Side::Red).sees(far));
    let events = game.apply(Order::Move { units: vec![h, s], to }).unwrap();
    assert_eq!((pos(&game, h), pos(&game, s)), (Some(to), Some(to)));
    for event in &events {
        if let Event::Moved { unit, way, .. } = event {
            if *unit == h {
                assert!(way.iter().all(|hex| hex.distance(far) > 3), "the hawks' way: {way:?}");
            }
        }
    }
    let ghost = game.sight(Side::Red).ghosts().iter().any(|g| g.at == far);
    assert!(!ghost, "the soldiers saw blue three hexes off their way");
}
