//! Late in a game the planner sends home its weakest to make room for
//! better (the owner, 2026-11-20: "late game should have a lot of quality
//! stacks, not just junk units"). It once did so while its cities went on
//! building the weakest, turn after turn: on ondaril a side sent home a
//! thousand and more units a game, and built as many again (the owner's
//! word, 2026-11-25: "tackle the disband churn"). Late, a city that builds
//! what the planner would send home stops; and late it stays until its
//! soldiers fall to three quarters of the mark. Only while its upkeep
//! binds: with taxes to keep more, the weaker are built too (ondaril's
//! sides sat on a thousand gold by round 15, half their cities idle).

use hexlords::game::Game;
use hexlords::headless;
use hexlords::setup::{Mode, Setup};
use hexlords::state::scenario::{self, Scenario};
use hexlords::state::{Hex, Side};

/// Red's Redhold builds knights (strength 7), its Lowtown levies (1) and
/// has been set to build them; seventeen of red's levies in the field
/// (late: two stacks' worth and one), and blue far off. Each of red's
/// cities pays `income`.
fn game(mode: Mode, income: u32) -> Game {
    let mut rows = vec!["g".repeat(30); 30];
    rows[5] = format!("{}c{}c{}", "g".repeat(5), "g".repeat(5), "g".repeat(18));
    rows[25] = format!("{}c{}", "g".repeat(25), "g".repeat(4));
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit levy\nname Levy\nstrength 1\nmoves 12\nprice 2\nupkeep 1\nenter grass 2, city 1\n\
                 unit knights\nname Knights\nstrength 7\nmoves 12\nprice 12\nupkeep 3\nenter grass 2, city 1\n";
    let cities = format!(
        "city 5 5\nname Redhold\nside red\nincome {income}\nproduce knights 2\ngarrison levy\n\
         city 5 11\nname Lowtown\nside red\nincome {income}\nproduce levy 1\ngarrison levy\n\
         city 25 25\nname Bluemoor\nside blue\nincome 5\ngarrison knights 8\n"
    );
    let (map, warnings) = scenario::parse(&terrain, Some(units), Some(&cities)).unwrap();
    let mut game = Game::from_scenario(Scenario { map, assets: None, warnings });
    let kind = game.map.units().kind_named("levy").unwrap();
    for i in 0..17u16 {
        let id = game.map.new_unit_of(Side::Red, kind).unwrap();
        game.map.place_unit(id, Hex::new(10 + i / 4, 3 + i % 4)).unwrap();
    }
    let lowtown = game.map.city_at(Hex::new(5, 11)).unwrap().id;
    let mut setup = Setup::solo(&game.map, None, "passive");
    setup.set_players("red=steady,blue=passive").unwrap();
    setup.mode = mode;
    setup.gold = 40;
    let mut game = game.with_setup(setup);
    game.apply(hexlords::orders::Order::Build { city: lowtown, what: Some(0) }).unwrap();
    game
}

#[test]
fn late_it_stops_building_what_it_would_send_home() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // (Taxes that keep little more than the levies: the upkeep binds.)
        let mut game = game(mode, 12);
        let mut log = Vec::new();
        headless::play(&mut game, 15, &mut |_, line| log.push(line.to_string())).unwrap();
        let levies = log.iter().filter(|l| l.starts_with("Lowtown builds")).count();
        let home = log.iter().filter(|l| l.starts_with("red disbands")).count();
        assert!(levies <= 1, "{mode:?}: Lowtown built {levies} levies, and {home} went home:\n{}", log.join("\n"));
        assert!(home <= 12, "{mode:?}: {home} sent home");
        assert!(log.iter().any(|l| l.starts_with("Redhold builds")), "{mode:?}: knights instead");
    }
}

#[test]
fn with_upkeep_to_spare_the_weaker_are_built_too() {
    for mode in [Mode::Turns, Mode::Rounds] {
        let mut game = game(mode, 60);
        let mut log = Vec::new();
        headless::play(&mut game, 10, &mut |_, line| log.push(line.to_string())).unwrap();
        let levies = log.iter().filter(|l| l.starts_with("Lowtown builds")).count();
        let home = log.iter().filter(|l| l.starts_with("red disbands")).count();
        assert!(levies >= 3, "{mode:?}: Lowtown built {levies} levies:\n{}", log.join("\n"));
        assert_eq!(home, 0, "{mode:?}: nobody is sent home while there is upkeep to spare");
    }
}
