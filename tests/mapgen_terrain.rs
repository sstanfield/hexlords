//! The generator's skeleton and its terrain (`docs/mapgen.md`, milestones G1
//! and G2): the same seed makes the same files, and `mapgen.txt` makes the
//! map again; what it writes the game reads, and `mapgen check` passes; and
//! over seeds and sizes, the water and the land's mix are what the config
//! asks, and the terrain lies as the target map's does.

use crate::common;
use hexlords::mapgen::config::Config;
use hexlords::mapgen::stats::Stats;
use hexlords::mapgen::{check, generate, score};
use hexlords::state::TileType;

const UNITS: &str = include_str!("../assets/mapgen/units.txt");

fn config(seed: u64, size: &str) -> Config {
    let mut c = Config { seed, ..Config::default() };
    c.set("size", size).unwrap();
    c
}

#[test]
fn a_seed_makes_the_same_map_and_its_config_makes_it_again() {
    let a = generate(&config(11, "small"), UNITS, "units.txt").unwrap();
    let b = generate(&config(11, "small"), UNITS, "units.txt").unwrap();
    assert_eq!(a.terrain_text(), b.terrain_text());
    assert_eq!(a.config_text(), b.config_text());
    let other = generate(&config(12, "small"), UNITS, "units.txt").unwrap();
    assert_ne!(a.terrain_text(), other.terrain_text());
    // mapgen.txt, read back, makes it again.
    let again = Config::default().with_text(&a.config_text()).unwrap();
    assert_eq!(generate(&again, UNITS, "units.txt").unwrap().terrain_text(), a.terrain_text());
    // Its size is the plan's.
    assert_eq!((a.state.rows(), a.state.cols()), (54, 62));
}

/// `mapgen.txt` makes the map again however it was chosen: the best of
/// several (`accept best N`), or the one that failed least when none passed.
#[test]
fn its_config_makes_it_again_whichever_try_it_was() {
    let again = |made: &hexlords::mapgen::Generated| {
        let cfg = Config::default().with_text(&made.config_text()).unwrap();
        let remade = generate(&cfg, UNITS, "units.txt").unwrap();
        assert_eq!(remade.terrain_text(), made.terrain_text());
        assert_eq!(remade.cities_text(), made.cities_text());
        assert_eq!(remade.config_text(), made.config_text());
    };
    // (Seed 2's best of four is not the first of the four its own seed makes.)
    let mut best = config(2, "tiny");
    best.set("accept", "best 4").unwrap();
    again(&generate(&best, UNITS, "units.txt").unwrap());
    // A map too small for cities at sea and in the air: none passes.
    let mut failing = config(5, "20x20");
    for (key, value) in [("sides", "2"), ("sea_cities", "on"), ("fly_cities", "on"), ("attempts", "3")] {
        failing.set(key, value).unwrap();
    }
    let made = generate(&failing, UNITS, "units.txt").unwrap();
    assert!(!made.failures.is_empty());
    again(&made);
}

#[test]
fn what_it_writes_the_game_reads_and_the_check_passes() {
    let made = generate(&config(3, "tiny"), UNITS, "units.txt").unwrap();
    let map = made.map().unwrap();
    assert_eq!((map.rows(), map.cols()), (38, 44));
    assert!(check::check(&map, true).problems.is_empty());
    // The units are the template's, word for word.
    assert_eq!(made.units, UNITS);
}

#[test]
fn a_checkbox_without_its_kind_of_unit_stops_the_generator() {
    let mut c = config(1, "tiny");
    c.sea_cities = true;
    let foot = "unit a\nmoves 10\nenter grass 2\n";
    let why = generate(&c, foot, "mine.txt").unwrap_err();
    assert_eq!(why, "sea_cities is on, and the units template (mine.txt) has no ship");
}

/// The measures of 20 seeds of a size: each metric's values.
fn measures(size: &str, seeds: u64) -> Vec<(String, f64, f64, Vec<f64>)> {
    let mut out: Vec<(String, f64, f64, Vec<f64>)> = Vec::new();
    common::made_all(1..=seeds, size);
    for seed in 1..=seeds {
        let cfg = config(seed, size);
        let map = common::made(seed, size).map().unwrap();
        for m in score::terrain(&cfg, &Stats::of(&map)) {
            match out.iter_mut().find(|(n, _, _, _)| *n == m.name) {
                Some((_, _, _, values)) => values.push(m.value),
                None => out.push((m.name.clone(), m.target, m.tolerance, vec![m.value])),
            }
        }
    }
    out
}

fn the_terrain_lies_as_asked(size: &str, seeds: u64, shape_slack: f64) {
    for (name, target, tolerance, values) in measures(size, seeds) {
        let mean = values.iter().sum::<f64>() / values.len() as f64;
        // (On a tiny map a few hexes move the ring's share a long way: there
        // it is held on the whole, as the shapes are.)
        let ring = name.contains("edges on hill") && shape_slack <= 1.0;
        if name.contains("share") || name.contains("% of land") || name.contains("walled") || ring {
            // The water, the mix, no land walled in, and the ring: on every map.
            for v in &values {
                assert!((v - target).abs() <= tolerance + 1e-9, "{size}: {name} {v} against {target}");
            }
        } else {
            // The shapes, on the whole.
            assert!((mean - target).abs() <= tolerance * shape_slack, "{size}: {name}: mean {mean} against {target}");
        }
    }
}

#[test]
fn medium_maps_have_the_target_maps_terrain() {
    the_terrain_lies_as_asked("medium", 20, 1.0);
}

