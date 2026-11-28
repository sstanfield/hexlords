//! What a review of the planner found (2026-11-27), each held to: in rounds,
//! nothing moves while orders are given, so a city it sent defenders to,
//! or a target it sent a stack at, looked as it was, and order after order
//! went to it; a ship counted room on a hex a unit too many, and the game
//! refused the same order every turn.

use hexlords::agents;
use hexlords::game::Game;
use hexlords::headless;
use hexlords::planner::{Planner, STEADY, Style};
use hexlords::setup::{Mode, Setup};
use hexlords::state::scenario::{self, Scenario};
use hexlords::state::{Hex, Side, UnitId};

/// 30 x 30 grass: red's Redhold at (5, 5), blue's Bluemoor far off at
/// (25, 25); `red` is the rest of Redhold's record. Red's militia go 10, two
/// hexes of grass a point each.
fn field(red: &str, mode: Mode) -> Game {
    field_with(red, "", mode)
}

/// [`field`], with `more` cities (records, each on a hex of its own).
fn field_with(red: &str, more: &str, mode: Mode) -> Game {
    let mut rows = vec!["g".repeat(30); 30];
    rows[5] = format!("{}c{}", "g".repeat(5), "g".repeat(24));
    rows[25] = format!("{}c{}", "g".repeat(25), "g".repeat(4));
    for line in more.lines().filter(|l| l.starts_with("city ")) {
        let at: Vec<usize> = line.split_whitespace().skip(1).filter_map(|w| w.parse().ok()).collect();
        rows[at[0]].replace_range(at[1]..at[1] + 1, "c");
    }
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit militia\nname Militia\nstrength 2\nmoves 10\nprice 4\nupkeep 1\nenter grass 2, city 1\n\
                 unit levy\nname Levy\nstrength 1\nmoves 10\nenter grass 2, city 1\n\
                 unit captain\nname Captain\nstrength 2\nmoves 20\ncommander 1\nenter grass 2, city 1\n\
                 unit giants\nname Giants\nstrength 9\nmoves 10\nenter grass 2, city 1\n";
    let cities = format!(
        "city 5 5\nname Redhold\nside red\nincome 30\nproduce militia 1\n{red}\
         city 25 25\nname Bluemoor\nside blue\ngarrison levy\n{more}"
    );
    let (map, warnings) = scenario::parse(&terrain, Some(units), Some(&cities)).unwrap();
    let game = Game::from_scenario(Scenario { map, assets: None, warnings });
    let mut s = Setup::solo(&game.map, None, "steady");
    s.set_players("red=steady,blue=passive").unwrap();
    s.mode = mode;
    game.with_setup(s)
}

fn place(game: &mut Game, side: Side, kind: &str, at: Hex, n: usize) {
    let kind = game.map.units().kind_named(kind).unwrap();
    for _ in 0..n {
        let id = game.map.new_unit_of(side, kind).unwrap();
        game.map.place_unit(id, at).unwrap();
    }
}

/// The hexes red's units sent to `to` this round set off from.
fn sent_from(game: &Game, to: Hex) -> Vec<Hex> {
    let mut from: Vec<Hex> =
        game.joining(Side::Red, to).iter().filter_map(|id| game.map.units().get(*id)).map(|u| u.pos()).collect();
    from.sort_by_key(|h| (h.row, h.col));
    from.dedup();
    from
}

#[test]
fn in_rounds_one_stack_goes_for_a_target_not_every_stack_that_could() {
    // A lone blue levy in the field, and three stacks of red militia, each
    // enough for it, around it.
    let mut game = field("garrison militia\n", Mode::Rounds);
    let levy = Hex::new(12, 12);
    place(&mut game, Side::Blue, "levy", levy, 1);
    for at in [Hex::new(12, 9), Hex::new(9, 12), Hex::new(14, 14)] {
        place(&mut game, Side::Red, "militia", at, 2);
    }
    agents::play_turn(&mut game, &mut Planner::new(STEADY));
    let from = sent_from(&game, levy);
    assert_eq!(from.len(), 1, "one stack goes for the levy, not each of them: {from:?}");
}

#[test]
fn a_threatened_city_is_sent_what_it_lacks_and_room_is_left_for() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // Redhold holds a levy; eight blue militia five hexes off; twelve
        // red militia in reach, on three hexes.
        let mut game = field("garrison levy\n", mode);
        let redhold = Hex::new(5, 5);
        place(&mut game, Side::Blue, "militia", Hex::new(5, 10), 8);
        for at in [Hex::new(3, 3), Hex::new(8, 4), Hex::new(7, 7)] {
            place(&mut game, Side::Red, "militia", at, 4);
        }
        agents::play_turn(&mut game, &mut Planner::new(STEADY));
        // In rounds those sent are on their way; in turns, there.
        let there = game.map.units_at(redhold).len() + game.joining(Side::Red, redhold).len();
        assert!(there <= 8, "{mode:?}: {there} for a city that holds eight");
        assert!(there >= 2, "{mode:?}: it was sent defenders ({there})");
    }
}

/// Red's land in the west (columns 0 to 7) with Redhold and Redport; the
/// sea; the east (columns 20 to 29) with Farport, red's, on its shore, and
/// blue's Bluemoor inland. Red's transport carries four.
fn across(mode: Mode) -> Game {
    let mut rows = vec!["w".repeat(30); 30];
    for row in rows.iter_mut().take(25).skip(5) {
        *row = format!("{}{}{}", "g".repeat(8), "w".repeat(12), "g".repeat(10));
    }
    rows[15] = format!("gggcgggc{}cggggggcgg", "w".repeat(12));
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit soldiers\nname Soldiers\nstrength 3\nmoves 12\nprice 6\nupkeep 1\nenter grass 2, city 1\n\
                 unit transport\nname Transport\nstrength 1\nmoves 16\nprice 8\nupkeep 1\ntravels sea\ncarries 4\n\
                 enter water 2, city 2\n\
                 unit captain\nname Captain\nstrength 2\nmoves 12\ncommander 1\nenter grass 2, city 1\n";
    let cities = "city 15 3\nname Redhold\nside red\nincome 30\ngarrison soldiers 2\n\
                  city 15 7\nname Redport\nside red\nincome 20\ngarrison soldiers\n\
                  city 15 20\nname Farport\nside red\nincome 10\ngarrison soldiers 4\n\
                  city 15 27\nname Bluemoor\nside blue\nincome 10\ngarrison soldiers 3\n";
    let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
    let game = Game::from_scenario(Scenario { map, assets: None, warnings });
    let mut setup = Setup::solo(&game.map, None, "passive");
    setup.set_players("red=steady,blue=passive").unwrap();
    (setup.mode, setup.gold) = (mode, 60);
    game.with_setup(setup)
}

#[test]
fn a_ship_counts_itself_in_the_room_of_a_port_it_sails_into() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // A loaded ship near Farport, which holds four: four and four and
        // the ship are nine, a unit too many.
        let mut game = across(mode);
        let sea = Hex::new(15, 17);
        place(&mut game, Side::Red, "transport", sea, 1);
        place(&mut game, Side::Red, "soldiers", sea, 4);
        let mut log = Vec::new();
        headless::play(&mut game, 3, &mut |_, line| log.push(line.to_string())).unwrap();
        let refused: Vec<&String> = log.iter().filter(|l| l.starts_with("refused")).collect();
        assert!(refused.is_empty(), "{mode:?}: {refused:#?}");
    }
}

#[test]
fn a_commander_left_alone_where_it_would_be_beaten_goes_home() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // Red's captain alone in the field, four blue militia near it.
        let mut game = field("garrison militia\n", mode);
        let (redhold, at) = (Hex::new(5, 5), Hex::new(10, 10));
        place(&mut game, Side::Red, "captain", at, 1);
        place(&mut game, Side::Blue, "militia", Hex::new(13, 13), 4);
        agents::play_turn(&mut game, &mut Planner::new(STEADY));
        let captain = game.map.units().of_side(Side::Red).find(|u| game.map.is_commander(u.id())).unwrap();
        let goes = if mode == Mode::Rounds { captain.route.last().copied() } else { Some(captain.pos()) };
        assert_eq!(goes, Some(redhold), "{mode:?}: the captain goes home, not waits for its army there");
    }
}

#[test]
fn a_rich_side_raises_the_walls_of_a_city_in_danger() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // Redhold held by four militia, three blue militia near: no need,
        // but gold it has no other use for.
        let mut game = field("garrison militia 4\n", mode);
        place(&mut game, Side::Blue, "militia", Hex::new(5, 10), 3);
        let mut setup = game.setup().clone();
        setup.gold = 3000;
        let mut game = game.with_setup(setup);
        let before = game.map.city_at(Hex::new(5, 5)).unwrap().walls;
        agents::play_turn(&mut game, &mut Planner::new(STEADY));
        let after = game.map.city_at(Hex::new(5, 5)).unwrap().walls;
        assert_eq!(after, before + 1, "{mode:?}: the walls go up a level");
    }
}

#[test]
fn the_reach_of_one_search_is_where_a_way_is_found() {
    // (The planner asks `known_reach` once for its targets, and
    // `known_step_toward` only for those in it: the two must agree.)
    let game = across(Mode::Turns);
    let unit = game.map.units().of_side(Side::Red).next().unwrap();
    let sight = game.sight(Side::Red);
    let reach = game.known_reach(unit, &sight);
    let cols = usize::from(game.map.cols());
    let mut ways = 0;
    for row in 0..game.map.rows() {
        for col in 0..game.map.cols() {
            let hex = Hex::new(row, col);
            if hex == unit.pos() {
                continue;
            }
            let way = game.known_step_toward(unit, hex, &|_| true, &sight).is_some();
            let reached = reach[usize::from(row) * cols + usize::from(col)];
            // (A way needs a step it can pay for this turn, so it is in the
            // reach; the reach may hold hexes it can get to only later.)
            assert!(!way || reached, "{hex}: a way, but not in the reach");
            ways += usize::from(way);
        }
    }
    assert!(ways > 50 && !reach[15 * cols + 27], "it walks its land, and has no way across the water");
}

#[test]
fn stacks_near_each_other_go_on_as_one() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // Three militia and five, two hexes apart, far from anyone.
        let mut game = field("garrison militia\n", mode);
        let (three, five) = (Hex::new(14, 12), Hex::new(14, 14));
        place(&mut game, Side::Red, "militia", three, 3);
        place(&mut game, Side::Red, "militia", five, 5);
        let mut log = Vec::new();
        headless::play(&mut game, 2, &mut |_, line| log.push(line.to_string())).unwrap();
        let mut hexes: Vec<Hex> = game
            .map
            .units()
            .of_side(Side::Red)
            .filter(|u| game.map.contains(u.pos()) && game.map.city_at(u.pos()).is_none())
            .map(|u| u.pos())
            .collect();
        hexes.sort_by_key(|h| (h.row, h.col));
        hexes.dedup();
        assert_eq!(hexes.len(), 1, "{mode:?}: the eight in the field go as one stack: {hexes:?}\n{}", log.join("\n"));
    }
}

