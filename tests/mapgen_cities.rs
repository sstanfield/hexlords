//! The generator's cities (`docs/mapgen.md`, milestone G4): as many as
//! asked, a capital a side; apart and off the edge; shared out fairly; named
//! each its own; no land wasted (none walled off from the armies, none far
//! from a city); no capital hemmed in by the others; cities at sea with a
//! ship to leave by, in the air with a flyer; and what it writes the game
//! reads, garrisons and all, each side's capital marked; a neutral city
//! held by one light unit, its taxes following its walls.

use hexlords::mapgen::cities::{CAPITAL_TAXES, degrees, hemmed, taxes, tier};
use hexlords::mapgen::cleanup::{JOIN_MIN, JOIN_WATER};
use hexlords::mapgen::config::Config;
use hexlords::mapgen::generate;
use hexlords::mapgen::grid::{cheapest_path, pieces, steps_from};
use hexlords::mapgen::reach::{MoveClass, ReachClass, movement_class};
use hexlords::state::{Hex, Side, TileType};

const UNITS: &str = include_str!("../assets/mapgen/units.txt");

fn config(seed: u64, size: &str) -> Config {
    let mut c = Config { seed, ..Config::default() };
    c.set("size", size).unwrap();
    c
}

#[test]
fn the_cities_are_as_many_as_asked_apart_and_fairly_shared() {
    for seed in 1..=20 {
        let cfg = config(seed, "medium");
        let made = generate(&cfg, UNITS, "units.txt").unwrap();
        let (g, plan) = (&made.state, &made.plan);
        // As many as asked; a capital for each side, each side once.
        assert_eq!(g.cities.len(), plan.cities as usize, "seed {seed}");
        let mut sides: Vec<Side> = g.cities.iter().map(|c| c.side).filter(|s| *s != Side::Grey).collect();
        sides.sort_by_key(|s| s.index());
        assert_eq!(sides.len(), usize::from(cfg.sides), "seed {seed}");
        sides.dedup();
        assert_eq!(sides.len(), usize::from(cfg.sides), "seed {seed}");
        // Apart, and off the map's edge.
        let gap = cfg.min_gap(plan);
        for (i, a) in g.cities.iter().enumerate() {
            assert!(
                u32::from(g.terrain.edge_distance(a.hex)) >= cfg.edge_margin,
                "seed {seed}: {} at the edge",
                a.name
            );
            assert_eq!(*g.terrain.get(a.hex), TileType::City);
            for b in &g.cities[i + 1..] {
                assert!(a.hex.distance(b.hex) >= gap, "seed {seed}: {} and {} too near", a.name, b.name);
            }
        }
        // Fair, at the default level.
        for f in &g.fairness {
            assert!(
                f.ok(),
                "seed {seed} (made from {}): {} is {} (at most {})",
                made.config.seed,
                f.name,
                f.value,
                f.limit
            );
        }
        // Named each its own.
        let mut names: Vec<&str> = g.cities.iter().map(|c| c.name.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), g.cities.len(), "seed {seed}");
        // With no checkbox on, every city is meant to be reached on foot.
        assert!(g.cities.iter().all(|c| c.reach == ReachClass::Foot), "seed {seed}");
    }
}

