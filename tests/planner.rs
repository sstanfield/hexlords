//! The computer's players that plan (`planner`): their styles, how they read
//! the rules in effect, and that with fog of war they act on what their side
//! sees and nothing more.

use hexlords::agents::{self, Agents};
use hexlords::game::Game;
use hexlords::headless;
use hexlords::orders::{Event, Order};
use hexlords::planner::{self, Planner, STEADY};
use hexlords::setup::{Fog, Setup};
use hexlords::state::combat::System;
use hexlords::state::scenario::{self, Scenario};
use hexlords::state::{Hex, Side, UnitId};

/// 30 x 30 grass: red's Redhold with `red`, blue's Bluemoor far off.
fn game(red: &str, setup: impl FnOnce(&mut Setup)) -> Game {
    let mut rows = vec!["g".repeat(30); 30];
    rows[5] = format!("{}c{}", "g".repeat(5), "g".repeat(24));
    rows[25] = format!("{}c{}", "g".repeat(25), "g".repeat(4));
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit militia\nname Militia\nstrength 2\nmoves 10\nprice 4\nupkeep 1\nenter grass 2, city 1\n\
                 unit riders\nname Riders\nstrength 4\nmoves 18\nprice 10\nupkeep 3\nenter grass 2, city 1\n\
                 unit levy\nname Levy\nstrength 1\nmoves 10\nenter grass 2, city 1\n";
    let cities = format!(
        "city 5 5\nname Redhold\nside red\nincome 30\nproduce militia 1\nproduce riders 3\n{red}\
         city 25 25\nname Bluemoor\nside blue\ngarrison levy\n"
    );
    let (map, warnings) = scenario::parse(&terrain, Some(units), Some(&cities)).unwrap();
    let game = Game::from_scenario(Scenario { map, assets: None, warnings });
    let mut s = Setup::solo(&game.map, None, "steady");
    s.set_players("red=steady,blue=passive").unwrap();
    setup(&mut s);
    game.with_setup(s)
}

#[test]
fn a_unit_is_worth_what_the_rules_make_it() {
    let at = |chance: u8, system: System| {
        let game = game("", |s| (s.combat.chance, s.combat.system) = (chance, system));
        planner::worth(4, &game) / planner::worth(2, &game)
    };
    // With no chance in battle, twice the strength is worth many times more;
    // with all chance, hardly more; stacks that fight as one add up.
    assert!(at(0, System::Lines) > 10.0, "{}", at(0, System::Lines));
    assert!(at(10, System::Lines) < 1.5, "{}", at(10, System::Lines));
    assert!((at(5, System::Strength) - 2.0).abs() < 1e-9);
}

#[test]
fn what_its_cities_build_follows_the_rules() {
    let first_build = |chance: u8| {
        let mut game = game("", |s| s.combat.chance = chance);
        // (Past the opening: in it, its capital builds its quickest first.)
        agents::play_turn(&mut game, &mut Planner::new(planner::Style { opening: 0, ..STEADY }));
        game.map.city_at(Hex::new(5, 5)).unwrap().building
    };
    // Little chance: the strong riders; much chance: many militia.
    assert_eq!(first_build(1), Some(1));
    assert_eq!(first_build(10), Some(0));
}

#[test]
fn each_style_plays_a_game_to_its_end_and_the_same_game_from_the_same_seed() {
    for style in planner::STYLES {
        let play = |seed: u64| {
            let mut game = game("garrison militia\n", |s| {
                s.set_players(&format!("red={},blue=simple", style.name)).unwrap();
                s.seed = seed;
            });
            headless::play(&mut game, 150, &mut |_, _| {}).unwrap()
        };
        let (a, b) = (play(3), play(3));
        assert_eq!(a.winner, Some(Side::Red), "{}", style.name);
        assert_eq!((a.winner, a.rounds), (b.winner, b.rounds), "{}", style.name);
    }
    assert!(agents::by_name("steady").is_ok() && agents::by_name("bold").is_ok() && agents::by_name("careful").is_ok());
}