#[test]
fn a_stack_goes_for_the_city_another_of_its_stacks_goes_for() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // Two neutral cities, each held by three militia behind walls: A's
        // three militia are nearest Northwick, B's nearest Southwick, which
        // is not six hexes nearer to them than Northwick.
        let mut rows = vec!["g".repeat(30); 30];
        let put = |rows: &mut Vec<String>, r: usize, c: usize| rows[r].replace_range(c..c + 1, "c");
        put(&mut rows, 5, 5);
        put(&mut rows, 25, 25);
        let (north, south) = (Hex::new(10, 20), Hex::new(20, 12));
        put(&mut rows, 10, 20);
        put(&mut rows, 20, 12);
        let terrain = format!("30\n30\n{}\n", rows.join("\n"));
        let units = "unit militia\nname Militia\nstrength 2\nmoves 10\nprice 4\nupkeep 1\nenter grass 2, city 1\n";
        let cities = "city 5 5\nname Redhold\nside red\nincome 30\ngarrison militia\n\
                      city 25 25\nname Bluemoor\nside blue\nwalls 5\ngarrison militia 8\n\
                      city 10 20\nname Northwick\nwalls 2\ngarrison militia 3\n\
                      city 20 12\nname Southwick\nwalls 2\ngarrison militia 3\n";
        let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
        let game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let mut s = Setup::solo(&game.map, None, "steady");
        s.set_players("red=steady,blue=passive").unwrap();
        s.mode = mode;
        let mut game = game.with_setup(s);
        let (a, b) = (Hex::new(10, 13), Hex::new(16, 12));
        place(&mut game, Side::Red, "militia", a, 3);
        place(&mut game, Side::Red, "militia", b, 3);
        let first_b = game.map.units_at(b)[0];
        agents::play_turn(&mut game, &mut Planner::new(STEADY));
        let unit = game.map.units().get(first_b).unwrap();
        let goes = if mode == Mode::Rounds { *unit.route.last().unwrap_or(&unit.pos()) } else { unit.pos() };
        assert!(
            goes.distance(north) < b.distance(north) && goes.distance(south) >= b.distance(south),
            "{mode:?}: B goes toward Northwick with A, not to Southwick alone: to {goes}"
        );
    }
}

#[test]
fn with_no_threat_the_weakest_keep_the_city_and_the_strong_march() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // Redhold, its capital (two stay), with a levy and four militia;
        // nobody near.
        // (Redhold not its capital: Redcap, which builds captains, is.)
        let mut game = field_with(
            "garrison levy\ngarrison militia 4\n",
            "city 25 5\nname Redcap\nside red\nproduce captain 3\ngarrison militia\n",
            mode,
        );
        let redhold = Hex::new(5, 5);
        // (Past the opening, when a city keeps its garrison.)
        agents::play_turn(&mut game, &mut Planner::new(Style { opening: 0, ..STEADY }));
        let levy = game.map.units().kind_named("levy");
        let levies: Vec<Hex> = game
            .map
            .units()
            .of_side(Side::Red)
            .filter(|u| u.kind == levy)
            .map(|u| *u.route.last().unwrap_or(&u.pos()))
            .collect();
        assert_eq!(levies, vec![redhold], "{mode:?}: the levy stays home");
        let out = game
            .map
            .units()
            .of_side(Side::Red)
            .filter(|u| u.kind != levy && u.route.last().copied().unwrap_or(u.pos()) != redhold)
            .count();
        assert!(out >= 3, "{mode:?}: three militia go out ({out})");
    }
}

#[test]
fn in_the_opening_the_starting_army_takes_the_field_whole() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // Redhold with four militia (its capital is Redcap, which builds
        // captains); nobody near.
        let mut game = field_with(
            "garrison militia 4\n",
            "city 25 5\nname Redcap\nside red\nproduce captain 3\ngarrison militia\n",
            mode,
        );
        let redhold = Hex::new(5, 5);
        agents::play_turn(&mut game, &mut Planner::new(STEADY));
        let home = game
            .map
            .units()
            .of_side(Side::Red)
            .filter(|u| u.route.last().copied().unwrap_or(u.pos()) == redhold)
            .count();
        assert_eq!(home, 0, "{mode:?}: all four go out, and what Redhold builds keeps it");
    }
}

#[test]
fn under_fog_a_city_near_the_enemy_keeps_four() {
    for (mode, fog) in [(Mode::Turns, true), (Mode::Rounds, true), (Mode::Turns, false)] {
        // Redhold with seven militia, blue's Bluegate twelve hexes off:
        // nothing seen coming.
        let mut rows = vec!["g".repeat(30); 30];
        rows[5].replace_range(5..6, "c");
        rows[5].replace_range(17..18, "c");
        let terrain = format!("30\n30\n{}\n", rows.join("\n"));
        let units = "unit militia\nname Militia\nstrength 2\nmoves 10\nprice 4\nupkeep 1\nenter grass 2, city 1\n";
        let cities = "city 5 5\nname Redhold\nside red\nincome 30\ngarrison militia 7\n\
                      city 5 17\nname Bluegate\nside blue\nwalls 5\ngarrison militia 8\n";
        let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
        let game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let mut s = Setup::solo(&game.map, None, "steady");
        s.set_players("red=steady,blue=passive").unwrap();
        s.mode = mode;
        if fog {
            s.fog = hexlords::setup::Fog::On;
        }
        let mut game = game.with_setup(s);
        let redhold = Hex::new(5, 5);
        agents::play_turn(&mut game, &mut Planner::new(Style { opening: 0, ..STEADY }));
        let home = game
            .map
            .units()
            .of_side(Side::Red)
            .filter(|u| u.route.last().copied().unwrap_or(u.pos()) == redhold)
            .count();
        if fog {
            assert!(home >= 4, "{mode:?}: four stay, under fog ({home})");
        } else {
            assert!(home < 4, "{mode:?}: without fog it sees what comes: its usual two ({home})");
        }
    }
}

#[test]
fn under_fog_a_city_across_the_water_from_the_enemy_is_no_border_city() {
    for (mode, strait) in [(Mode::Turns, true), (Mode::Rounds, true), (Mode::Turns, false)] {
        // As above, under fog, and a strait between Redhold and Bluegate
        // (column 11, no bridge); Millford, nobody's, far south of Redhold
        // (out of the frontier's reach), for what is free to go for. Across the water, Redhold keeps its usual
        // two (its capital is Redcap, far off: a capital under fog keeps
        // four wherever it is): what comes, comes by ship (white's island cities kept four
        // each, and twenty of its army stayed home). Without the strait,
        // four.
        let mut rows = vec!["g".repeat(30); 30];
        if strait {
            for row in rows.iter_mut() {
                row.replace_range(11..12, "w");
            }
        }
        rows[5].replace_range(5..6, "c");
        rows[5].replace_range(17..18, "c");
        rows[26].replace_range(5..6, "c");
        rows[28].replace_range(28..29, "c");
        let terrain = format!("30\n30\n{}\n", rows.join("\n"));
        let units = "unit militia\nname Militia\nstrength 2\nmoves 10\nprice 4\nupkeep 1\nenter grass 2, city 1\n\
                     unit levy\nname Levy\nstrength 1\nmoves 10\nenter grass 2, city 1\n";
        let cities = "city 5 5\nname Redhold\nside red\nincome 30\ngarrison militia 7\n\
                      city 5 17\nname Bluegate\nside blue\nwalls 5\ngarrison militia 8\n\
                      city 26 5\nname Millford\nincome 10\ngarrison levy\n\
                      city 28 28\nname Redcap\nside red\ncapital red\ngarrison militia\n";
        let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
        let game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let mut s = Setup::solo(&game.map, None, "steady");
        s.set_players("red=steady,blue=passive").unwrap();
        s.mode = mode;
        s.fog = hexlords::setup::Fog::On;
        let mut game = game.with_setup(s);
        let redhold = Hex::new(5, 5);
        agents::play_turn(&mut game, &mut Planner::new(Style { opening: 0, ..STEADY }));
        let home = game
            .map
            .units()
            .of_side(Side::Red)
            .filter(|u| u.route.last().copied().unwrap_or(u.pos()) == redhold)
            .count();
        if strait {
            assert!(home < 4, "{mode:?}: across the water, its usual two ({home})");
        } else {
            assert!(home >= 4, "{mode:?}: by land, four ({home})");
        }
    }
}

#[test]
fn a_city_it_could_not_hold_is_not_fed_its_army_one_stack_at_a_time() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // Red holds six cities; Eastwick, not its capital, a levy, with
        // eight blue giants five hexes off; three red militia near, who
        // could not hold it with all of them.
        let mut rows = vec!["g".repeat(30); 30];
        let at = [(5, 5), (5, 15), (25, 5), (25, 9), (20, 5), (15, 2)];
        for (r, c) in at {
            rows[r].replace_range(c..c + 1, "c");
        }
        rows[28].replace_range(28..29, "c");
        let terrain = format!("30\n30\n{}\n", rows.join("\n"));
        let units = "unit militia\nname Militia\nstrength 2\nmoves 10\nprice 4\nupkeep 1\nenter grass 2, city 1\n\
                     unit levy\nname Levy\nstrength 1\nmoves 10\nenter grass 2, city 1\n\
                     unit giants\nname Giants\nstrength 9\nmoves 10\nenter grass 2, city 1\n";
        let mut cities = String::new();
        for (i, (r, c)) in at.iter().enumerate() {
            cities.push_str(&format!("city {r} {c}\nname Red{i}\nside red\nincome 10\ngarrison levy\n"));
        }
        cities.push_str("city 28 28\nname Bluemoor\nside blue\ngarrison levy\n");
        let (map, warnings) = scenario::parse(&terrain, Some(units), Some(&cities)).unwrap();
        let game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let mut setup = Setup::solo(&game.map, None, "steady");
        setup.set_players("red=steady,blue=passive").unwrap();
        setup.mode = mode;
        let mut game = game.with_setup(setup);
        let eastwick = Hex::new(5, 15);
        place(&mut game, Side::Blue, "giants", Hex::new(5, 20), 8);
        place(&mut game, Side::Red, "militia", Hex::new(8, 14), 3);
        agents::play_turn(&mut game, &mut Planner::new(Style { opening: 0, ..STEADY }));
        let militia = game.map.units().kind_named("militia");
        let sent = game
            .map
            .units()
            .of_side(Side::Red)
            .filter(|u| u.kind == militia && u.route.last().copied().unwrap_or(u.pos()) == eastwick)
            .count();
        assert_eq!(sent, 0, "{mode:?}: the militia stay out of it");
    }
}