/// The owner's eye on the first maps with cities: land behind a range that
/// no army could reach, and land far from any city, "wasted a lot of real
/// estate".
#[test]
fn no_land_is_walled_off_or_left_empty() {
    for seed in 1..=20 {
        let cfg = config(seed, "medium");
        let made = generate(&cfg, UNITS, "units.txt").unwrap();
        let g = &made.state;
        let t = &g.terrain;
        let walk = |h: Hex| !matches!(*t.get(h), TileType::Water | TileType::Mountain);
        // The land a walker gets about (a river is bridged by the roads).
        let (piece, _) = pieces(g.rows(), g.cols(), |h| walk(h) || *g.river.get(h));
        let mut land: Vec<Vec<Hex>> = Vec::new();
        for h in t.hexes().filter(|h| walk(*h)) {
            if let Some(p) = *piece.get(h) {
                if land.len() <= p {
                    land.resize(p + 1, Vec::new());
                }
                land[p].push(h);
            }
        }
        let main = (0..land.len()).max_by_key(|p| land[*p].len()).unwrap();
        // Any other piece of size is an island: across more than a narrow
        // strait, never behind mountains alone.
        for (p, hexes) in land.iter().enumerate().filter(|(p, h)| *p != main && h.len() >= JOIN_MIN) {
            let way = cheapest_path(
                g.rows(),
                g.cols(),
                hexes,
                |h| match *t.get(h) {
                    TileType::Water if *g.river.get(h) => Some(1),
                    TileType::Water => Some(1000),
                    _ => Some(1),
                },
                |h| walk(h) && *piece.get(h) == Some(main),
            )
            .unwrap();
            let water = way.iter().filter(|h| *t.get(**h) == TileType::Water && !*g.river.get(**h)).count();
            assert!(water > JOIN_WATER, "seed {seed}: {} hexes at {} cut off by {water} water", hexes.len(), hexes[0]);
            let _ = p;
        }
        // And the main land is near its cities: nineteen hexes in twenty
        // within half again the spacing aimed at, the farthest within three
        // times it (the edge, where no city stands, included).
        let near = steps_from(g.rows(), g.cols(), g.cities.iter().map(|c| c.hex), |_| true);
        let mut far: Vec<u32> = land[main].iter().filter_map(|h| *near.get(*h)).collect();
        far.sort_unstable();
        let target = cfg.gap_target(&made.plan);
        let (p95, worst) = (far[far.len() * 95 / 100], far[far.len() - 1]);
        assert!(f64::from(p95) <= 1.5 * target, "seed {seed}: 5% of the land is {p95} or more from a city");
        assert!(f64::from(worst) <= 3.0 * target, "seed {seed}: land {worst} from a city");
    }
}

/// Every capital has a side of the map to itself: seen from it, the others
/// lie within a half turn (the owner did not like a capital in the middle
/// of the others, nor the capitals bunched together).
#[test]
fn no_capital_is_hemmed_in() {
    for size in ["medium", "huge"] {
        for seed in 1..=20 {
            let made = generate(&config(seed, size), UNITS, "units.txt").unwrap();
            let capitals: Vec<Hex> = made.state.cities.iter().filter(|c| c.side != Side::Grey).map(|c| c.hex).collect();
            assert_eq!(hemmed(&capitals), 0.0, "{size} seed {seed}: {capitals:?}");
        }
    }
}

/// The angles `hemmed` weighs are worked out from `+ - * /` and `sqrt`
/// alone (the system's `atan2` may differ in its last bits between
/// platforms, and the capitals' places follow them), and they are atan2's,
/// to a hair, all round.
#[test]
fn the_angles_between_capitals_are_atan2s() {
    let mut worst: f64 = 0.0;
    for i in -60..=60 {
        for j in -60..=60 {
            let (y, x) = (f64::from(i) * 0.37, f64::from(j) * 1.5);
            if (x, y) == (0.0, 0.0) {
                continue;
            }
            worst = worst.max((degrees(y, x) - y.atan2(x).to_degrees()).abs());
        }
    }
    assert!(worst < 1e-9, "{worst}");
    let exact = [(0.0, 1.0, 0.0), (1.0, 0.0, 90.0), (0.0, -1.0, 180.0), (-1.0, 0.0, -90.0), (1.0, 1.0, 45.0)];
    for (y, x, want) in exact {
        assert!((degrees(y, x) - want).abs() < 1e-12, "{y} {x}: {}", degrees(y, x));
    }
}