#[test]
fn with_fog_of_war_it_does_not_strike_what_it_cannot_see() {
    // A blue levy four hexes from Redhold: out of sight in the fog (a city
    // sees three), an easy kill to one that sees all.
    let fight = |fog: bool| {
        let mut game = game("garrison militia 2\ngarrison riders\n", |s| s.fog = if fog { Fog::On } else { Fog::Off });
        let levy = game.map.units().kind_named("levy").unwrap();
        let blue = game.map.new_unit_of(Side::Blue, levy).unwrap();
        game.map.place_unit(blue, Hex::new(5, 9)).unwrap();
        let mut agents = Agents::for_game(&game).unwrap();
        let red = agents.get_mut(Side::Red).unwrap();
        let events = agents::play_turn(&mut game, red).events;
        events.iter().any(|e| matches!(e, Event::Battle { at, .. } if *at == Hex::new(5, 9)))
    };
    assert!(fight(false), "it sees the levy, and takes it");
    assert!(!fight(true), "in the fog it does not know it is there");
}

// What the review found.

/// A road through water from Redhold, (5, 5), east; nothing else.
fn corridor(red: &str, others: &str, setup: impl FnOnce(&mut Setup)) -> Game {
    let mut rows = vec!["w".repeat(30); 30];
    rows[5] = format!("{}c{}c{}", "g".repeat(5), "g".repeat(18), "g".repeat(5));
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit militia\nname Militia\nstrength 2\nmoves 10\nprice 4\nupkeep 1\nenter grass 2, city 1\n\
                 unit levy\nname Levy\nstrength 1\nmoves 10\nenter grass 2, city 1\n";
    let cities = format!(
        "city 5 5\nname Redhold\nside red\nincome 30\nproduce militia 1\n{red}\
         city 5 24\nname Farfield\n{others}"
    );
    let (map, warnings) = scenario::parse(&terrain, Some(units), Some(&cities)).unwrap();
    let game = Game::from_scenario(Scenario { map, assets: None, warnings });
    let mut s = Setup::solo(&game.map, None, "steady");
    s.set_players("red=steady").unwrap();
    s.fog = Fog::On;
    setup(&mut s);
    game.with_setup(s)
}

#[test]
fn it_hears_of_a_refusal_and_does_not_give_the_same_order_turn_after_turn() {
    // A blue levy on the road, unseen: the way east is shut, and the game
    // says so.
    let mut game = corridor("garrison militia 5\n", "garrison levy\n", |_| {});
    let levy = game.map.units().kind_named("levy").unwrap();
    let blue = game.map.new_unit_of(Side::Blue, levy).unwrap();
    game.map.place_unit(blue, Hex::new(5, 14)).unwrap();
    let mut steady = Planner::new(STEADY);
    let mut refused = 0;
    for _ in 0..8 {
        refused += agents::play_turn(&mut game, &mut steady).refused.len();
        game.apply(hexlords::orders::Order::EndTurn).ok();
        while game.player() != Side::Red {
            game.apply(hexlords::orders::Order::EndTurn).unwrap();
        }
    }
    assert!(refused <= 3, "{refused} refusals in 8 turns");
    // Going on as far as it knows, it came upon the levy, and it is gone:
    // the way is open.
    assert!(game.map.units().get(blue).is_none(), "the levy on the road is dealt with");
}

#[test]
fn a_city_it_cannot_see_it_goes_to_look_at_and_then_takes() {
    // Farfield, nobody's and empty, out of sight down the road; two militia
    // (fewer than steady's army) go and look, then take it.
    let mut game = corridor("garrison militia 3\n", "", |_| {});
    let (mut steady, mut battles) = (Planner::new(STEADY), 0);
    for _ in 0..12 {
        let events = agents::play_turn(&mut game, &mut steady).events;
        battles += events.iter().filter(|e| matches!(e, Event::Battle { .. })).count();
        if game.map.city_at(Hex::new(5, 24)).unwrap().side == Side::Red {
            break;
        }
        while game.player() != Side::Red {
            game.apply(hexlords::orders::Order::EndTurn).unwrap();
        }
    }
    assert_eq!(game.map.city_at(Hex::new(5, 24)).unwrap().side, Side::Red, "taken");
    assert_eq!(battles, 0);
}