#[test]
fn in_turns_a_strong_unit_changes_places_with_a_full_stack_s_weakest() {
    // A full stack of eight levies, and a giant by itself two hexes off,
    // nobody near: the giant goes in, a levy comes out.
    let mut game = field("garrison militia\n", Mode::Turns);
    let (full, lone) = (Hex::new(12, 14), Hex::new(12, 12));
    place(&mut game, Side::Red, "levy", full, 8);
    place(&mut game, Side::Red, "giants", lone, 1);
    agents::play_turn(&mut game, &mut Planner::new(Style { opening: 0, ..STEADY }));
    let giants = game.map.units().kind_named("giants");
    let levy = game.map.units().kind_named("levy");
    let giant = game.map.units().of_side(Side::Red).find(|u| u.kind == giants).unwrap();
    let with = game
        .map
        .units_at(giant.pos())
        .iter()
        .filter(|id| game.map.units().get(**id).is_some_and(|u| u.kind == levy))
        .count();
    assert_eq!(with, 7, "the giant is with seven of the levies, at {}", giant.pos());
}

/// Red's land west (columns 0 to 7) with Redport, the sea, and the east
/// (columns 20 to 29) with nobody's Eastwick on its shore (two soldiers
/// behind walls) and blue's Bluemoor inland; a red transport beside
/// Eastwick with two soldiers aboard; with `guard`, six blue soldiers near
/// the shore.
fn landing(mode: Mode, guard: bool) -> (Game, Vec<UnitId>) {
    let mut rows = vec!["w".repeat(30); 30];
    for row in rows.iter_mut().take(25).skip(5) {
        *row = format!("{}{}{}", "g".repeat(8), "w".repeat(12), "g".repeat(10));
    }
    rows[15].replace_range(7..8, "c");
    rows[8].replace_range(20..21, "c");
    rows[15].replace_range(27..28, "c");
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit soldiers\nname Soldiers\nstrength 3\nmoves 12\nprice 6\nupkeep 1\nenter grass 2, city 1\n\
                 unit transport\nname Transport\nstrength 1\nmoves 16\nprice 8\nupkeep 1\ntravels sea\ncarries 4\n\
                 enter water 2, city 2\n";
    let cities = "city 15 7\nname Redport\nside red\nincome 20\ngarrison soldiers 2\n\
                  city 8 20\nname Eastwick\nwalls 2\ngarrison soldiers 2\n\
                  city 15 27\nname Bluemoor\nside blue\nwalls 5\ngarrison soldiers 8\n";
    let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
    let game = Game::from_scenario(Scenario { map, assets: None, warnings });
    let mut setup = Setup::solo(&game.map, None, "passive");
    setup.set_players("red=steady,blue=passive").unwrap();
    (setup.mode, setup.gold) = (mode, 0);
    let mut game = game.with_setup(setup);
    let sea = Hex::new(8, 19);
    place(&mut game, Side::Red, "transport", sea, 1);
    place(&mut game, Side::Red, "soldiers", sea, 2);
    if guard {
        place(&mut game, Side::Blue, "soldiers", Hex::new(9, 23), 6);
    }
    let riders = game
        .map
        .units_at(sea)
        .iter()
        .copied()
        .filter(|id| game.map.travel(*id) == hexlords::state::Travel::Land)
        .collect();
    (game, riders)
}

#[test]
fn a_landing_too_weak_for_what_could_come_waits_offshore() {
    for mode in [Mode::Turns, Mode::Rounds] {
        let ashore = |game: &Game, riders: &[UnitId]| {
            riders.iter().filter_map(|id| game.map.units().get(*id)).any(|u| {
                let goes = if mode == Mode::Rounds { u.route.last().copied().unwrap_or(u.pos()) } else { u.pos() };
                !game.map.open_water(goes)
            })
        };
        let (mut game, riders) = landing(mode, true);
        agents::play_turn(&mut game, &mut Planner::new(Style { opening: 0, ..STEADY }));
        assert!(!ashore(&game, &riders), "{mode:?}: six blue soldiers could come to the shore: they wait");
        let (mut game, riders) = landing(mode, false);
        agents::play_turn(&mut game, &mut Planner::new(Style { opening: 0, ..STEADY }));
        assert!(ashore(&game, &riders), "{mode:?}: nobody near: they land");
    }
}

#[test]
fn an_empty_ship_far_from_the_land_across_goes_to_load_at_the_port_nearest_it() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // Red's long land in the west with Northport and, far south,
        // Southport, where an empty transport is; across the sea in the
        // north east, nobody's Farhold.
        let mut rows = vec!["w".repeat(30); 30];
        for (r, row) in rows.iter_mut().enumerate() {
            row.replace_range(0..8, &"g".repeat(8));
            if r < 8 {
                row.replace_range(20..30, &"g".repeat(10));
            }
        }
        rows[2].replace_range(7..8, "c");
        rows[27].replace_range(7..8, "c");
        rows[3].replace_range(24..25, "c");
        rows[5].replace_range(28..29, "c");
        rows[15].replace_range(2..3, "c");
        let terrain = format!("30\n30\n{}\n", rows.join("\n"));
        let units = "unit soldiers\nname Soldiers\nstrength 3\nmoves 12\nprice 6\nupkeep 1\nenter grass 2, city 1\n\
                     unit transport\nname Transport\nstrength 1\nmoves 16\nprice 8\nupkeep 1\ntravels sea\ncarries 4\n\
                     enter water 2, city 2\n";
        let cities = "city 2 7\nname Northport\nside red\nincome 20\ngarrison soldiers 2\n\
                      city 27 7\nname Southport\nside red\nincome 20\n\
                      city 15 2\nname Redhold\nside red\nincome 20\ngarrison soldiers 3\n\
                      city 3 24\nname Farhold\ngarrison soldiers\n\
                      city 5 28\nname Bluemoor\nside blue\nwalls 5\ngarrison soldiers 8\n";
        let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
        let game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let mut setup = Setup::solo(&game.map, None, "passive");
        setup.set_players("red=steady,blue=passive").unwrap();
        setup.mode = mode;
        let mut game = game.with_setup(setup);
        let south = Hex::new(27, 7);
        place(&mut game, Side::Red, "transport", south, 1);
        let ship = game.map.units_at(south)[0];
        agents::play_turn(&mut game, &mut Planner::new(Style { opening: 0, ..STEADY }));
        let unit = game.map.units().get(ship).unwrap();
        let goes = if mode == Mode::Rounds { unit.route.last().copied().unwrap_or(unit.pos()) } else { unit.pos() };
        assert!(goes.row < 25, "{mode:?}: the ship sails north, to load at Northport: to {goes}");
    }
}

#[test]
fn a_commander_does_not_sail_with_a_landing_of_two() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // Red's land west with Redport, the sea, and nobody's Eastwick across
        // (two behind walls) with blue's Bluemoor inland: in Redport a
        // transport, three soldiers (one keeps the city) and a captain. The
        // ship sails with two after its wait; the captain stays.
        let mut rows = vec!["w".repeat(30); 30];
        for row in rows.iter_mut().take(25).skip(5) {
            *row = format!("{}{}{}", "g".repeat(8), "w".repeat(12), "g".repeat(10));
        }
        rows[15].replace_range(7..8, "c");
        rows[8].replace_range(20..21, "c");
        rows[15].replace_range(27..28, "c");
        rows[20].replace_range(3..4, "c");
        let terrain = format!("30\n30\n{}\n", rows.join("\n"));
        let units = "unit soldiers\nname Soldiers\nstrength 3\nmoves 12\nprice 6\nupkeep 1\nenter grass 2, city 1\n\
                     unit transport\nname Transport\nstrength 1\nmoves 16\nprice 8\nupkeep 1\ntravels sea\ncarries 4\n\
                     enter water 2, city 2\n\
                     unit captain\nname Captain\nstrength 2\nmoves 12\ncommander 1\nenter grass 2, city 1\n";
        let cities = "city 15 7\nname Redport\nside red\nincome 20\n\
                      city 20 3\nname Redcap\nside red\nincome 10\nproduce captain 6\n\
                      city 8 20\nname Eastwick\nwalls 2\ngarrison soldiers 2\n\
                      city 15 27\nname Bluemoor\nside blue\nwalls 5\ngarrison soldiers 8\n";
        let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
        let game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let mut setup = Setup::solo(&game.map, None, "passive");
        setup.set_players("red=steady,blue=passive").unwrap();
        (setup.mode, setup.gold) = (mode, 0);
        let mut game = game.with_setup(setup);
        let port = Hex::new(15, 7);
        place(&mut game, Side::Red, "transport", port, 1);
        place(&mut game, Side::Red, "soldiers", port, 3);
        place(&mut game, Side::Red, "captain", port, 1);
        let captain = game.map.units_at(port).iter().copied().find(|id| game.map.is_commander(*id)).unwrap();
        let ship = game.map.units_at(port)[0];
        let name = |id: UnitId| format!("{}.{}.{} moves", "red", id.index, id.generation);
        let (ship_moves, captain_moves) = (name(ship), name(captain));
        let mut log = Vec::new();
        headless::play(&mut game, 8, &mut |_, line| log.push(line.to_string())).unwrap();
        let sailed = log.iter().any(|l| l.starts_with(&ship_moves));
        // (Carried, a unit moves for nothing.)
        let at_sea = log.iter().any(|l| l.starts_with(&captain_moves) && l.ends_with("for 0"));
        assert!(sailed, "{mode:?}: the ship sails");
        assert!(!at_sea, "{mode:?}: the captain stays with the army");
    }
}

#[test]
fn ships_go_for_land_the_sea_joins_not_an_island_in_a_lake() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // Red's land with Redport on the sea; a rich city on an island in a
        // lake near it, which no ship of the sea can reach; and Seaholm,
        // poorer, across the sea.
        let mut rows = vec!["g".repeat(30); 30];
        for row in rows.iter_mut().take(11).skip(2) {
            row.replace_range(2..11, &"w".repeat(9));
        }
        rows[6].replace_range(6..7, "c");
        for row in rows.iter_mut().skip(14) {
            row.replace_range(12..30, &"w".repeat(18));
        }
        for row in rows.iter_mut().take(28).skip(22) {
            row.replace_range(22..28, &"g".repeat(6));
        }
        rows[24].replace_range(24..25, "c");
        rows[16].replace_range(11..12, "c");
        rows[26].replace_range(26..27, "c");
        let terrain = format!("30\n30\n{}\n", rows.join("\n"));
        let units = "unit soldiers\nname Soldiers\nstrength 3\nmoves 12\nprice 6\nupkeep 1\nenter grass 2, city 1\n\
                     unit transport\nname Transport\nstrength 1\nmoves 16\nprice 8\nupkeep 1\ntravels sea\ncarries 4\n\
                     enter water 2, city 2\n";
        let cities = "city 16 11\nname Redport\nside red\nincome 20\n\
                      city 6 6\nname Lakeholm\nincome 40\ngarrison soldiers\n\
                      city 24 24\nname Seaholm\nincome 10\ngarrison soldiers\n\
                      city 26 26\nname Bluemoor\nside blue\nwalls 5\ngarrison soldiers 8\n";
        let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
        let game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let mut setup = Setup::solo(&game.map, None, "passive");
        setup.set_players("red=steady,blue=passive").unwrap();
        (setup.mode, setup.gold) = (mode, 0);
        let mut game = game.with_setup(setup);
        let port = Hex::new(16, 11);
        place(&mut game, Side::Red, "transport", port, 1);
        place(&mut game, Side::Red, "soldiers", port, 4);
        let ship = game.map.units_at(port)[0];
        let ship_moves = format!("red.{}.{} moves", ship.index, ship.generation);
        let mut log = Vec::new();
        headless::play(&mut game, 6, &mut |_, line| log.push(line.to_string())).unwrap();
        assert!(log.iter().any(|l| l.starts_with(&ship_moves)), "{mode:?}: the ship sails, for Seaholm");
    }
}