#[test]
fn what_it_writes_the_game_reads_with_its_cities() {
    let made = generate(&config(4, "small"), UNITS, "units.txt").unwrap();
    let map = made.map().unwrap();
    assert_eq!(map.cities().len(), made.state.cities.len());
    for (city, made) in map.cities().iter().zip(&made.state.cities) {
        assert_eq!(
            (city.pos, city.name.as_str(), city.side, city.walls, city.trains),
            (made.hex, made.name.as_str(), made.side, made.walls, made.trains)
        );
        assert!(!city.units.is_empty(), "{} builds something", city.name);
        assert!(!map.units_at(city.pos).is_empty(), "{} has a garrison", city.name);
    }
    // A capital: its side's highest walls, a commander and three more; and
    // marked its side's capital (`capital <side>`), as no other city is.
    let capital = made.state.cities.iter().find(|c| c.side != Side::Grey).unwrap();
    let units = map.units_at(capital.hex);
    assert_eq!(units.len(), 4);
    assert!(units.iter().any(|u| map.is_commander(*u)));
    for (city, made) in map.cities().iter().zip(&made.state.cities) {
        let marked = (made.side != Side::Grey).then_some(made.side);
        assert_eq!(city.capital, marked, "{}", city.name);
    }
    // mapgen.txt makes the same cities again.
    let again = generate(&Config::default().with_text(&made.config_text()).unwrap(), UNITS, "units.txt").unwrap();
    assert_eq!(again.cities_text(), made.cities_text());
    assert_eq!(again.attempts, 1, "the seed that made it makes it at the first try");
}

/// The owner: "if a city winds up in a hard to reach place (and this is
/// good to have some of those) it should probably have good production or
/// something ... to make taking it more valuable".
#[test]
fn a_city_hard_to_come_at_is_worth_more() {
    let kinds = hexlords::state::scenario::parse_units(UNITS).unwrap();
    let strongest = kinds
        .iter()
        .filter(|k| movement_class(k) == MoveClass::Foot && k.commander == 0)
        .max_by_key(|k| (k.strength, std::cmp::Reverse(k.price)))
        .unwrap();
    let (mut hard, mut remote) = (0, 0);
    for seed in 1..=8 {
        let mut cfg = config(seed, "medium");
        if seed > 5 {
            cfg.set("sea_cities", "on").unwrap();
            cfg.set("fly_cities", "on").unwrap();
        }
        let made = generate(&cfg, UNITS, "units.txt").unwrap();
        let g = &made.state;
        for c in g.cities.iter().filter(|c| c.side == Side::Grey) {
            let tier = tier(g, c);
            if c.reach != ReachClass::Foot {
                assert_eq!(tier, 2, "seed {seed}: {} at sea or in the air is remote", c.name);
            }
            assert_eq!(c.trains, 1 + tier, "seed {seed}: {}", c.name);
            assert_eq!(c.income, taxes(c.walls) + 8 * u32::from(tier), "seed {seed}: {}", c.name);
            if tier > 0 {
                assert!(
                    c.produce.iter().any(|(id, _)| *id == strongest.id),
                    "seed {seed}: {} builds the strongest",
                    c.name
                );
            }
            hard += usize::from(tier == 1);
            remote += usize::from(tier == 2);
        }
        // The capitals train regulars.
        assert!(g.cities.iter().filter(|c| c.side != Side::Grey).all(|c| c.trains == 1));
    }
    // Some of each, not many.
    assert!(hard >= 8 && remote >= 4, "{hard} hard, {remote} remote");
    assert!(hard + remote <= 8 * 28 / 4, "{hard} hard, {remote} remote");
}

