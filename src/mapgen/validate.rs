//! The hard checks a generated map must pass, or be made again
//! (`docs/mapgen.md`): the game reads it; `mapgen check` finds no problem
//! (every bridge and pass on a road from land to land); every city is reached
//! as it was planned (on foot, by sea, through the air), and every temple and
//! ruin on the capitals' land on foot; as many cities, capitals and sites as
//! asked; the cities apart and off the edge; fair; and with `roads clumps`,
//! each capital joined by road to a city (if one is near), and to no other
//! capital. What fails is said, a line each.

use crate::state::{City, Hex, Side, TileType};

use super::Generated;
use super::check::check;
use super::cities::walk;
use super::config::Roads;
use super::grid::pieces;
use super::reach::{MoveClass, ReachClass, reach};
use super::roads::CORE_REACH;
use super::sites::{count, temple_count};

/// What a map fails of the hard checks (nothing if it passes).
pub fn hard(made: &Generated) -> Vec<String> {
    let (cfg, plan, g) = (&made.config, &made.plan, &made.state);
    let mut out = Vec::new();
    let map = match made.map() {
        Ok(map) => map,
        Err(e) => return vec![format!("the game does not read it: {e}")],
    };
    let c = check(&map, true);
    out.extend(c.problems.iter().cloned());
    // Reached as planned.
    for (name, class) in &c.reach {
        if let Some(city) = g.cities.iter().find(|x| x.name == *name) {
            if *class != city.reach {
                out.push(format!("{name} is reached by {}, planned by {}", class.word(), city.reach.word()));
            }
        }
    }
    let capitals: Vec<Hex> = map.cities().iter().filter(|x| x.side != Side::Grey).map(|x| x.pos).collect();
    let walked = reach(&map, MoveClass::Foot, &capitals);
    for h in g.terrain.hexes() {
        if matches!(*g.terrain.get(h), TileType::Temple | TileType::Ruin) && !*g.island.get(h) && !*walked.get(h) {
            out.push(format!(
                "the {} at {h} is not reached on foot",
                if *g.terrain.get(h) == TileType::Temple { "temple" } else { "ruin" }
            ));
        }
    }
    // `clumps`: each capital's roads join it to a city of its own, and
    // never to another capital (a road is what makes a far city near: two
    // capitals joined by one are a rush, not a game).
    if cfg.roads == Roads::Clumps {
        let (net, _) = pieces(map.rows(), map.cols(), |h| map.joins_roads(h));
        let capitals: Vec<&City> = map.cities().iter().filter(|x| x.side != Side::Grey).collect();
        for c in &capitals {
            let on = |x: &&City| *net.get(x.pos) == *net.get(c.pos);
            let joined: Vec<&City> = map.cities().iter().filter(on).collect();
            // (A capital with no neutral city near enough to join but those
            // another capital's roads hold, on a small map with many sides,
            // has none.)
            let cost = walk(g, &[c.pos]);
            let held = |h: Hex| capitals.iter().any(|o| o.pos != c.pos && *net.get(o.pos) == *net.get(h));
            let near = g.cities.iter().any(|x| {
                x.side == Side::Grey
                    && x.reach == ReachClass::Foot
                    && cost.get(x.hex).is_some_and(|d| d <= CORE_REACH)
                    && !held(x.hex)
            });
            if joined.len() < 2 && near {
                out.push(format!("no road joins {} to a city", c.name));
            }
            if let Some(o) = joined.iter().find(|o| o.side != Side::Grey && o.pos != c.pos) {
                out.push(format!("a road joins the capitals {} and {}", c.name, o.name));
            }
        }
    }
    // As many as asked.
    if g.cities.len() != plan.cities as usize {
        out.push(format!("{} cities, {} asked", g.cities.len(), plan.cities));
    }
    let held = g.cities.iter().filter(|x| x.side != Side::Grey).count();
    if held != usize::from(cfg.sides) {
        out.push(format!("{held} capitals for {} sides", cfg.sides));
    }
    for (kind, want, word) in
        [(TileType::Temple, temple_count(cfg, plan), "temples"), (TileType::Ruin, count(cfg.ruins, cfg, plan), "ruins")]
    {
        let have = g.terrain.cells().iter().filter(|t| **t == kind).count();
        if have != want {
            out.push(format!("{have} {word}, {want} asked"));
        }
    }
    let at = |class: ReachClass| g.cities.iter().filter(|x| x.reach == class).count();
    if cfg.sea_cities && at(ReachClass::Sea) == 0 {
        out.push("sea_cities is on, and no city is reached by sea".to_string());
    }
    if cfg.fly_cities && at(ReachClass::Air) == 0 {
        out.push("fly_cities is on, and no city is reached through the air".to_string());
    }
    // Apart and off the edge.
    let gap = cfg.min_gap(plan);
    for (i, a) in g.cities.iter().enumerate() {
        if u32::from(g.terrain.edge_distance(a.hex)) < cfg.edge_margin {
            out.push(format!("{} is at the map's edge", a.name));
        }
        if let Some(b) = g.cities[i + 1..].iter().find(|b| a.hex.distance(b.hex) < gap) {
            out.push(format!("{} and {} are nearer than {gap}", a.name, b.name));
        }
    }
    // Fair.
    for f in g.fairness.iter().filter(|f| !f.ok()) {
        out.push(format!("unfair: {} is {:.2}, at most {}", f.name, f.value, f.limit));
    }
    out
}