#[test]
fn in_rounds_two_ships_on_one_hex_each_sail_with_their_own() {
    // Two transports at sea far from the shore across, six soldiers aboard
    // them (a hex holds eight, the ships too): each ship sails with its own,
    // no rider given to both (in rounds nothing moves while orders are
    // given, and the second ship took the first's riders).
    let (mut game, _) = landing(Mode::Rounds, false);
    let (old, sea) = (Hex::new(8, 19), Hex::new(16, 10));
    let all: Vec<UnitId> = game.map.units_at(old).to_vec();
    for id in all {
        game.map.move_unit(id, sea).unwrap();
    }
    place(&mut game, Side::Red, "transport", sea, 1);
    place(&mut game, Side::Red, "soldiers", sea, 4);
    let mut planner = Planner::new(Style { opening: 0, ..STEADY });
    let mut given: Vec<UnitId> = Vec::new();
    for _ in 0..20 {
        let view = game.view_for(Side::Red);
        let order = hexlords::agents::Agent::next_order(&mut planner, &view, Side::Red);
        if let hexlords::orders::Order::Move { units, .. } = &order {
            for id in units {
                assert!(!given.contains(id), "{id:?} is given two orders: {order:?}");
            }
            given.extend(units.iter().copied());
        }
        if order == hexlords::orders::Order::EndTurn || game.apply(order).is_err() {
            break;
        }
    }
}

#[test]
fn two_idle_cities_do_not_both_count_the_same_gold() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // Two cities that build only knights (12 gold, two turns), with 12
        // gold in the treasury and 2 a turn coming: one starts knights; the
        // other would wait for the same gold when done.
        let mut rows = vec!["g".repeat(30); 30];
        for (r, c) in [(5, 5), (5, 9), (25, 25)] {
            rows[r].replace_range(c..c + 1, "c");
        }
        let terrain = format!("30\n30\n{}\n", rows.join("\n"));
        let units = "unit knights\nname Knights\nstrength 7\nmoves 12\nprice 12\nupkeep 1\nenter grass 2, city 1\n\
                     unit levy\nname Levy\nstrength 1\nmoves 10\nenter grass 2, city 1\n";
        let cities = "city 5 5\nname Redhold\nside red\nincome 1\nproduce knights 2\ngarrison levy\n\
                      city 5 9\nname Lowtown\nside red\nincome 1\nproduce knights 2\ngarrison levy\n\
                      city 25 25\nname Bluemoor\nside blue\ngarrison levy\n";
        let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
        let game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let mut setup = Setup::solo(&game.map, None, "passive");
        setup.set_players("red=steady,blue=passive").unwrap();
        (setup.mode, setup.gold) = (mode, 12);
        let mut game = game.with_setup(setup);
        agents::play_turn(&mut game, &mut Planner::new(STEADY));
        let building = game.map.cities().iter().filter(|c| c.side == Side::Red && c.building.is_some()).count();
        assert_eq!(building, 1, "{mode:?}: one city starts knights, not both");
    }
}

#[test]
fn a_commander_stays_out_of_an_attack_its_soldiers_win_without_it() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // Four militia and a captain near a lone blue levy: the militia go.
        let mut game = field("garrison militia\n", mode);
        let (camp, levy) = (Hex::new(12, 8), Hex::new(12, 11));
        place(&mut game, Side::Blue, "levy", levy, 1);
        place(&mut game, Side::Red, "militia", camp, 4);
        place(&mut game, Side::Red, "captain", camp, 1);
        let captain = game.map.units_at(camp).iter().copied().find(|id| game.map.is_commander(*id)).unwrap();
        agents::play_turn(&mut game, &mut Planner::new(Style { opening: 0, ..STEADY }));
        let unit = game.map.units().get(captain).unwrap();
        let goes = if mode == Mode::Rounds { unit.route.last().copied().unwrap_or(unit.pos()) } else { unit.pos() };
        assert_ne!(goes, levy, "{mode:?}: the captain is not risked for a levy");
        let attacked = game.map.units().of_side(Side::Red).any(|u| {
            let goes = if mode == Mode::Rounds { u.route.last().copied().unwrap_or(u.pos()) } else { u.pos() };
            goes == levy
        });
        assert!(attacked, "{mode:?}: the militia go for it");
    }
}

/// A strait: red's Redport in the west, blue's Bluemoor in the east, the
/// sea between; red's warship by Redport. With `prey`, a blue transport
/// with two soldiers aboard in the middle of the strait.
fn strait(mode: Mode, prey: bool) -> Game {
    let mut rows = vec![format!("{}{}{}", "g".repeat(8), "w".repeat(12), "g".repeat(10)); 30];
    rows[15].replace_range(7..8, "c");
    rows[15].replace_range(25..26, "c");
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit soldiers\nname Soldiers\nstrength 3\nmoves 12\nprice 6\nupkeep 1\nenter grass 2, city 1\n\
                 unit transport\nname Transport\nstrength 1\nmoves 16\nprice 8\nupkeep 1\ntravels sea\ncarries 4\n\
                 enter water 2, city 2\n\
                 unit warship\nname Warship\nstrength 6\nmoves 18\nprice 14\nupkeep 1\ntravels sea\ncarries 1\n\
                 enter water 2, city 2\n";
    let cities = "city 15 7\nname Redport\nside red\nincome 40\nproduce warship 2\nproduce transport 2\ngarrison soldiers 2\n\
                  city 15 25\nname Bluemoor\nside blue\nwalls 5\ngarrison soldiers 8\n";
    let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
    let game = Game::from_scenario(Scenario { map, assets: None, warnings });
    let mut setup = Setup::solo(&game.map, None, "passive");
    setup.set_players("red=steady,blue=passive").unwrap();
    (setup.mode, setup.gold) = (mode, 100);
    let mut game = game.with_setup(setup);
    place(&mut game, Side::Red, "warship", Hex::new(15, 8), 1);
    if prey {
        place(&mut game, Side::Blue, "transport", Hex::new(15, 13), 1);
        place(&mut game, Side::Blue, "soldiers", Hex::new(15, 13), 2);
    }
    game
}

#[test]
fn a_warship_goes_for_a_loaded_transport_it_can_reach() {
    for mode in [Mode::Turns, Mode::Rounds] {
        let mut game = strait(mode, true);
        let warship = game.map.units_at(Hex::new(15, 8))[0];
        let rep = agents::play_turn(&mut game, &mut Planner::new(Style { opening: 0, ..STEADY }));
        let attacked = match mode {
            Mode::Turns => rep
                .events
                .iter()
                .any(|e| matches!(e, hexlords::orders::Event::Battle { at, .. } if *at == Hex::new(15, 13))),
            Mode::Rounds => {
                game.map.units().get(warship).and_then(|u| u.route.last().copied()) == Some(Hex::new(15, 13))
            }
        };
        assert!(attacked, "{mode:?}: the warship goes for the transport");
    }
}

#[test]
fn a_side_with_a_ferry_builds_a_warship() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // Red has a transport, and its warship is gone: Redport builds one.
        let mut game = strait(mode, false);
        let warship = game.map.units_at(Hex::new(15, 8))[0];
        game.map.kill_unit(warship);
        place(&mut game, Side::Red, "transport", Hex::new(15, 8), 1);
        let mut p = Planner::new(Style { opening: 0, ..STEADY });
        for _ in 0..10 {
            let view = game.view_for(Side::Red);
            let o = hexlords::agents::Agent::next_order(&mut p, &view, Side::Red);
            println!("ORDER {o:?} -> {:?}", game.apply(o.clone()).map(|_| ()));
            if o == hexlords::orders::Order::EndTurn {
                break;
            }
        }
        let port = game.map.city_at(Hex::new(15, 7)).unwrap();
        let building = port.production().map(|p| p.basename.clone());
        assert_eq!(building.as_deref(), Some("warship"), "{mode:?}");
    }
}

#[test]
fn a_transport_in_its_port_does_not_hold_the_army_standing_there() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // Red's capital is a port, with its army and a transport in it;
        // nobody's Westwick to take on its own land, and blue across the
        // sea (something across, nothing worth the crossing yet). The army
        // marches; it stood still, round after round, "aboard".
        let mut rows = vec![format!("{}{}{}", "g".repeat(10), "w".repeat(10), "g".repeat(10)); 30];
        rows[15].replace_range(9..10, "c");
        rows[15].replace_range(3..4, "c");
        rows[15].replace_range(25..26, "c");
        rows[25].replace_range(5..6, "c");
        let terrain = format!("30\n30\n{}\n", rows.join("\n"));
        let units = "unit soldiers\nname Soldiers\nstrength 3\nmoves 12\nprice 6\nupkeep 1\nenter grass 2, city 1\n\
                     unit transport\nname Transport\nstrength 1\nmoves 16\nprice 8\nupkeep 1\ntravels sea\ncarries 6\n\
                     enter water 2, city 2\n\
                     unit captain\nname Captain\nstrength 2\nmoves 12\ncommander 1\nenter grass 2, city 1\n";
        let cities = "city 15 9\nname Redport\nside red\nincome 20\ngarrison soldiers 4\ngarrison transport\n\
                      city 15 3\nname Westwick\nincome 10\ngarrison soldiers\n\
                      city 25 5\nname Redcap\nside red\nincome 10\nproduce captain 3\ngarrison soldiers\n\
                      city 15 25\nname Bluemoor\nside blue\nwalls 5\ngarrison soldiers 8\n";
        let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
        let game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let mut setup = Setup::solo(&game.map, None, "passive");
        setup.set_players("red=steady,blue=passive").unwrap();
        setup.mode = mode;
        let mut game = game.with_setup(setup);
        let port = Hex::new(15, 9);
        agents::play_turn(&mut game, &mut Planner::new(STEADY));
        let soldiers = game.map.units().kind_named("soldiers");
        let out = game
            .map
            .units()
            .of_side(Side::Red)
            .filter(|u| u.kind == soldiers && u.route.last().copied().unwrap_or(u.pos()) != port)
            .count();
        assert!(out >= 3, "{mode:?}: the army goes for Westwick ({out} of 4)");
    }
}

