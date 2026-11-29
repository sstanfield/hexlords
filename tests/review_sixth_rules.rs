//! The sixth review of the rules (2026-11-29): nobody is left on the water
//! without a ship, whatever leaves it: a ship that deserts (`ships.rs`), a
//! ship of the defenders sunk in a battle they win, a unit taken onto the
//! water by another's way.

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

fn strait(fog: Fog) -> Game {
    let mut rows = vec!["g".repeat(30); 30];
    rows[1] = format!("gc{}cg", "g".repeat(26));
    for row in rows.iter_mut().take(19).skip(16) {
        *row = format!("{}g{}", "w".repeat(8), "w".repeat(21));
    }
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit soldiers\nname Soldiers\nstrength 5\nmoves 12\nenter grass 1, city 1\n\
                 unit hawks\nname Hawks\nstrength 9\nmoves 12\ntravels air\nenter grass 1, city 1, water 1\n\
                 unit weak\nname Weak\nstrength 1\nmoves 12\ntravels air\nenter grass 1, city 1, water 1\n";
    let cities = "city 1 1\nname Redhold\nside red\ncity 1 28\nname Bluemoor\nside blue\n";
    start(&terrain, units, cities, Mode::Turns, fog)
}

/// A mixed stack (hawks with soldiers) sent in one order with units of
/// another hex: no common way, so each goes its own. The hawks meet a
/// hidden foe over the water; the soldiers of their hex, whose way went
/// round by land, were taken there too, and drowned.
#[test]
fn only_those_whose_way_meets_a_foe_in_the_fog_go_to_it() {
    let mut game = strait(Fog::On);
    let a = Hex::new(13, 6);
    let b = Hex::new(13, 10);
    let to = Hex::new(20, 6);
    let h = put(&mut game, Side::Red, "hawks", a);
    let s = put(&mut game, Side::Red, "soldiers", a);
    let other = put(&mut game, Side::Red, "soldiers", b);
    let hidden = Hex::new(17, 6);
    put(&mut game, Side::Blue, "weak", hidden);
    assert!(!game.sight(Side::Red).sees(hidden));
    let events = game.apply(Order::Move { units: vec![h, s, other], to }).unwrap();
    assert!(events.iter().any(|e| matches!(e, Event::Surprise { at, .. } if *at == hidden)), "{events:?}");
    assert!(!events.iter().any(|e| matches!(e, Event::Drowned { .. })), "{events:?}");
    // The hawks met them; the soldiers beside them, whose way went round
    // by land, stayed where they were, as did those of the other hex.
    assert_eq!(pos(&game, h), Some(hidden));
    assert_eq!((pos(&game, s), pos(&game, other)), (Some(a), Some(b)));
}

/// A battle at sea that the defenders win but in which one of their two
/// ships sinks: its riders stayed on the water with no room aboard.
#[test]
fn defenders_who_lose_a_ship_at_sea_lose_who_it_carried() {
    // (Under the rules of edition 1, a game saved by 0.7.0, they rode on.)
    for (rules, left) in [(hexlords::setup::RULES, 2), (1, 4)] {
        defenders_at_sea(rules, left);
    }
}

fn defenders_at_sea(rules: u32, left: usize) {
    let mut rows = vec!["g".repeat(30); 30];
    rows[1] = format!("gc{}cg", "g".repeat(26));
    for row in rows.iter_mut().take(19).skip(16) {
        *row = "w".repeat(30);
    }
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit soldiers\nname Soldiers\nstrength 5\nmoves 12\nenter grass 1, city 1\n\
                 unit raft\nname Raft\nstrength 1\nmoves 12\ntravels sea\ncarries 2\nenter water 1, city 1\n\
                 unit galley\nname Galley\nstrength 10\nmoves 12\ntravels sea\ncarries 2\nenter water 1, city 1\n\
                 unit hawks\nname Hawks\nstrength 5\nmoves 12\ntravels air\nenter grass 1, city 1, water 1\n";
    let cities = "city 1 1\nname Redhold\nside red\ncity 1 28\nname Bluemoor\nside blue\n";
    let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
    let game = Game::from_scenario(Scenario { map, assets: None, warnings });
    let mut setup = Setup::solo(&game.map, None, "passive");
    setup.set_players("red=passive,blue=passive").unwrap();
    setup.combat = hexlords::state::combat::Rules {
        chance: 0,
        system: hexlords::state::combat::System::Lines,
        wounds: false,
        blows_back: false,
        cap: None,
    };
    setup.rules = rules;
    let mut game = game.with_setup(setup);
    let sea = Hex::new(17, 10);
    let raft = put(&mut game, Side::Blue, "raft", sea);
    let galley = put(&mut game, Side::Blue, "galley", sea);
    let riders: Vec<UnitId> = (0..4).map(|_| put(&mut game, Side::Blue, "soldiers", sea)).collect();
    let hawk = put(&mut game, Side::Red, "hawks", Hex::new(15, 10));
    let events = game.apply(Order::Move { units: vec![hawk], to: sea }).unwrap();
    // The raft sank and the attack failed: the galley carries two of the
    // four, and the others go down with the raft.
    assert!(pos(&game, raft).is_none() && pos(&game, galley).is_some(), "{events:?}");
    assert_eq!(riders.iter().filter(|id| pos(&game, **id).is_some()).count(), left, "edition {rules}");
    let drowned = events.iter().any(|e| matches!(e, Event::Drowned { side: Side::Blue, .. }));
    assert_eq!(drowned, left < 4, "edition {rules}: {events:?}");
}