#[test]
fn it_does_not_attack_blind() {
    // Farfield held by two levies, out of sight: the first a stack near it
    // does is look, not attack.
    let mut game = corridor("garrison militia 8\n", "garrison levy 2\n", |_| {});
    let mut steady = Planner::new(STEADY);
    for _ in 0..6 {
        let events = agents::play_turn(&mut game, &mut steady).events;
        let seen_before = game.sight(Side::Red).sees(Hex::new(5, 24));
        for event in &events {
            if let Event::Battle { at, .. } = event {
                assert!(*at != Hex::new(5, 24) || seen_before, "it attacked Farfield before it saw it");
            }
        }
        while game.player() != Side::Red {
            game.apply(hexlords::orders::Order::EndTurn).unwrap();
        }
    }
}

#[test]
fn a_battle_tried_in_the_view_says_nothing_of_the_game_s() {
    // An even fight, over seeds: in the view and in the game it goes one
    // way or the other, and not always the same way.
    let mut alike = 0;
    for seed in 0..40 {
        let mut game = game("garrison militia\n", |s| (s.seed, s.combat.chance) = (seed, 10));
        let kind = game.map.units().kind_named("militia").unwrap();
        let blue = game.map.new_unit_of(Side::Blue, kind).unwrap();
        game.map.place_unit(blue, Hex::new(6, 5)).unwrap();
        let red = game.map.units_at(Hex::new(5, 5))[0];
        let mut view = game.view_for(Side::Red);
        let try_it = |g: &mut Game| g.apply(hexlords::orders::Order::Move { units: vec![red], to: Hex::new(6, 5) });
        let (a, b) = (try_it(&mut view).unwrap(), try_it(&mut game).unwrap());
        let won = |events: &[Event]| events.iter().any(|e| matches!(e, Event::Battle { won: true, .. }));
        alike += usize::from(won(&a) == won(&b));
    }
    assert!(alike < 40, "the view foretold all 40");
}

#[test]
fn it_does_not_take_its_unblessed_into_another_side_s_stack_on_a_temple() {
    let mut game = game("garrison militia 3\n", |_| {});
    game.map.tile_mut(Hex::new(5, 8)).unwrap().kind = hexlords::state::TileType::Temple;
    let riders = game.map.units().kind_named("riders").unwrap();
    for _ in 0..6 {
        let blue = game.map.new_unit_of(Side::Blue, riders).unwrap();
        game.map.place_unit(blue, Hex::new(5, 8)).unwrap();
    }
    let events = agents::play_turn(&mut game, &mut Planner::new(planner::CAREFUL)).events;
    assert!(!events.iter().any(|e| matches!(e, Event::Battle { at, .. } if *at == Hex::new(5, 8))));
}

#[test]
fn worth_is_plain_arithmetic() {
    let at = |chance: u8| planner::worth(4, &game("", |s| s.combat.chance = chance));
    assert_eq!([at(5), at(0)], [16.0, 256.0]);
    // 4 to the 0.4th, its fifth root of 4 squared.
    assert!((at(9) - 16f64.powf(0.2)).abs() < 1e-9);
}

#[test]
fn under_total_fog_it_goes_to_see_and_finds_what_to_take() {
    for style in planner::STYLES {
        let mut game = game("garrison militia 2\ngarrison riders 2\n", |s| {
            s.set_players(&format!("red={},blue=simple", style.name)).unwrap();
            (s.fog, s.seed) = (Fog::Total, 5);
        });
        assert!(!game.sight(Side::Red).knows(Hex::new(25, 25)), "Bluemoor is not known at the start");
        let outcome = headless::play(&mut game, 150, &mut |_, _| {}).unwrap();
        assert_eq!(outcome.winner, Some(Side::Red), "{}", style.name);
    }
}

/// In rounds, under total fog, the planners' armies went looking for the
/// last city and never got to the edge of the land they knew (sent past
/// it, the game took them elsewhere, or refused: `planner::outward`): of
/// forty games on the continent thirteen ended in 200 rounds; this one
/// stood at eight cities to one, the ninth never seen. Now all forty end.
#[test]
fn in_rounds_under_total_fog_the_last_city_is_found() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/maps/continent");
    let (game, _) = Game::load(&dir).unwrap();
    let mut setup = Setup::solo(&game.map, None, "steady");
    setup.set_players("red=steady,blue=steady,green=steady,yellow=steady").unwrap();
    (setup.mode, setup.fog, setup.seed) = (hexlords::setup::Mode::Rounds, Fog::Total, 5);
    let mut game = game.with_setup(setup);
    let mut refused = 0;
    let outcome =
        headless::play(&mut game, 200, &mut |_, line| refused += usize::from(line.starts_with("refused"))).unwrap();
    assert!(outcome.winner.is_some(), "after {} rounds: {:?}", outcome.rounds, outcome.standing);
    assert!(refused <= 5, "{refused} orders refused");
}