#[test]
fn a_city_far_along_its_own_coast_is_gone_for_by_sea() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // Red's land is a U: the west edge, the top, the east edge. Its port
        // at the bottom of the west arm, a transport and six soldiers in it;
        // nobody's Farcoast at the bottom of the east arm, seventy steps by
        // land, twenty-two by sea.
        let mut rows = vec![format!("{}{}{}", "g".repeat(4), "w".repeat(22), "g".repeat(4)); 30];
        for row in rows.iter_mut().take(3) {
            *row = "g".repeat(30);
        }
        rows[27].replace_range(3..4, "c");
        rows[27].replace_range(26..27, "c");
        let terrain = format!("30\n30\n{}\n", rows.join("\n"));
        let units = "unit soldiers\nname Soldiers\nstrength 3\nmoves 12\nprice 6\nupkeep 1\nenter grass 2, city 1\n\
                     unit transport\nname Transport\nstrength 1\nmoves 16\nprice 8\nupkeep 1\ntravels sea\ncarries 6\n\
                     enter water 2, city 2\n";
        let cities = "city 27 3\nname Redport\nside red\nincome 20\ngarrison soldiers 6\ngarrison transport\n\
                      city 27 26\nname Farcoast\nincome 20\ngarrison soldiers\n";
        let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
        let game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let mut setup = Setup::solo(&game.map, None, "passive");
        setup.set_players("red=steady").unwrap();
        setup.mode = mode;
        let mut game = game.with_setup(setup);
        let port = Hex::new(27, 3);
        let ship = game
            .map
            .units_at(port)
            .iter()
            .copied()
            .find(|id| game.map.travel(*id) == hexlords::state::Travel::Sea)
            .unwrap();
        let ship_moves = format!("red.{}.{} moves", ship.index, ship.generation);
        let mut log = Vec::new();
        headless::play(&mut game, 8, &mut |_, line| log.push(line.to_string())).unwrap();
        let carried = log.iter().filter(|l| l.ends_with("for 0")).count();
        assert!(log.iter().any(|l| l.starts_with(&ship_moves)) && carried > 0, "{mode:?}: the ship sails with them");
    }
}

#[test]
fn in_the_opening_the_whole_army_marches_and_the_capital_builds_its_garrison() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // Redhold, its capital (it builds a captain), with its captain and
        // four militia; nobody near. The first round they all go, and
        // Redhold builds militia, its quickest; by round five it holds a
        // garrison of its own making (the owner's way: "send the entire
        // opening game stack to the field and then build a garrison").
        let mut game = field("produce captain 3\ngarrison captain\ngarrison militia 4\n", mode);
        let redhold = Hex::new(5, 5);
        let starters: Vec<UnitId> = game.map.units_at(redhold).to_vec();
        agents::play_turn(&mut game, &mut Planner::new(STEADY));
        let home = |game: &Game, id: &UnitId| {
            game.map.units().get(*id).is_some_and(|u| u.route.last().copied().unwrap_or(u.pos()) == redhold)
        };
        assert!(!starters.iter().any(|id| home(&game, id)), "{mode:?}: the starting army takes the field");
        let city = game.map.city_at(redhold).unwrap();
        assert_eq!(city.production().map(|p| p.basename.clone()).as_deref(), Some("militia"), "{mode:?}");
        let mut game = field("produce captain 3\ngarrison captain\ngarrison militia 4\n", mode);
        headless::play(&mut game, 5, &mut |_, _| {}).unwrap();
        let held = game.map.units_at(redhold).iter().filter(|id| id.side == Side::Red).count();
        assert!(held >= 3, "{mode:?}: Redhold holds a garrison it built ({held})");
    }
}

#[test]
fn a_city_behind_a_mountain_wall_is_as_far_as_the_way_round() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // A wall of mountains east of red's stack, open only at the top:
        // Eastford, seven hexes off by the crow, is thirty round the wall;
        // Southford, thirteen off, is thirteen straight down. It goes for
        // Southford (by the crow it went for Eastford, the long way round).
        let mut rows = vec!["g".repeat(30); 30];
        for row in rows.iter_mut().skip(2) {
            row.replace_range(8..9, "m");
        }
        for (r, c) in [(15, 10), (28, 3), (2, 26), (15, 1)] {
            rows[r].replace_range(c..c + 1, "c");
        }
        let terrain = format!("30\n30\n{}\n", rows.join("\n"));
        let units = "unit militia\nname Militia\nstrength 2\nmoves 10\nprice 4\nupkeep 1\nenter grass 2, city 1\n\
                     unit levy\nname Levy\nstrength 1\nmoves 10\nenter grass 2, city 1\n";
        let cities = "city 15 1\nname Redhold\nside red\nincome 10\ngarrison levy\n\
                      city 15 10\nname Eastford\nincome 10\ngarrison levy\n\
                      city 28 3\nname Southford\nincome 10\ngarrison levy\n\
                      city 2 26\nname Bluemoor\nside blue\nwalls 5\ngarrison levy 8\n";
        let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
        let game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let mut setup = Setup::solo(&game.map, None, "passive");
        setup.set_players("red=steady,blue=passive").unwrap();
        setup.mode = mode;
        let mut game = game.with_setup(setup);
        let camp = Hex::new(15, 3);
        place(&mut game, Side::Red, "militia", camp, 4);
        let first = game.map.units_at(camp)[0];
        agents::play_turn(&mut game, &mut Planner::new(Style { opening: 0, ..STEADY }));
        let unit = game.map.units().get(first).unwrap();
        let goes = if mode == Mode::Rounds { unit.route.last().copied().unwrap_or(unit.pos()) } else { unit.pos() };
        assert!(goes.row > camp.row, "{mode:?}: south, for Southford, not north round the wall: to {goes}");
    }
}

#[test]
fn in_turns_a_ship_in_port_does_not_hold_the_army_there() {
    // Redhold on the shore, its transport in port with its captain and four
    // militia; Millford, nobody's, ten hexes east; Bluemoor on an island,
    // across the water. The army goes: it waited
    // in port for the ship, done with by the ships' orders and taken for a
    // stack that had come to it (white's in Alqarin, all game).
    let mut rows = vec!["g".repeat(30); 30];
    for row in rows.iter_mut() {
        row.replace_range(0..2, "ww");
    }
    for row in rows.iter_mut().skip(21) {
        *row = "w".repeat(30);
    }
    for row in rows.iter_mut().skip(24).take(5) {
        row.replace_range(22..29, &"g".repeat(7));
    }
    rows[15].replace_range(2..3, "c");
    rows[15].replace_range(12..13, "c");
    rows[27].replace_range(27..28, "c");
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit militia\nname Militia\nstrength 2\nmoves 10\nprice 4\nupkeep 1\nenter grass 2, city 1\n\
                 unit levy\nname Levy\nstrength 1\nmoves 10\nenter grass 2, city 1\n\
                 unit captain\nname Captain\nstrength 2\nmoves 10\ncommander 1\nenter grass 2, city 1\n\
                 unit transport\nname Transport\nstrength 1\nmoves 16\nprice 8\nupkeep 1\ntravels sea\ncarries 4\n\
                 enter water 2, city 2\n";
    let cities = "city 15 2\nname Redhold\nside red\nincome 30\nproduce militia 1\n\
                  garrison captain\ngarrison militia 4\ngarrison transport\n\
                  city 15 12\nname Millford\nincome 10\ngarrison levy\n\
                  city 27 27\nname Bluemoor\nside blue\nwalls 5\ngarrison levy 8\n";
    let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
    let game = Game::from_scenario(Scenario { map, assets: None, warnings });
    let mut setup = Setup::solo(&game.map, None, "passive");
    setup.set_players("red=steady,blue=passive").unwrap();
    setup.mode = Mode::Turns;
    let mut game = game.with_setup(setup);
    let home = Hex::new(15, 2);
    agents::play_turn(&mut game, &mut Planner::new(STEADY));
    let left = game
        .map
        .units_at(home)
        .iter()
        .filter(|id| game.map.units().get(**id).is_some_and(|u| u.name == "Militia"))
        .count();
    assert!(left < 4, "the militia marched: {left} of four still in Redhold");
}

#[test]
fn a_city_whose_water_is_under_its_bridge_is_a_port() {
    // Red's island, Redhold on it, its only water a bridge over the inlet
    // east of it (the sea beyond); Bluemoor across. Redhold builds a ship:
    // it was no port to the planner (Alqarin's, white's on ondaril).
    let mut rows = vec!["w".repeat(30); 30];
    for row in rows.iter_mut().take(16).skip(5) {
        row.replace_range(3..17, &"g".repeat(14));
    }
    for row in rows.iter_mut().take(16).skip(5) {
        row.replace_range(22..28, &"g".repeat(6));
    }
    rows[10].replace_range(12..17, "cWwww");
    rows[10].replace_range(25..26, "c");
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit soldiers\nname Soldiers\nstrength 3\nmoves 12\nprice 6\nupkeep 1\nenter grass 2, city 1, road 1, bridge 1\n\
                 unit transport\nname Transport\nstrength 1\nmoves 16\nprice 8\nupkeep 1\ntravels sea\ncarries 4\n\
                 enter water 2, city 2, bridge 3\n";
    let cities = "city 10 12\nname Redhold\nside red\nincome 30\nproduce soldiers 2\nproduce transport 3\ngarrison soldiers 4\n\
                  city 10 25\nname Bluemoor\nside blue\nincome 10\ngarrison soldiers\n";
    let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
    let game = Game::from_scenario(Scenario { map, assets: None, warnings });
    let redhold = Hex::new(10, 12);
    assert!(!game.map.neighbours(redhold).any(|h| game.map.open_water(h)), "its water is the bridge's");
    let mut setup = Setup::solo(&game.map, None, "passive");
    setup.set_players("red=steady,blue=passive").unwrap();
    (setup.mode, setup.gold) = (Mode::Turns, 60);
    let mut game = game.with_setup(setup);
    agents::play_turn(&mut game, &mut Planner::new(STEADY));
    let city = game.map.city_at(redhold).unwrap();
    let builds = city.production().map(|p| p.basename.clone());
    assert_eq!(builds.as_deref(), Some("transport"), "Redhold builds a ship");
}

