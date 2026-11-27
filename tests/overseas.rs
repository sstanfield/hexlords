//! The computer's players across the water (the owner's word, 2026-11-25:
//! "other maps (including random) will require the AI to handle sea and air
//! attacks"; on ondaril an island was never attacked, and never left). On
//! two islands, a side whose enemy is on the other goes there by sea (a
//! port builds a ship, it loads, sails, and those aboard take a city), or
//! by air (its flyers go as a wing of their own); with a land bridge
//! between them, it builds no ship. In turns and in rounds.

use hexlords::game::Game;
use hexlords::headless;
use hexlords::setup::{Mode, Setup};
use hexlords::state::scenario::{self, Scenario};
use hexlords::state::{Hex, Side, Travel};

const ROWS: usize = 30;
const COLS: usize = 40;

/// Red's island in the west (columns 2 to 12), blue's in the east (26 to
/// 36), the sea between; with `bridge`, a road over the water on row 15.
/// Red's Redhold inland and Redport on its east shore; blue's Bluemoor
/// inland and Blueport on its west shore, and nobody's Eastwick in the
/// north of blue's island. `red_builds` and `port_builds`: what Redhold and
/// Redport build.
fn islands(bridge: bool, red_builds: &str, port_builds: &str, mode: Mode) -> Game {
    islands_with(bridge, (red_builds, port_builds), false, mode)
}

/// [`islands`], and with `westwick` a city of nobody's in the north of
/// red's island.
fn islands_with(bridge: bool, (red_builds, port_builds): (&str, &str), westwick: bool, mode: Mode) -> Game {
    let mut rows: Vec<Vec<char>> = vec![vec!['w'; COLS]; ROWS];
    for row in rows.iter_mut().take(26).skip(4) {
        for (c, tile) in row.iter_mut().enumerate() {
            if (2..=12).contains(&c) || (26..=36).contains(&c) {
                *tile = 'g';
            }
        }
    }
    if bridge {
        rows[15][13..26].fill('W');
        for c in [12, 26] {
            rows[15][c] = 'G';
        }
    }
    for (r, c) in [(15, 6), (16, 12), (15, 32), (16, 26), (6, 31), (5, 7)] {
        if (r, c) == (5, 7) && !westwick {
            continue;
        }
        rows[r][c] = 'c';
    }
    let terrain: Vec<String> = rows.into_iter().map(|r| r.into_iter().collect()).collect();
    let terrain = format!("{ROWS}\n{COLS}\n{}\n", terrain.join("\n"));
    let units = "\
unit soldiers
  name     Soldiers
  strength 3
  moves    12
  price    6
  upkeep   1
  enter    grass 2, city 1, road 1, bridge 1
unit transport
  name     Transport
  strength 1
  moves    16
  price    8
  upkeep   1
  travels  sea
  carries  4
  enter    water 2, city 2
unit hawks
  name     Hawks
  strength 4
  moves    16
  price    8
  upkeep   1
  travels  air
  enter    grass 2, water 2, city 1
";
    let cities = format!(
        "city 15 6\nname Redhold\nside red\nincome 30\n{red_builds}garrison soldiers 2\n\
         city 16 12\nname Redport\nside red\nincome 20\n{port_builds}garrison soldiers\n\
         city 15 32\nname Bluemoor\nside blue\nincome 10\ngarrison soldiers\n\
         city 16 26\nname Blueport\nside blue\nincome 10\ngarrison soldiers\n\
         city 6 31\nname Eastwick\nincome 10\ngarrison soldiers\n{}",
        if westwick { "city 5 7\nname Westwick\nincome 10\ngarrison soldiers\n" } else { "" }
    );
    let (map, warnings) = scenario::parse(&terrain, Some(units), Some(&cities)).unwrap();
    let game = Game::from_scenario(Scenario { map, assets: None, warnings });
    let mut setup = Setup::solo(&game.map, None, "passive");
    setup.set_players("red=steady,blue=passive").unwrap();
    setup.mode = mode;
    setup.gold = 60;
    game.with_setup(setup)
}

/// The cities red holds on blue's island.
fn red_across(game: &Game) -> Vec<String> {
    game.map.cities().iter().filter(|c| c.side == Side::Red && c.pos.col >= 26).map(|c| c.name.clone()).collect()
}

fn ships(game: &Game, side: Side) -> usize {
    game.map
        .units()
        .of_side(side)
        .filter(|u| game.map.contains(u.pos()) && game.map.travel(u.id()) == Travel::Sea)
        .count()
}

fn play(game: &mut Game, rounds: u32) -> Vec<String> {
    let mut log = Vec::new();
    headless::play(game, rounds, &mut |_, line| log.push(line.to_string())).unwrap();
    log
}