#[test]
fn a_stack_it_saw_near_its_city_keeps_its_defenders_home() {
    // Six militia in Redhold; six blue riders, seen four hexes off (or
    // never seen), go east into the fog on blue's turn. Red's next turn:
    let stayed = |seen: bool| {
        let mut game = game("garrison militia 6\n", |s| s.fog = Fog::On);
        let riders = game.map.units().kind_named("riders").unwrap();
        let start = if seen { Hex::new(5, 8) } else { Hex::new(5, 12) };
        let blue: Vec<UnitId> = (0..6)
            .map(|_| {
                let unit = game.map.new_unit_of(Side::Blue, riders).unwrap();
                game.map.place_unit(unit, start).unwrap();
                unit
            })
            .collect();
        game.apply(Order::EndTurn).unwrap();
        let away = Hex::new(start.row, start.col + 3);
        game.apply(Order::Move { units: blue, to: away }).unwrap();
        game.apply(Order::EndTurn).unwrap();
        assert!(!game.sight(Side::Red).sees(away));
        agents::play_turn(&mut game, &mut Planner::new(STEADY));
        game.map.units_at(Hex::new(5, 5)).len()
    };
    assert_eq!(stayed(true), 6, "the stack it remembers may come back: all stay");
    assert!(stayed(false) < 6, "with nothing seen, an army goes out");
}

/// A stack of another side's on the only way to its last city (a land
/// bridge one hex wide): the planner goes for that stack, and on to the
/// city. (It once waited for ever: a way never goes through a stack, so it
/// knew no way to any city, and the stack was too far to strike.)
#[test]
fn a_stack_in_the_only_way_is_gone_for() {
    let mut rows = vec!["g".repeat(30); 30];
    for row in rows.iter_mut().take(18).skip(13) {
        *row = format!("{}g{}", "w".repeat(15), "w".repeat(14));
    }
    rows[5] = format!("{}c{}", "g".repeat(5), "g".repeat(24));
    rows[25] = format!("{}c{}", "g".repeat(25), "g".repeat(4));
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit militia\nname Militia\nstrength 2\nmoves 10\nprice 4\nupkeep 1\nenter grass 2, city 1\n\
                 unit levy\nname Levy\nstrength 1\nmoves 10\nenter grass 2, city 1\n";
    let cities = "city 5 5\nname Redhold\nside red\nincome 30\ngarrison militia 8\n\
                  city 25 25\nname Bluemoor\nside blue\ngarrison levy\n";
    let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
    let mut game = Game::from_scenario(Scenario { map, assets: None, warnings });
    let levy = game.map.units().kind_named("levy").unwrap();
    for _ in 0..2 {
        let unit = game.map.new_unit_of(Side::Blue, levy).unwrap();
        game.map.place_unit(unit, Hex::new(15, 15)).unwrap();
    }
    let mut s = Setup::solo(&game.map, None, "steady");
    s.set_players("red=steady,blue=passive").unwrap();
    let mut game = game.with_setup(s);
    let outcome = headless::play(&mut game, 40, &mut |_, _| {}).unwrap();
    assert_eq!(outcome.winner, Some(Side::Red));
}