#[test]
fn with_three_ships_one_goes_to_a_second_front() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // Red's island in the west, Redhold on it with three transports and
        // twelve soldiers; the mainland east across the sound, blue's
        // Northgate and Southgate on its shore, 34 hexes apart. One ship in
        // three goes for the far one (`Style::fronts`): all three went for
        // the one, and the other front never had to be defended.
        let mut rows = vec!["w".repeat(30); 40];
        for row in rows.iter_mut().take(24).skip(16) {
            row.replace_range(2..9, &"g".repeat(7));
        }
        for row in rows.iter_mut() {
            row.replace_range(16..30, &"g".repeat(14));
        }
        rows[20].replace_range(8..9, "c");
        rows[3].replace_range(16..17, "c");
        rows[37].replace_range(16..17, "c");
        let terrain = format!("40\n30\n{}\n", rows.join("\n"));
        let units = "unit soldiers\nname Soldiers\nstrength 3\nmoves 12\nprice 6\nupkeep 1\nenter grass 2, city 1\n\
                     unit transport\nname Transport\nstrength 1\nmoves 16\nprice 8\nupkeep 1\ntravels sea\ncarries 4\n\
                     enter water 2, city 2\n";
        let cities = "city 20 8\nname Redhold\nside red\nincome 30\ngarrison soldiers 5\ngarrison transport 3\n\
                      city 3 16\nname Northgate\nside blue\nincome 10\ngarrison soldiers\n\
                      city 37 16\nname Southgate\nside blue\nincome 10\ngarrison soldiers\n";
        let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
        let game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let mut setup = Setup::solo(&game.map, None, "passive");
        setup.set_players("red=steady,blue=passive").unwrap();
        (setup.mode, setup.gold) = (mode, 60);
        let mut game = game.with_setup(setup);
        place(&mut game, Side::Red, "soldiers", Hex::new(19, 6), 7);
        headless::play(&mut game, 10, &mut |_, _| {}).unwrap();
        let near = |at: Hex| {
            game.map.units().of_side(Side::Red).any(|u| game.map.contains(u.pos()) && u.pos().distance(at) <= 6)
                || game.map.city_at(at).is_some_and(|c| c.side == Side::Red)
        };
        let (north, south) = (Hex::new(3, 16), Hex::new(37, 16));
        assert!(near(north) && near(south), "{mode:?}: both fronts (north {}, south {})", near(north), near(south));
    }
}

#[test]
fn under_fog_the_starting_army_is_not_called_home_in_the_opening() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // Redhold, red's capital, builds no commander; Millford, nobody's,
        // eight hexes off and listed first, held by a levy; blue far off.
        // Under fog red never saw Millford, so every city near counted as
        // a border city, and from the second round its capital kept four:
        // the whole starting army went home (black's on ondaril, every
        // game). And once it took Millford, Millford was its capital (its
        // first city in the file).
        let mut rows = vec!["g".repeat(30); 30];
        rows[5].replace_range(5..6, "c");
        rows[13].replace_range(5..6, "c");
        rows[27].replace_range(27..28, "c");
        let terrain = format!("30\n30\n{}\n", rows.join("\n"));
        let units = "unit militia\nname Militia\nstrength 2\nmoves 10\nprice 4\nupkeep 1\nenter grass 2, city 1\n\
                     unit levy\nname Levy\nstrength 1\nmoves 10\nenter grass 2, city 1\n";
        let cities = "city 13 5\nname Millford\nincome 10\ngarrison levy\n\
                      city 5 5\nname Redhold\nside red\nincome 40\nwalls 6\nproduce militia 1\ngarrison militia 4\n\
                      city 27 27\nname Bluemoor\nside blue\nwalls 5\ngarrison levy 8\n";
        let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
        let game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let mut s = Setup::solo(&game.map, None, "passive");
        s.set_players("red=steady,blue=passive").unwrap();
        (s.mode, s.fog) = (mode, hexlords::setup::Fog::On);
        let mut game = game.with_setup(s);
        let redhold = Hex::new(5, 5);
        let starters: Vec<UnitId> = game.map.units_at(redhold).to_vec();
        headless::play(&mut game, 5, &mut |_, _| {}).unwrap();
        let millford = game.map.city_at(Hex::new(13, 5)).unwrap();
        assert_eq!(millford.side, Side::Red, "{mode:?}: the starting army took Millford");
        let home = starters.iter().filter(|id| game.map.units().get(**id).is_some_and(|u| u.pos() == redhold)).count();
        assert_eq!(home, 0, "{mode:?}: and was not called home ({home} of four)");
    }
}

/// Under fog: Redhold, red's capital, with seven militia; Redgate, a city of
/// red's twelve hexes from blue's Bluegate, with one; four militia free
/// beside Redgate. Nothing seen coming.
fn borders(mode: Mode) -> Game {
    let mut rows = vec!["g".repeat(30); 30];
    for (r, c) in [(25, 3), (5, 5), (5, 17)] {
        rows[r].replace_range(c..c + 1, "c");
    }
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit militia\nname Militia\nstrength 2\nmoves 10\nprice 4\nupkeep 1\nenter grass 2, city 1\n";
    let cities = "city 25 3\nname Redhold\nside red\ncapital red\nincome 30\ngarrison militia 7\n\
                  city 5 5\nname Redgate\nside red\nincome 10\ngarrison militia\n\
                  city 5 17\nname Bluegate\nside blue\nwalls 5\ngarrison militia 8\n";
    let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
    let game = Game::from_scenario(Scenario { map, assets: None, warnings });
    let mut s = Setup::solo(&game.map, None, "steady");
    s.set_players("red=steady,blue=passive").unwrap();
    (s.mode, s.fog) = (mode, hexlords::setup::Fog::On);
    let mut game = game.with_setup(s);
    place(&mut game, Side::Red, "militia", Hex::new(6, 7), 4);
    game
}

#[test]
fn under_fog_a_capital_keeps_four_whatever_is_near() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // Redhold is twenty hexes and more from Bluegate: no border city, but
        // its capital (blue's kept two till green was at its gates).
        let mut game = borders(mode);
        let redhold = Hex::new(25, 3);
        agents::play_turn(&mut game, &mut Planner::new(Style { opening: 0, ..STEADY }));
        let home = game
            .map
            .units()
            .of_side(Side::Red)
            .filter(|u| u.route.last().copied().unwrap_or(u.pos()) == redhold)
            .count();
        assert!(home >= 4, "{mode:?}: its capital keeps four ({home})");
    }
}

#[test]
fn a_border_city_short_of_its_four_is_sent_what_it_lacks_at_once() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // Redgate holds one of the four it keeps: the first order sends it
        // three (it was sent one an order).
        let game = borders(mode);
        let mut planner = Planner::new(Style { opening: 0, ..STEADY });
        let order = agents::Agent::next_order(&mut planner, &game, Side::Red);
        let redgate = Hex::new(5, 5);
        match order {
            hexlords::orders::Order::Move { units, to } => {
                assert_eq!(to, redgate, "{mode:?}");
                assert!(units.len() >= 3, "{mode:?}: three at once ({})", units.len());
            }
            other => panic!("{mode:?}: {other:?}"),
        }
    }
}

#[test]
fn a_fat_stack_coming_calls_the_army_home() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // Redhold, red's capital, with two militia; red's army, six militia,
        // eight hexes west of it, with nobody's Westwick further west to go
        // for; eight blue giants nine hexes east of Redhold, in the field.
        // The army comes home (it went on for Westwick, and the capital fell
        // to the giants with two in it).
        let mut rows = vec!["g".repeat(30); 30];
        for (r, c) in [(15, 15), (15, 1), (28, 28)] {
            rows[r].replace_range(c..c + 1, "c");
        }
        let terrain = format!("30\n30\n{}\n", rows.join("\n"));
        let units = "unit militia\nname Militia\nstrength 2\nmoves 10\nprice 4\nupkeep 1\nenter grass 2, city 1\n\
                     unit levy\nname Levy\nstrength 1\nmoves 10\nenter grass 2, city 1\n\
                     unit giants\nname Giants\nstrength 9\nmoves 10\nenter grass 2, city 1\n";
        let cities = "city 15 15\nname Redhold\nside red\ncapital red\nincome 30\ngarrison militia 2\n\
                      city 15 1\nname Westwick\nincome 10\ngarrison levy\n\
                      city 28 28\nname Bluemoor\nside blue\nwalls 5\ngarrison levy 8\n";
        let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
        let game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let mut s = Setup::solo(&game.map, None, "passive");
        s.set_players("red=steady,blue=passive").unwrap();
        s.mode = mode;
        let mut game = game.with_setup(s);
        let (redhold, camp) = (Hex::new(15, 15), Hex::new(15, 7));
        place(&mut game, Side::Red, "militia", camp, 6);
        place(&mut game, Side::Blue, "giants", Hex::new(15, 24), 8);
        let army: Vec<UnitId> = game.map.units_at(camp).to_vec();
        agents::play_turn(&mut game, &mut Planner::new(Style { opening: 0, ..STEADY }));
        let goes = |id: &UnitId| {
            let u = game.map.units().get(*id).unwrap();
            u.route.last().copied().unwrap_or(u.pos()).distance(redhold)
        };
        let nearest = army.iter().map(goes).min().unwrap();
        assert!(nearest < 8, "{mode:?}: the army comes home (to {nearest} hexes of Redhold, from 8)");
    }
}

#[test]
fn under_fog_a_capital_facing_another_side_keeps_its_home_guard() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // Redhold, red's capital, with eight militia; blue's Bluegate fourteen
        // hexes off, within three marches. Under fog a stack is seen a march
        // off: the capital keeps its style's home guard, six, not the
        // border's four (green's eights took Azrubel, four in it, the round
        // after blue saw them).
        let mut rows = vec!["g".repeat(30); 30];
        rows[5].replace_range(5..6, "c");
        rows[5].replace_range(19..20, "c");
        let terrain = format!("30\n30\n{}\n", rows.join("\n"));
        let units = "unit militia\nname Militia\nstrength 2\nmoves 10\nprice 4\nupkeep 1\nenter grass 2, city 1\n";
        let cities = "city 5 5\nname Redhold\nside red\ncapital red\nincome 30\ngarrison militia 8\n\
                      city 5 19\nname Bluegate\nside blue\nwalls 5\ngarrison militia 8\n";
        let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
        let game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let mut s = Setup::solo(&game.map, None, "steady");
        s.set_players("red=steady,blue=passive").unwrap();
        (s.mode, s.fog) = (mode, hexlords::setup::Fog::On);
        let mut game = game.with_setup(s);
        let redhold = Hex::new(5, 5);
        agents::play_turn(&mut game, &mut Planner::new(Style { opening: 0, ..STEADY }));
        let home = game
            .map
            .units()
            .of_side(Side::Red)
            .filter(|u| u.route.last().copied().unwrap_or(u.pos()) == redhold)
            .count();
        assert!(home >= STEADY.home, "{mode:?}: its home guard stays ({home})");
    }
}