#[test]
fn cities_at_sea_have_ships_and_cities_in_the_air_flyers() {
    let kinds = hexlords::state::scenario::parse_units(UNITS).unwrap();
    let class = |id: &str| kinds.iter().find(|k| k.id == id).map(movement_class);
    for seed in 1..=5 {
        let mut cfg = config(seed, "medium");
        cfg.set("sea_cities", "on").unwrap();
        cfg.set("fly_cities", "on").unwrap();
        let made = generate(&cfg, UNITS, "units.txt").unwrap();
        let g = &made.state;
        let at_sea: Vec<_> = g.cities.iter().filter(|c| c.reach == ReachClass::Sea).collect();
        let in_air: Vec<_> = g.cities.iter().filter(|c| c.reach == ReachClass::Air).collect();
        assert!(
            !at_sea.is_empty() && !in_air.is_empty(),
            "seed {seed}: {} at sea, {} in the air",
            at_sea.len(),
            in_air.len()
        );
        for c in at_sea {
            assert!(*g.island.get(c.hex), "seed {seed}: {} is on an island", c.name);
            assert!(c.produce.iter().any(|(id, _)| class(id) == Some(MoveClass::Naval)), "{} builds a ship", c.name);
        }
        for c in in_air {
            assert_eq!(class(&c.produce[0].0), Some(MoveClass::Flyer), "{} builds a flyer first", c.name);
            // A ring of mountains two hexes out.
            let ring: Vec<_> = g.terrain.hexes().filter(|h| h.distance(c.hex) == 2).collect();
            assert!(ring.iter().all(|h| *g.terrain.get(*h) == TileType::Mountain), "{}: its ring", c.name);
        }
    }
}

#[test]
fn a_checkbox_needs_its_kind_of_unit_and_fairness_can_be_off() {
    let foot = "unit a\nmoves 10\nenter grass 2, city 1\nunit lord\nmoves 12\ncommander 1\nenter grass 2, city 1\n";
    let mut cfg = config(2, "small");
    cfg.set("fly_cities", "on").unwrap();
    assert!(generate(&cfg, foot, "mine.txt").unwrap_err().contains("fly_cities is on"));
    // A template with no ship: no city builds one.
    let made = generate(&config(2, "small"), foot, "mine.txt").unwrap();
    assert!(made.state.cities.iter().all(|c| c.produce.iter().all(|(id, _)| id == "a" || id == "lord")));
    let mut off = config(2, "small");
    off.set("fairness", "off").unwrap();
    assert!(generate(&off, UNITS, "units.txt").unwrap().state.fairness.is_empty());
}

/// The owner (2026-11-28): "Garrisons for neutral cities should be small
/// for fast early expansion": a neutral city is held by one light unit, the
/// template's cheapest on foot, wherever it stands (in the hills too, which
/// build the strongest). A capital builds the template's strongest on foot
/// besides, for the armies of the late game.
#[test]
fn a_neutral_holds_one_light_unit_and_a_capital_builds_the_strongest() {
    let kinds = hexlords::state::scenario::parse_units(UNITS).unwrap();
    let foot = |id: &str| kinds.iter().find(|k| k.id == id && movement_class(k) == MoveClass::Foot && k.commander == 0);
    let strongest = kinds
        .iter()
        .filter(|k| foot(&k.id).is_some())
        .max_by_key(|k| (k.strength, std::cmp::Reverse(k.price)))
        .unwrap();
    let lightest = kinds.iter().filter(|k| foot(&k.id).is_some()).map(|k| k.price).min().unwrap();
    let mut strong_builders = 0;
    for seed in 1..=6 {
        let made = generate(&config(seed, "medium"), UNITS, "units.txt").unwrap();
        for city in &made.state.cities {
            let builds = |id: &str| city.produce.iter().any(|(p, _)| p == id);
            if city.side != Side::Grey {
                assert!(builds(&strongest.id), "seed {seed}: {} builds {:?}", city.name, city.produce);
                continue;
            }
            let [(id, 1)] = city.garrison.as_slice() else { panic!("seed {seed}: {} {:?}", city.name, city.garrison) };
            assert_eq!(foot(id).unwrap().price, lightest, "seed {seed}: {} holds {id}", city.name);
            strong_builders += usize::from(builds(&strongest.id));
        }
    }
    // (Cities that build the strongest are held by the lightest too.)
    assert!(strong_builders > 0);
}

/// A neutral city's taxes follow its walls as on the owner's balanced map
/// (3: 24, 4: 28, 5: 32, 6: 40, a capital's); a capital's are 40.
#[test]
fn taxes_follow_the_walls() {
    assert_eq!([3, 4, 5, 6].map(taxes), [24, 28, 32, 40]);
    assert_eq!(taxes(6), CAPITAL_TAXES);
    for seed in 1..=3 {
        let made = generate(&config(seed, "medium"), UNITS, "units.txt").unwrap();
        for c in made.state.cities.iter().filter(|c| c.side != Side::Grey) {
            assert_eq!(c.income, CAPITAL_TAXES, "seed {seed}: {}", c.name);
        }
    }
}