/// Under fog, units sent from several hexes in one order that a watcher
/// sees go into the fog are remembered a stack for each hex they set off
/// from, as many as went from it (the first hex's way was remembered, with
/// all of them).
#[test]
fn stacks_sent_from_several_hexes_are_remembered_each_where_it_went() {
    let ghosts = |rules: u32| {
        let mut game = strait(Fog::On);
        let mut setup = game.setup().clone();
        setup.rules = rules;
        game = game.with_setup(setup);
        let one = put(&mut game, Side::Red, "soldiers", Hex::new(13, 6));
        let two = [
            put(&mut game, Side::Red, "soldiers", Hex::new(13, 12)),
            put(&mut game, Side::Red, "soldiers", Hex::new(13, 12)),
        ];
        put(&mut game, Side::Blue, "soldiers", Hex::new(13, 8));
        game.apply(Order::Move { units: vec![one, two[0], two[1]], to: Hex::new(4, 8) }).unwrap();
        let mut counts: Vec<usize> =
            game.ghosts(Side::Blue).iter().filter(|g| g.side == Side::Red).map(|g| g.count).collect();
        counts.sort();
        counts
    };
    assert_eq!(ghosts(hexlords::setup::RULES), [1, 2]);
    assert_eq!(ghosts(1), [3], "edition 1: the first hex's way, with all of them");
}

fn islands(rules: u32) -> Game {
    let mut rows: Vec<Vec<char>> = vec!["w".repeat(30).chars().collect(); 30];
    rows[1] = format!("gc{}cg", "g".repeat(26)).chars().collect();
    // (An island ringed by land, rows 13 to 15, columns 4 to 8.)
    for row in [13, 15] {
        rows[row][4..=8].fill('g');
    }
    rows[14][4] = 'g';
    rows[14][8] = 'g';
    let rows: Vec<String> = rows.into_iter().map(|r| r.into_iter().collect()).collect();
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit soldiers\nname Soldiers\nstrength 5\nmoves 12\nenter grass 1, city 1\n\
                 unit ship\nname Ship\nstrength 5\nmoves 24\ntravels sea\ncarries 2\nenter water 1, city 1\n\
                 unit raft\nname Raft\nstrength 1\nmoves 12\ntravels sea\ncarries 2\nenter water 1, city 1\n\
                 unit hawks\nname Hawks\nstrength 9\nmoves 20\ntravels air\nenter grass 1, city 1, water 1\n";
    let cities = "city 1 1\nname Redhold\nside red\ncity 1 28\nname Bluemoor\nside blue\n";
    let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
    let game = Game::from_scenario(Scenario { map, assets: None, warnings });
    let mut setup = Setup::solo(&game.map, None, "passive");
    setup.set_players("red=passive,blue=passive").unwrap();
    (setup.mode, setup.fog, setup.combat.chance) = (Mode::Turns, Fog::On, 0);
    setup.rules = rules;
    game.with_setup(setup)
}

/// A ship with a rider and hawks on one hex, more hawks on another, in
/// one order: the hawks' way meets a hidden raft, the ship's goes round.
/// The rider stays with its ship (it went with the hawks, and drowned, the
/// final review, 2026-11-29).
#[test]
fn a_rider_goes_with_its_ship_not_with_a_flyer_that_meets_a_foe() {
    let mut game = islands(hexlords::setup::RULES);
    let (a, b, to) = (Hex::new(10, 6), Hex::new(10, 12), Hex::new(18, 6));
    let ship = put(&mut game, Side::Red, "ship", a);
    let rider = put(&mut game, Side::Red, "soldiers", a);
    let hawk = put(&mut game, Side::Red, "hawks", a);
    let hawk2 = put(&mut game, Side::Red, "hawks", b);
    let hidden = Hex::new(14, 6);
    put(&mut game, Side::Blue, "raft", hidden);
    assert!(!game.sight(Side::Red).sees(hidden));
    let events = game.apply(Order::Move { units: vec![ship, rider, hawk, hawk2], to }).unwrap();
    assert!(!events.iter().any(|e| matches!(e, Event::Drowned { side: Side::Red, .. })), "{events:?}");
    assert_eq!((pos(&game, ship), pos(&game, rider)), (Some(a), Some(a)), "{events:?}");
    assert_eq!(pos(&game, hawk), Some(hidden));
}