#[test]
fn by_sea_a_port_builds_a_ship_and_those_aboard_take_a_city_across() {
    for mode in [Mode::Turns, Mode::Rounds] {
        let mut game = islands(false, "produce soldiers 1\n", "produce soldiers 1\nproduce transport 2\n", mode);
        let log = play(&mut game, 40);
        let built = log.iter().any(|l| l.contains("(Transport)"));
        assert!(built, "{mode:?}: a ship was built:\n{}", log.join("\n"));
        assert!(!red_across(&game).is_empty(), "{mode:?}: red took a city across:\n{}", tail(&log));
    }
}

#[test]
fn by_air_its_flyers_take_a_city_across() {
    for mode in [Mode::Turns, Mode::Rounds] {
        let mut game = islands(false, "produce soldiers 1\nproduce hawks 1\n", "produce soldiers 1\n", mode);
        let log = play(&mut game, 40);
        assert!(log.iter().any(|l| l.contains("(Hawks)")), "{mode:?}: it built flyers:\n{}", tail(&log));
        assert!(!red_across(&game).is_empty(), "{mode:?}: red took a city across:\n{}", tail(&log));
    }
}

#[test]
fn with_a_land_bridge_it_builds_no_ship_and_walks() {
    for mode in [Mode::Turns, Mode::Rounds] {
        let mut game = islands(true, "produce soldiers 1\n", "produce soldiers 1\nproduce transport 2\n", mode);
        let log = play(&mut game, 30);
        assert!(!log.iter().any(|l| l.contains("(Transport)")), "{mode:?}: no ship:\n{}", tail(&log));
        assert_eq!(ships(&game, Side::Red), 0);
        assert!(!red_across(&game).is_empty(), "{mode:?}: red walked over:\n{}", tail(&log));
    }
}

/// Its own land first: a city of nobody's on red's island is taken before
/// anything across (an island's side once sent its flyers and its ships to
/// the mainland while six cities of its island were nobody's, and lost its
/// capital).
#[test]
fn its_own_land_comes_first() {
    for mode in [Mode::Turns, Mode::Rounds] {
        let builds = ("produce soldiers 1\nproduce hawks 1\n", "produce soldiers 1\nproduce transport 2\n");
        let mut game = islands_with(false, builds, true, mode);
        let log = play(&mut game, 40);
        let takes: Vec<&String> = log.iter().filter(|l| l.starts_with("red takes")).collect();
        assert!(takes.first().is_some_and(|l| l.contains("Westwick")), "{mode:?}: {takes:?}");
        assert!(takes.len() > 1, "{mode:?}: and then across: {takes:?}");
    }
}

/// With its taxes all spent on its soldiers' upkeep, a side that wants a
/// ship sends home its weakest to make room for one, and builds it (an
/// island's side never built the ship to leave: it could not keep one).
#[test]
fn it_makes_room_for_the_ship_it_wants() {
    for mode in [Mode::Turns, Mode::Rounds] {
        let mut game = islands(false, "produce soldiers 1\n", "produce soldiers 1\nproduce transport 2\n", mode);
        // Fifty-three soldiers on red's island: with its garrisons', their
        // upkeep is more than its taxes and what its gold adds a turn.
        let kind = game.map.units().kind_named("soldiers").unwrap();
        let mut placed = 0;
        'hexes: for row in 8..22 {
            for col in 3..11 {
                for _ in 0..4 {
                    if placed == 53 {
                        break 'hexes;
                    }
                    let id = game.map.new_unit_of(Side::Red, kind).unwrap();
                    game.map.place_unit(id, Hex::new(row, col)).unwrap();
                    placed += 1;
                }
            }
        }
        assert_eq!(game.upkeep(Side::Red), game.income(Side::Red) + 6);
        let log = play(&mut game, 12);
        let disbands = log.iter().filter(|l| l.starts_with("red disbands")).count();
        assert!(disbands > 0, "{mode:?}: room made:\n{}", tail(&log));
        assert!(log.iter().any(|l| l.contains("(Transport)")), "{mode:?}: and the ship built:\n{}", tail(&log));
    }
}