#[test]
fn a_stack_near_a_menaced_capital_is_called_into_it_too() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // As `a_fat_stack_coming_calls_the_army_home`, the army four hexes
        // from Redhold, within a march: it was counted as there, left free,
        // and went on for Westwick.
        let mut rows = vec!["g".repeat(30); 30];
        for (r, c) in [(15, 15), (15, 1), (28, 28)] {
            rows[r].replace_range(c..c + 1, "c");
        }
        let terrain = format!("30\n30\n{}\n", rows.join("\n"));
        let units = "unit militia\nname Militia\nstrength 2\nmoves 10\nprice 4\nupkeep 1\nenter grass 2, city 1\n\
                     unit levy\nname Levy\nstrength 1\nmoves 10\nenter grass 2, city 1\n\
                     unit giants\nname Giants\nstrength 9\nmoves 10\nenter grass 2, city 1\n";
        let cities = "city 15 15\nname Redhold\nside red\ncapital red\nincome 30\ngarrison militia 2\n\
                      city 15 1\nname Westwick\nincome 10\ngarrison levy\n\
                      city 28 28\nname Bluemoor\nside blue\nwalls 5\ngarrison levy 8\n";
        let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
        let game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let mut s = Setup::solo(&game.map, None, "passive");
        s.set_players("red=steady,blue=passive").unwrap();
        s.mode = mode;
        let mut game = game.with_setup(s);
        let (redhold, camp) = (Hex::new(15, 15), Hex::new(15, 11));
        place(&mut game, Side::Red, "militia", camp, 4);
        place(&mut game, Side::Blue, "giants", Hex::new(15, 24), 8);
        let army: Vec<UnitId> = game.map.units_at(camp).to_vec();
        agents::play_turn(&mut game, &mut Planner::new(Style { opening: 0, ..STEADY }));
        let goes = |id: &UnitId| {
            let u = game.map.units().get(*id).unwrap();
            u.route.last().copied().unwrap_or(u.pos()).distance(redhold)
        };
        let nearest = army.iter().map(goes).min().unwrap();
        assert!(nearest < 4, "{mode:?}: the army comes in (to {nearest} hexes of Redhold, from 4)");
    }
}

#[test]
fn under_total_fog_a_city_never_known_is_not_faced() {
    // Redhold with eight militia, blue's Bluegate fourteen hexes off, never
    // seen under total fog: Redhold keeps the border's four, not its home
    // guard (the view keeps where the unknown cities are, and the home
    // guard looked at them).
    let mut rows = vec!["g".repeat(30); 30];
    rows[5].replace_range(5..6, "c");
    rows[5].replace_range(19..20, "c");
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit militia\nname Militia\nstrength 2\nmoves 10\nprice 4\nupkeep 1\nenter grass 2, city 1\n";
    let cities = "city 5 5\nname Redhold\nside red\ncapital red\nincome 30\ngarrison militia 8\n\
                  city 5 19\nname Bluegate\nside blue\nwalls 5\ngarrison militia 8\n";
    let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
    let game = Game::from_scenario(Scenario { map, assets: None, warnings });
    let mut s = Setup::solo(&game.map, None, "steady");
    s.set_players("red=steady,blue=passive").unwrap();
    (s.mode, s.fog) = (Mode::Turns, hexlords::setup::Fog::Total);
    let mut game = game.with_setup(s);
    let redhold = Hex::new(5, 5);
    agents::play_turn(&mut game, &mut Planner::new(Style { opening: 0, ..STEADY }));
    let home = game.map.units().of_side(Side::Red).filter(|u| u.pos() == redhold).count();
    assert!(home < STEADY.home, "no home guard against what it never knew ({home})");
}

/// Under fog: Redhold, red's capital, at (5, 5) with eight militia; blue's
/// Bluegate fourteen hexes east, seen by a red scout beside it; `more`, the
/// rest of the cities file. Red's militia go 10: a march is five hexes.
fn facing(mode: Mode, fog: hexlords::setup::Fog, more: &str) -> Game {
    let mut rows = vec!["g".repeat(30); 30];
    rows[5].replace_range(5..6, "c");
    rows[5].replace_range(19..20, "c");
    for line in more.lines().filter(|l| l.starts_with("city ")) {
        let at: Vec<usize> = line.split_whitespace().skip(1).filter_map(|w| w.parse().ok()).collect();
        rows[at[0]].replace_range(at[1]..at[1] + 1, "c");
    }
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit militia\nname Militia\nstrength 2\nmoves 10\nprice 4\nupkeep 1\nenter grass 2, city 1\n";
    let cities = format!(
        "city 5 5\nname Redhold\nside red\ncapital red\nincome 30\ngarrison militia 8\n\
         city 5 19\nname Bluegate\nside blue\nwalls 5\ngarrison militia 8\n{more}"
    );
    let (map, warnings) = scenario::parse(&terrain, Some(units), Some(&cities)).unwrap();
    let game = Game::from_scenario(Scenario { map, assets: None, warnings });
    let mut s = Setup::solo(&game.map, None, "steady");
    s.set_players("red=steady,blue=passive").unwrap();
    (s.mode, s.fog) = (mode, fog);
    let mut game = game.with_setup(s);
    place(&mut game, Side::Red, "militia", Hex::new(7, 19), 1);
    game
}

/// `n` militia of red's camped at (25, 3), far from its cities: red's
/// soldiers count for its pickets, one for ten (`PICKET_SOLDIERS`).
fn camp(game: &mut Game, n: usize) {
    place(game, Side::Red, "militia", Hex::new(25, 3), n);
}

/// Red's units on patrol, with their waypoints.
fn beats(game: &Game) -> Vec<Vec<Hex>> {
    game.map.units().of_side(Side::Red).filter_map(|u| u.patrol.as_ref()).map(|p| p.stops.clone()).collect()
}

#[test]
fn under_fog_a_capital_facing_another_side_sends_a_picket_on_patrol_across_the_way() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // One of the eight (six its home guard) patrols, never attacking,
        // two marches out toward Bluegate (no further than halfway), across
        // the way and off the road: a fat stack was seen a march off, the
        // round before it took Azrubel, and green came over open ground.
        let mut game = facing(mode, hexlords::setup::Fog::On, "");
        camp(&mut game, 6);
        let redhold = Hex::new(5, 5);
        agents::play_turn(&mut game, &mut Planner::new(Style { opening: 0, ..STEADY }));
        let beats = beats(&game);
        assert_eq!(beats.len(), 1, "{mode:?}: one picket: {beats:?}");
        let beat = &beats[0];
        assert!(
            beat.iter().all(|h| h.distance(redhold) == 7 && h.col > redhold.col + 3),
            "{mode:?}: out toward Bluegate: {beat:?}"
        );
        assert!(beat[0].row != beat[1].row, "{mode:?}: across the way: {beat:?}");
        let attack = game.map.units().of_side(Side::Red).find_map(|u| u.patrol.as_ref()).unwrap().attack;
        assert_eq!(attack, None, "{mode:?}: a picket sees, it does not fight");
    }
}

#[test]
fn a_picket_is_left_to_its_patrol_turn_after_turn() {
    // Given another order, its patrol would end: two turns on, it still
    // patrols the beat it was given.
    let mut game = facing(Mode::Turns, hexlords::setup::Fog::On, "");
    camp(&mut game, 6);
    let mut planner = Planner::new(Style { opening: 0, ..STEADY });
    agents::play_turn(&mut game, &mut planner);
    let first = beats(&game);
    assert_eq!(first.len(), 1);
    for _ in 0..2 {
        agents::play_turn(&mut game, agents::by_name("passive").unwrap().as_mut());
        agents::play_turn(&mut game, &mut planner);
    }
    assert_eq!(beats(&game), first);
}

#[test]
fn under_fog_each_city_facing_another_side_keeps_a_picket() {
    // Redgate, a city of red's twelve rows south of Redhold, also within
    // four marches of Bluegate, with eight militia: its own picket, its
    // beat not near Redhold's.
    let more = "city 17 9\nname Redgate\nside red\nincome 10\ngarrison militia 8\n";
    let mut game = facing(Mode::Turns, hexlords::setup::Fog::On, more);
    camp(&mut game, 4);
    agents::play_turn(&mut game, &mut Planner::new(Style { opening: 0, ..STEADY }));
    let beats = beats(&game);
    assert_eq!(beats.len(), 2, "two pickets: {beats:?}");
    assert!(beats.iter().any(|b| b.iter().all(|h| h.row >= 9)), "one out from Redgate: {beats:?}");
}

#[test]
fn a_side_of_few_soldiers_keeps_no_picket() {
    // Nine: late in a game, three of an army of seven went on patrol, and
    // no side could finish another.
    let mut game = facing(Mode::Turns, hexlords::setup::Fog::On, "");
    agents::play_turn(&mut game, &mut Planner::new(Style { opening: 0, ..STEADY }));
    assert!(beats(&game).is_empty(), "{:?}", beats(&game));
}

#[test]
fn without_fog_nobody_patrols_and_nobody_is_kept_in_reserve() {
    // What it sees it answers (`recall`): the no-fog game, which the map's
    // balance is tuned on, is played as it was.
    let more = "city 17 9\nname Redgate\nside red\nincome 10\ngarrison militia 8\n";
    let mut game = facing(Mode::Turns, hexlords::setup::Fog::Off, more);
    let redhold = Hex::new(5, 5);
    place(&mut game, Side::Red, "militia", Hex::new(5, 3), 8);
    agents::play_turn(&mut game, &mut Planner::new(Style { opening: 0, ..STEADY }));
    assert!(beats(&game).is_empty());
    let beside = game
        .map
        .units()
        .of_side(Side::Red)
        .filter(|u| {
            let to = u.route.last().copied().unwrap_or(u.pos());
            to.distance(redhold) == 1
        })
        .count();
    assert_eq!(beside, 0, "no reserve beside Redhold");
}

#[test]
fn under_fog_a_capital_facing_another_side_keeps_a_standing_reserve_beside_it() {
    for mode in [Mode::Turns, Mode::Rounds] {
        // Twelve militia free two hexes west of Redhold (and two of its
        // eight): a quarter of the field army stands on the hex beside it
        // nearest Bluegate, the rest go about their business. Facing a side
        // that holds more cities than red, half does. (Blue's army was
        // thirty hexes off when green's eights came.)
        for (more, wanted) in [("", 3), ("city 25 25\nname Blueholm\nside blue\ngarrison militia\n", 6)] {
            let mut game = facing(mode, hexlords::setup::Fog::On, more);
            if !more.is_empty() {
                // (Red has seen Blueholm.)
                place(&mut game, Side::Red, "militia", Hex::new(25, 23), 1);
            }
            let redhold = Hex::new(5, 5);
            place(&mut game, Side::Red, "militia", Hex::new(5, 3), 6);
            place(&mut game, Side::Red, "militia", Hex::new(6, 3), 6);
            agents::play_turn(&mut game, &mut Planner::new(Style { opening: 0, ..STEADY }));
            // (Beside Redhold, on its side toward Bluegate.)
            let stands = |h: Hex| {
                game.map
                    .units()
                    .of_side(Side::Red)
                    .filter(|u| u.patrol.is_none() && u.route.last().copied().unwrap_or(u.pos()) == h)
                    .count()
            };
            let (post, at_post) = game
                .map
                .neighbours(redhold)
                .map(|h| (h, stands(h)))
                .max_by_key(|(h, n)| (*n, std::cmp::Reverse((h.row, h.col))))
                .unwrap();
            assert!(post.col > redhold.col, "{mode:?}: toward Bluegate: {post:?}");
            assert!(at_post >= wanted && at_post <= wanted + 1, "{mode:?}: {wanted} stand beside Redhold ({at_post})");
            let home = game.map.units().of_side(Side::Red).filter(|u| u.pos() == redhold && u.route.is_empty()).count();
            assert!(home >= STEADY.home, "{mode:?}: the home guard stays in ({home})");
        }
    }
}