/// Every city starts with walls 1 at least, whatever the walls' mix says.
#[test]
fn every_generated_city_starts_with_walls() {
    let mut cfg = config(2, "small");
    cfg.set("walls", "0:90 2:10").unwrap();
    let made = generate(&cfg, UNITS, "units.txt").unwrap();
    assert!(
        made.state.cities.iter().all(|c| c.walls >= 1),
        "{:?}",
        made.state.cities.iter().map(|c| c.walls).collect::<Vec<_>>()
    );
}

/// What generated cities build, by role: a capital the template's siege
/// engine; a city among forests or hills the kind at home there; every
/// other kind on foot somewhere (a kind at home on grass, say, is ordinary
/// work); in a turn for each 6 of its price.
#[test]
fn generated_cities_build_every_role() {
    use hexlords::mapgen::cities::build_turns;
    let kinds = hexlords::state::scenario::parse_units(UNITS).unwrap();
    let kind = |id: &str| kinds.iter().find(|k| k.id == id).unwrap();
    assert_eq!(
        ["militia", "lightinfantry", "heavyinfantry", "cavalry", "wyverns", "captain"].map(|id| build_turns(kind(id))),
        [1, 1, 2, 3, 3, 4]
    );
    let made = generate(&config(4, "medium"), UNITS, "units.txt").unwrap();
    let builds = |c: &hexlords::mapgen::cities::City, id: &str| c.produce.iter().any(|(p, _)| p == id);
    for c in made.state.cities.iter().filter(|c| c.side != Side::Grey) {
        assert!(builds(c, "siegeengine"), "{} builds {:?}", c.name, c.produce);
    }
    for c in &made.state.cities {
        for (id, turns) in &c.produce {
            assert_eq!(*turns, build_turns(kind(id)), "{} {id}", c.name);
        }
    }
    let anywhere = |id: &str| made.state.cities.iter().any(|c| builds(c, id));
    assert!(anywhere("rangers") && anywhere("highlanders"), "the specialists, where the ground suits them");
    // A template's kind at home on grass, and one with only specialists.
    let grass = format!(
        "{UNITS}\nunit plainsmen\nname Plainsmen\nstrength 3\nmoves 10\nprice 5\nbonus grass 1\nenter grass 2, city 1, road 1, bridge 1\n"
    );
    let made = generate(&config(5, "medium"), &grass, "units.txt").unwrap();
    assert!(made.state.cities.iter().any(|c| builds(c, "plainsmen")), "never built");
    let only = "unit woodsmen\nname Woodsmen\nstrength 3\nmoves 10\nprice 6\nbonus forest 2\n\
                enter grass 2, forest 2, hill 4, swamp 5, desert 3, city 1, road 1, bridge 1\n\
                unit captain\nname Captain\nstrength 3\nmoves 12\nprice 20\ncommander 1\n\
                enter grass 2, forest 3, hill 4, swamp 5, desert 3, city 1, road 1, bridge 1\n";
    let made = generate(&config(6, "small"), only, "units.txt").unwrap();
    for c in &made.state.cities {
        assert!(builds(c, "woodsmen"), "{} builds {:?}", c.name, c.produce);
        assert!(!c.garrison.is_empty(), "{} has no garrison", c.name);
    }
}

/// Mountains are walls for anything that walks, in the template as in the
/// map format: the generator's reach and its cities only flyers reach
/// count on it.
#[test]
fn nothing_in_the_template_walks_over_mountains() {
    for kind in hexlords::state::scenario::parse_units(UNITS).unwrap() {
        if movement_class(&kind) == MoveClass::Foot {
            assert_eq!(kind.cost.mountain, 0, "{} enters mountains", kind.id);
        }
    }
}