/// Two ships go to the same city across, and their riders land there
/// together (each once went to the city it liked best, and landed too few to
/// hold anything).
#[test]
fn ships_go_to_one_city_across_together() {
    for mode in [Mode::Turns, Mode::Rounds] {
        let mut game = islands(false, "produce soldiers 1\n", "produce soldiers 1\n", mode);
        let put = |game: &mut Game, kind: &str, n: usize| {
            let kind = game.map.units().kind_named(kind).unwrap();
            for _ in 0..n {
                let id = game.map.new_unit_of(Side::Red, kind).unwrap();
                game.map.place_unit(id, Hex::new(16, 12)).unwrap();
            }
        };
        put(&mut game, "transport", 2);
        put(&mut game, "soldiers", 5);
        play(&mut game, 8);
        let ashore: Vec<Hex> = game
            .map
            .units()
            .of_side(Side::Red)
            .filter(|u| game.map.contains(u.pos()) && u.pos().col >= 26 && game.map.travel(u.id()) == Travel::Land)
            .map(|u| u.pos())
            .collect();
        assert!(ashore.len() >= 4, "{mode:?}: they landed: {ashore:?}");
        let near = |a: Hex| ashore.iter().all(|b| a.distance(*b) <= 6);
        assert!(ashore.iter().any(|a| near(*a)), "{mode:?}: together: {ashore:?}");
    }
}

/// The last lines of a log, for a failure's message.
fn tail(log: &[String]) -> String {
    let from = log.len().saturating_sub(60);
    log[from..].join("\n")
}

/// (The map is what the tests say it is.)
#[test]
fn the_islands_are_apart_unless_bridged() {
    let game = islands(false, "", "", Mode::Turns);
    assert!(game.map.open_water(Hex::new(15, 20)));
    let game = islands(true, "", "", Mode::Turns);
    assert!(!game.map.open_water(Hex::new(15, 20)), "a bridge");
}

/// A port already building a ship is not told to build it again: with
/// one port, building one, and a side that wants two, the planner told it
/// so a thousand times a turn, and the turn ran out of orders before any
/// ship sailed.
#[test]
fn a_port_building_a_ship_is_not_told_again() {
    for mode in [Mode::Turns, Mode::Rounds] {
        let mut game = islands(false, "produce soldiers 1\n", "produce soldiers 1\nproduce transport 2\n", mode);
        // Fourteen more cities of red's on its island (sixteen: two ships
        // wanted, its land taken), none of them by the water.
        let kind = game.map.units().kind_named("soldiers").unwrap();
        let mut n = 0;
        for row in (6..24).step_by(3) {
            for col in [4u16, 6, 8, 10] {
                let hex = Hex::new(row, col);
                if n == 14 || game.map.city_at(hex).is_some() || hex == Hex::new(15, 6) {
                    continue;
                }
                game.map.tile_mut(hex).unwrap().kind = hexlords::state::TileType::City;
                let id = game.map.add_city(&format!("Town {n}"), hex, 1).unwrap();
                game.map.city_mut(id).unwrap().side = Side::Red;
                let unit = game.map.new_unit_of(Side::Red, kind).unwrap();
                game.map.place_unit(unit, hex).unwrap();
                n += 1;
            }
        }
        let port = game.map.city_at(Hex::new(16, 12)).unwrap().id;
        game.apply(hexlords::orders::Order::Build { city: port, what: Some(1) }).unwrap();
        // Red's turn: its planner gives its orders, a few, and ends it.
        let mut agent = hexlords::agents::by_name("steady").unwrap();
        let mut given = 0;
        while game.player() == Side::Red && given < 1000 {
            let order = agent.next_order(&game.view_for(Side::Red), Side::Red);
            given += 1;
            if order == hexlords::orders::Order::EndTurn {
                break;
            }
            if let Err(why) = game.apply(order.clone()) {
                agent.refused(&order, &why);
            }
        }
        assert!(given < 200, "{mode:?}: {given} orders in a turn");
    }
}

/// A ship being built is not stopped when the upkeep is more than the
/// taxes: the planner stopped its dearest work then, and that was the ship,
/// which it started again the turn after as wanted, and never got done (an
/// island's side never crossed in forty rounds).
#[test]
fn a_ship_being_built_is_not_stopped_for_the_upkeep() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // Red's Redport alone, with two dear ogres (their upkeep twice its
        // taxes) and a ship on the way; across the water a city of nobody's.
        let mut rows = vec!["w".repeat(30); 30];
        for row in rows.iter_mut().take(20).skip(10) {
            *row = format!("{}{}{}", "g".repeat(8), "w".repeat(12), "g".repeat(10));
        }
        rows[15] = format!("{}c{}gc{}", "g".repeat(7), "w".repeat(12), "g".repeat(8));
        let terrain = format!("30\n30\n{}\n", rows.join("\n"));
        let units = "unit ogres\nname Ogres\nstrength 6\nmoves 12\nprice 6\nupkeep 12\nenter grass 2, city 1\n\
                     unit transport\nname Transport\nstrength 1\nmoves 16\nprice 4\nupkeep 2\ntravels sea\ncarries 4\n\
                     enter water 2, city 2\n";
        let cities = "city 15 7\nname Redport\nside red\nincome 10\nproduce transport 3\ngarrison ogres 2\n\
                      city 15 21\nname Farhold\nincome 10\ngarrison ogres\n";
        let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
        let game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let mut setup = Setup::solo(&game.map, None, "passive");
        setup.set_players("red=steady").unwrap();
        (setup.mode, setup.gold) = (mode, 30);
        let mut game = game.with_setup(setup);
        assert!(game.upkeep(Side::Red) > game.income(Side::Red));
        let port = game.map.city_at(Hex::new(15, 7)).unwrap().id;
        game.apply(hexlords::orders::Order::Build { city: port, what: Some(0) }).unwrap();
        let log = play(&mut game, 8);
        assert!(log.iter().any(|l| l.contains("(Transport)")), "{mode:?}: the ship got done:\n{}", tail(&log));
    }
}