/// Under fog: red's Redhold, its capital, far south at (25, 3) with seven
/// militia; Redgate at (5, 5) with one, four militia free beside it; blue's
/// Bluegate twelve hexes east of Redgate. With `lure`, nobody's Goldmere,
/// rich, three hexes from Bluegate, is what blue would go for first. With
/// `seen`, red has seen Bluegate and Goldmere.
fn guessed(lure: bool, seen: bool) -> Game {
    let mut rows = vec!["g".repeat(30); 30];
    let mut at = vec![(25, 3), (5, 5), (5, 17)];
    if lure {
        at.push((8, 18));
    }
    for (r, c) in at {
        rows[r].replace_range(c..c + 1, "c");
    }
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit militia\nname Militia\nstrength 2\nmoves 10\nprice 4\nupkeep 1\nenter grass 2, city 1\n";
    let mut cities = "city 25 3\nname Redhold\nside red\ncapital red\nincome 30\ngarrison militia 7\n\
                      city 5 5\nname Redgate\nside red\nincome 10\ngarrison militia\n\
                      city 5 17\nname Bluegate\nside blue\nwalls 5\ngarrison militia 8\n"
        .to_string();
    if lure {
        cities.push_str("city 8 18\nname Goldmere\nincome 40\ngarrison militia\n");
    }
    let (map, warnings) = scenario::parse(&terrain, Some(units), Some(&cities)).unwrap();
    let game = Game::from_scenario(Scenario { map, assets: None, warnings });
    let mut s = Setup::solo(&game.map, None, "steady");
    s.set_players("red=steady,blue=passive").unwrap();
    (s.mode, s.fog) = (Mode::Turns, hexlords::setup::Fog::On);
    let mut game = game.with_setup(s);
    place(&mut game, Side::Red, "militia", Hex::new(6, 7), 4);
    if seen {
        // (A scout of red's between Bluegate and Goldmere has seen both.)
        place(&mut game, Side::Red, "militia", Hex::new(7, 17), 1);
    }
    game
}

#[test]
fn under_fog_a_city_another_side_would_go_for_next_keeps_its_home_guard() {
    // Redgate is what blue would want most, as red weighs a city (what it
    // is worth, for the way there): it keeps the home guard, six, and the
    // four beside it go in. With Goldmere nearer and richer for blue,
    // Redgate keeps the border's four, and three go in. (Under fog blue
    // did not see green coming, and green took its frontier cities.)
    // Never seen, past the opening, Bluegate is anyone's for all red knows
    // (the owner: "assume it was hostile without seeing it"), and Redgate
    // is what its holder would want most all the same.
    for (lure, seen, sent) in [(false, true, 4), (true, true, 3), (false, false, 4)] {
        let game = guessed(lure, seen);
        let mut planner = Planner::new(Style { opening: 0, ..STEADY });
        match agents::Agent::next_order(&mut planner, &game, Side::Red) {
            hexlords::orders::Order::Move { units, to } => {
                assert_eq!(to, Hex::new(5, 5), "lure {lure}, seen {seen}");
                assert_eq!(units.len(), sent, "lure {lure}, seen {seen}");
            }
            other => panic!("lure {lure}, seen {seen}: {other:?}"),
        }
    }
}

/// Under fog, in rounds: red's Redhold at (5, 5); nobody's Farfield at
/// (5, 16), out of red's sight, with a levy; three red militia at (5, 12),
/// four hexes from it. With `seen`, nobody's Nearby at (5, 2), in sight of
/// Redhold, with a levy too: red has seen what a city of nobody's holds.
fn unseen_neutral(seen: bool) -> Game {
    let mut rows = vec!["g".repeat(30); 30];
    let mut at = vec![(5, 5), (5, 16), (25, 25)];
    if seen {
        at.push((5, 2));
    }
    for (r, c) in at {
        rows[r].replace_range(c..c + 1, "c");
    }
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit militia\nname Militia\nstrength 2\nmoves 10\nprice 4\nupkeep 1\nenter grass 2, city 1\n\
                 unit levy\nname Levy\nstrength 1\nmoves 10\nenter grass 2, city 1\n";
    let mut cities = "city 5 5\nname Redhold\nside red\ncapital red\nincome 30\ngarrison militia 2\n\
                      city 5 16\nname Farfield\nincome 10\ngarrison levy\n\
                      city 25 25\nname Bluemoor\nside blue\ngarrison levy 8\n"
        .to_string();
    if seen {
        cities.push_str("city 5 2\nname Nearby\nincome 1\ngarrison levy\n");
    }
    let (map, warnings) = scenario::parse(&terrain, Some(units), Some(&cities)).unwrap();
    let game = Game::from_scenario(Scenario { map, assets: None, warnings });
    let mut s = Setup::solo(&game.map, None, "steady");
    s.set_players("red=steady,blue=passive").unwrap();
    (s.mode, s.fog) = (Mode::Rounds, hexlords::setup::Fog::On);
    let mut game = game.with_setup(s);
    place(&mut game, Side::Red, "militia", Hex::new(5, 12), 3);
    game
}

#[test]
fn under_fog_a_stack_goes_straight_for_a_city_of_nobody_s_it_would_likely_take() {
    // Red has seen a levy in Nearby: Farfield, out of sight, likely holds no
    // more, and the three go for it this round. Having seen none, they go
    // first where they can see it, two hexes off, and take it a round later
    // (white took its island's cities in thirty-five rounds under fog, in
    // eighteen without).
    let farfield = Hex::new(5, 16);
    for (seen, straight) in [(true, true), (false, false)] {
        let mut game = unseen_neutral(seen);
        let army: Vec<UnitId> = game.map.units_at(Hex::new(5, 12)).to_vec();
        agents::play_turn(&mut game, &mut Planner::new(Style { opening: 0, ..STEADY }));
        let goes = game.map.units().get(army[0]).unwrap().route.last().copied();
        assert_eq!(goes == Some(farfield), straight, "seen {seen}: {goes:?}");
    }
}

#[test]
fn a_picket_comes_back_once_the_army_is_too_few_for_it() {
    // One picket for ten soldiers at the most: with fifteen, one goes out;
    // the six in the field lost, nine are left, and the picket is called
    // off (late in a game, three of an army of seven were on patrol, and
    // no side could finish another).
    let mut game = facing(Mode::Turns, hexlords::setup::Fog::On, "");
    camp(&mut game, 6);
    let camped: Vec<UnitId> = game.map.units_at(Hex::new(25, 3)).to_vec();
    let mut planner = Planner::new(Style { opening: 0, ..STEADY });
    agents::play_turn(&mut game, &mut planner);
    assert_eq!(beats(&game).len(), 1);
    for id in camped {
        game.map.kill_unit(id);
    }
    agents::play_turn(&mut game, agents::by_name("passive").unwrap().as_mut());
    agents::play_turn(&mut game, &mut planner);
    assert!(beats(&game).is_empty(), "{:?}", beats(&game));
}

/// Red's orders in `game`, carried out, until one `stop` picks (that one is
/// not carried out), at most `n`.
fn orders_until(
    game: &mut Game,
    planner: &mut Planner,
    n: usize,
    stop: &dyn Fn(&hexlords::orders::Order) -> bool,
) -> Option<hexlords::orders::Order> {
    use agents::Agent;
    for _ in 0..n {
        let order = planner.next_order(&game.view_for(Side::Red), Side::Red);
        if stop(&order) {
            return Some(order);
        }
        if order == hexlords::orders::Order::EndTurn {
            return None;
        }
        if let Err(why) = game.apply(order.clone()) {
            planner.refused(&order, &why);
        }
    }
    None
}

#[test]
fn a_standing_reserve_does_not_strike_again_where_the_game_refused_it() {
    // Three militia on Redhold's reserve post, a blue one in sight within
    // a march: they strike it. The game refuses the move (something unseen
    // in the way, likely): they leave that hex be for a while, as every
    // other strike does, not ask again and again.
    use hexlords::orders::Order;
    let mut game = facing(Mode::Turns, hexlords::setup::Fog::On, "");
    let (redhold, bluegate) = (Hex::new(5, 5), Hex::new(5, 19));
    let post = game.map.neighbours(redhold).min_by_key(|h| (h.distance(bluegate), h.row, h.col)).unwrap();
    place(&mut game, Side::Red, "militia", post, 4);
    camp(&mut game, 8);
    let prey = Hex::new(4, 8);
    place(&mut game, Side::Blue, "militia", prey, 1);
    let mut planner = Planner::new(Style { opening: 0, ..STEADY });
    let strike = |o: &Order| matches!(o, Order::Move { to, .. } if *to == prey);
    let order = orders_until(&mut game, &mut planner, 20, &strike).expect("the reserve strikes");
    agents::Agent::refused(&mut planner, &order, "something is in the way");
    let again = agents::Agent::next_order(&mut planner, &game.view_for(Side::Red), Side::Red);
    assert!(!strike(&again), "{again:?}");
}

#[test]
fn a_reserve_against_a_city_never_seen_is_not_doubled_for_the_cities_of_nobody() {
    // Bluegate never seen (red's scout gone), past the opening: anyone's,
    // for all red knows, and Redhold what its holder would go for first.
    // Red holds one city; there is one of nobody's far off. The reserve is
    // a quarter of the field army, three: half is for a side that holds
    // more cities than red, and nobody's and those never seen are no side's
    // (they were counted as one, two cities, and the reserve was six).
    let more = "city 25 25\nname Farfield\nincome 1\ngarrison militia\n";
    let mut game = facing(Mode::Turns, hexlords::setup::Fog::On, more);
    let scout: Vec<UnitId> = game.map.units_at(Hex::new(7, 19)).to_vec();
    for id in scout {
        game.map.kill_unit(id);
    }
    let (redhold, bluegate) = (Hex::new(5, 5), Hex::new(5, 19));
    place(&mut game, Side::Red, "militia", Hex::new(5, 3), 6);
    place(&mut game, Side::Red, "militia", Hex::new(6, 3), 6);
    agents::play_turn(&mut game, &mut Planner::new(Style { opening: 0, ..STEADY }));
    let post = game.map.neighbours(redhold).min_by_key(|h| (h.distance(bluegate), h.row, h.col)).unwrap();
    let at_post =
        game.map.units().of_side(Side::Red).filter(|u| u.route.last().copied().unwrap_or(u.pos()) == post).count();
    assert!((3..=4).contains(&at_post), "a quarter stands beside Redhold ({at_post})");
}