/// A stack too small to march on a held city by itself (fewer than its
/// style musters) still goes for a city of nobody's it is likely to take as
/// it is: every neutral city has a garrison now, and the planner's armies
/// waited for musters while others took them.
#[test]
fn a_small_stack_takes_a_neutral_city_it_can_beat() {
    let mut rows = vec!["g".repeat(30); 30];
    // (The waste three turns' march off: beyond a strike this turn.)
    rows[5] = format!("{}c{}c{}", "g".repeat(5), "g".repeat(14), "g".repeat(9));
    rows[25] = format!("{}c{}", "g".repeat(25), "g".repeat(4));
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit militia\nname Militia\nstrength 2\nmoves 10\nprice 4\nupkeep 1\nenter grass 2, city 1\n\
                 unit levy\nname Levy\nstrength 1\nmoves 10\nenter grass 2, city 1\n";
    let cities = "city 5 5\nname Redhold\nside red\nincome 30\ngarrison militia 4\n\
                  city 5 20\nname Waste\ngarrison levy\n\
                  city 25 25\nname Bluemoor\nside blue\ngarrison levy\n";
    let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
    let game = Game::from_scenario(Scenario { map, assets: None, warnings });
    let mut s = Setup::solo(&game.map, None, "steady");
    s.set_players("red=steady,blue=passive").unwrap();
    let mut game = game.with_setup(s);
    for _ in 0..8 {
        agents::play_turn(&mut game, &mut Planner::new(STEADY));
        if game.map.city_at(WASTE).unwrap().side == Side::Red {
            return;
        }
        game.apply(Order::EndTurn).unwrap();
    }
    panic!("the waste is still nobody's: {} wait in Redhold", game.map.units_at(Hex::new(5, 5)).len());
}

const WASTE: Hex = Hex::new(5, 20);

/// A planner that counts the build orders it gives, by round and city.
struct Counting {
    inner: Planner,
    most: usize,
    builds: std::collections::HashMap<(u32, hexlords::state::CityId), usize>,
}

impl agents::Agent for Counting {
    fn next_order(&mut self, game: &Game, side: Side) -> Order {
        let order = self.inner.next_order(game, side);
        if let Order::Build { city, .. } = &order {
            let n = self.builds.entry((game.turn(), *city)).or_default();
            *n += 1;
            self.most = self.most.max(*n);
        }
        order
    }

    fn refused(&mut self, order: &Order, why: &str) {
        self.inner.refused(order, why);
    }
}

/// Late, with its upkeep tight, a city building what it would send home was
/// stopped; stopped, the upkeep was not tight, and the same city started it
/// again; and so on to the turn's cap: four thousand build orders a game for
/// one city, most of a saved game's steps. A city's work is set a few times
/// a turn at most.
#[test]
fn a_citys_work_is_not_started_and_stopped_over_and_over() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/maps/continent");
    let (game, _) = Game::load(&dir).unwrap();
    let mut setup = Setup::solo(&game.map, None, "steady");
    setup.set_players("red=steady,blue=steady,green=steady,yellow=steady").unwrap();
    (setup.mode, setup.fog, setup.seed) = (hexlords::setup::Mode::Turns, Fog::On, 5);
    let mut game = game.with_setup(setup);
    let mut players: Vec<(Side, Counting)> = game
        .setup()
        .seats
        .iter()
        .map(|s| (s.side, Counting { inner: Planner::new(STEADY), most: 0, builds: Default::default() }))
        .collect();
    while game.turn() <= 60 && game.winner().is_none() {
        let side = game.player();
        let Some((_, agent)) = players.iter_mut().find(|(s, _)| *s == side) else { break };
        agents::play_turn(&mut game, agent);
    }
    let most = players.iter().map(|(_, c)| c.most).max().unwrap_or(0);
    assert!(most <= 4, "a city's work set {most} times in one turn");
}

/// The novice is the beginners' player (the owner, 2026-11-27): it loses to
/// the steady planner, playing the same side on the same map.
#[test]
fn the_novice_loses_to_the_steady() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/maps/continent");
    let mut steady = 0;
    let mut novice = 0;
    for (seed, players) in [(1, "red=novice,blue=steady"), (2, "red=steady,blue=novice"), (3, "red=novice,blue=steady")]
    {
        let (game, _) = Game::load(&dir).unwrap();
        let mut setup = Setup::solo(&game.map, None, "passive");
        setup.set_players(players).unwrap();
        (setup.mode, setup.seed) = (hexlords::setup::Mode::Rounds, seed);
        let mut game = game.with_setup(setup);
        let outcome = headless::play(&mut game, 80, &mut |_, _| {}).unwrap();
        let cities = |side: &str| {
            let who = if players.starts_with(&format!("red={side}")) { Side::Red } else { Side::Blue };
            outcome.standing.iter().find(|(s, ..)| *s == who).map_or(0, |(_, c, _)| *c)
        };
        steady += cities("steady");
        novice += cities("novice");
    }
    assert!(novice < steady, "novice {novice} cities, steady {steady}");
}