/// A ship done in a full port does not wait there for ever: what a city
/// keeps steps out only when it sends it elsewhere, so the weakest there
/// steps out to make room (an island's ports were all full).
#[test]
fn a_ship_done_in_a_full_port_gets_out() {
    for mode in [Mode::Turns, Mode::Rounds] {
        let mut rows = vec!["w".repeat(30); 30];
        for row in rows.iter_mut().take(20).skip(10) {
            *row = format!("{}{}{}", "g".repeat(8), "w".repeat(12), "g".repeat(10));
        }
        rows[15] = format!("{}c{}gc{}", "g".repeat(7), "w".repeat(12), "g".repeat(8));
        let terrain = format!("30\n30\n{}\n", rows.join("\n"));
        let units = "unit levy\nname Levy\nstrength 1\nmoves 12\nprice 1\nenter grass 2, city 1\n\
                     unit transport\nname Transport\nstrength 1\nmoves 16\nprice 4\nupkeep 1\ntravels sea\ncarries 4\n\
                     enter water 2, city 2\n";
        let cities = "city 15 7\nname Redport\nside red\nincome 20\nproduce transport 1\ngarrison levy 8\n\
                      city 15 21\nname Farhold\nincome 10\ngarrison levy\n";
        let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
        let game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let mut setup = Setup::solo(&game.map, None, "passive");
        setup.set_players("red=steady").unwrap();
        (setup.mode, setup.gold) = (mode, 60);
        let mut game = game.with_setup(setup);
        let port = game.map.city_at(Hex::new(15, 7)).unwrap().id;
        game.apply(hexlords::orders::Order::Build { city: port, what: Some(0) }).unwrap();
        let log = play(&mut game, 6);
        assert!(log.iter().any(|l| l.contains("(Transport)")), "{mode:?}: the ship got out:\n{}", tail(&log));
    }
}

/// A port that would build a ship for the land across, and lacks only the
/// gold (the taxes will bring it, the upkeep is there): it waits for it,
/// and sends nobody home for it. (It sent its soldiers home a few a turn,
/// for gold it would have had anyway.)
#[test]
fn a_ship_it_lacks_the_gold_for_costs_it_no_soldier() {
    for mode in [Mode::Turns, Mode::Rounds] {
        let mut rows = vec!["w".repeat(30); 30];
        for row in rows.iter_mut().take(20).skip(10) {
            *row = format!("{}{}{}", "g".repeat(8), "w".repeat(12), "g".repeat(10));
        }
        rows[15] = format!("{}c{}gc{}", "g".repeat(7), "w".repeat(12), "g".repeat(8));
        let terrain = format!("30\n30\n{}\n", rows.join("\n"));
        let units = "unit levy\nname Levy\nstrength 1\nmoves 12\nprice 1\nupkeep 1\nenter grass 2, city 1\n\
                     unit transport\nname Transport\nstrength 1\nmoves 16\nprice 30\nupkeep 1\ntravels sea\ncarries 4\n\
                     enter water 2, city 2\n";
        let cities = "city 15 7\nname Redport\nside red\nincome 10\nproduce transport 2\ngarrison levy 8\n\
                      city 15 21\nname Farhold\nincome 10\ngarrison levy\n";
        let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
        let game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let mut setup = Setup::solo(&game.map, None, "passive");
        setup.set_players("red=steady").unwrap();
        (setup.mode, setup.gold) = (mode, 0);
        let mut game = game.with_setup(setup);
        let log = play(&mut game, 6);
        let home = log.iter().filter(|l| l.starts_with("red disbands")).count();
        assert_eq!(home, 0, "{mode:?}: nobody sent home for gold:\n{}", tail(&log));
    }
}