#[test]
fn huge_maps_have_the_target_maps_terrain() {
    the_terrain_lies_as_asked("huge", 20, 1.0);
}

#[test]
fn tiny_maps_come_near_it() {
    // A tiny map's patches are few and small, its edges near: its shapes
    // come within twice the tolerance, on the whole.
    the_terrain_lies_as_asked("tiny", 20, 2.0);
}

/// The owner, on the first maps with cities: "really thick mountain
/// patches ... look a little odd and are also wasteful". No mountain lies
/// more than `DEPTH` hexes into its range, but for the odd hollow filled.
#[test]
fn mountain_ranges_are_thin() {
    use hexlords::mapgen::grid::steps_from;
    use hexlords::mapgen::relief::DEPTH;
    for seed in 1..=20 {
        let made = common::made(seed, "medium");
        let (g, t) = (&made.state, &made.state.terrain);
        let depth = steps_from(g.rows(), g.cols(), t.hexes().filter(|h| *t.get(*h) != TileType::Mountain), |_| true);
        let depths: Vec<u32> =
            t.hexes().filter(|h| *t.get(*h) == TileType::Mountain).filter_map(|h| *depth.get(h)).collect();
        let deeper = depths.iter().filter(|d| **d > DEPTH).count();
        // (A hollow in a range, too small to leave land walled in, is filled
        // with mountain: a few hexes deeper. One in fifty at most.)
        assert!(deeper * 50 <= depths.len(), "seed {seed}: {deeper} of {} mountains deeper than {DEPTH}", depths.len());
        let deepest = depths.iter().copied().max().unwrap_or(0);
        assert!(deepest <= DEPTH + 2, "seed {seed}: a mountain {deepest} deep");
    }
}

#[test]
fn rivers_run_to_water_round_the_mountains_and_stay_rivers() {
    for seed in 1..=10 {
        let made = common::made(seed, "medium");
        let g = &made.state;
        assert!(g.rivers.len() >= 2, "seed {seed}: {} rivers", g.rivers.len());
        for river in &g.rivers {
            assert!(river.len() >= 15, "seed {seed}: a river of {}", river.len());
            // Every hex of it is water at the end, none a mountain (a river
            // goes round a range); it ends in water (the sea, a lake, another
            // river).
            for h in river {
                assert_eq!(*g.terrain.get(*h), TileType::Water, "seed {seed}: {h} of a river is not water");
            }
            // Its hexes are one beside the next.
            for pair in river.windows(2) {
                assert!(pair[0].is_adjacent(pair[1]), "seed {seed}: a gap at {}", pair[0]);
            }
        }
        // They narrow the water: a good part of it is no more than 5 wide.
        let s = Stats::of(&made.map().unwrap());
        assert!(s.narrow_water * 100 >= s.water * 12, "seed {seed}: {} of {} narrow", s.narrow_water, s.water);
        assert!((s.water_share() - 0.19).abs() < 0.005);
    }
}

#[test]
fn every_layout_and_preset_makes_a_map() {
    for layout in ["coast", "continent", "inland", "twin", "archipelago"] {
        let mut c = config(5, "small");
        c.set("layout", layout).unwrap();
        let made = generate(&c, UNITS, "units.txt").unwrap();
        let s = Stats::of(&made.map().unwrap());
        assert!((s.water_share() - c.water).abs() <= 0.01, "{layout}: {}", s.water_share());
    }
    for preset in ["varied", "open", "rugged", "islands"] {
        let mut c = Config::preset(preset).unwrap();
        c.set("size", "small").unwrap();
        let s = Stats::of(&generate(&c, UNITS, "units.txt").unwrap().map().unwrap());
        assert!((s.water_share() - c.water).abs() <= 0.01, "{preset}: {}", s.water_share());
        for (i, t) in hexlords::mapgen::stats::LAND.iter().enumerate().skip(1) {
            assert!((s.land_share(*t) - c.mix[i]).abs() <= 1.0, "{preset}: {t:?}");
        }
    }
}

/// From the review (2026-11-30): settings the generator could not make a
/// map of, or that made one the game cannot read, are refused when set; and
/// a mountain share past the land inland is laid as far as it goes, with no
/// panic.
#[test]
fn settings_out_of_bounds_are_refused_and_too_many_mountains_do_not_panic() {
    let mut c = config(1, "small");
    assert!(c.set("side_colours", "red,red").unwrap_err().contains("twice"));
    assert!(c.set("side_colours", "red,blue").is_ok());
    assert!(c.set("density", "0").is_err() && c.set("density", "-1").is_err());
    assert!(c.set("max_bridge", "100000").is_err() && c.set("max_bridge", "8").is_ok());
    assert!(c.set("city_min_gap", "4000000000").is_ok(), "capped, not refused");
    let mut c = config(2, "small");
    c.set("mix", "grass 0 mountain 100").unwrap();
    c.set("attempts", "1").unwrap();
    let _ = generate(&c, UNITS, "units.txt");
}

/// A unit's picture with a drive in its path (`C:`) is refused, as one
/// going up out of the assets is.
#[test]
fn a_units_image_with_a_drive_is_refused() {
    let terrain = format!("20\n20\n{}\n", vec!["g".repeat(20); 20].join("\n"));
    let units = "unit a\nname A\nimage C:units/a.png\nstrength 1\nmoves 12\nenter grass 2\n";
    let why = hexlords::state::scenario::parse(&terrain, Some(units), None).unwrap_err();
    assert!(format!("{why:?}").contains("an image is a path inside an asset directory"), "{why:?}");
}
