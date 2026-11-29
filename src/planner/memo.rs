//! What the planner works out again and again, kept between its orders:
//! its free units' ranges, and the reach of the other sides' stacks
//! (`wary`). Each order changes little of the map (a stack moves, a battle
//! is fought), and a range is a search of everything within a unit's
//! movement: worked out anew for every unit and every order, they were
//! most of a game's time. A range sees only the hexes within its movement
//! and one more (a step costs a point at least), and what it sees of them
//! is who stands there, how strong, with how much movement, and who holds
//! the city: so it is kept until one of those changes within that
//! distance, and is the same as the one worked out anew. (With fog of war
//! what a side knows changes as its units go: in turns nothing is kept; in
//! rounds nothing goes while the orders are given, and what it knows is
//! the same all the round, so they are kept as without fog.)
//!
//! Not a port: the C++ had no players.

use std::rc::Rc;

use crate::game::{Game, Sight};
use crate::state::hash::FastMap;
use crate::state::{Hex, MoveCostId, MoveRange, Side, Unit, UnitId};

/// A unit as a range sees it: where, its movement (and a turn's, which a
/// blessing raises: the others' reach is of a turn's), and how strong.
type Seen = (UnitId, Hex, (u32, u32), u32);

#[derive(Default)]
pub(super) struct Memo {
    /// The round and side it was last asked for, the map's terrain then,
    /// its units and who held its cities.
    at: Option<(u32, Side, u64)>,
    units: Vec<Seen>,
    cities: Vec<(Hex, Side)>,
    /// A unit's range: by the unit, where it stood, its movement and its
    /// prices.
    ranges: FastMap<(UnitId, Hex, u32, MoveCostId), Rc<MoveRange>>,
    /// Another side's stack's reach (`wary::foes`): by where it stands and
    /// who it is, and how far it looks.
    pub(super) foes: FastMap<(Hex, Vec<UnitId>), (Rc<MoveRange>, u32)>,
}

impl Memo {
    /// Before an order: what changed since the last forgets what it could
    /// have changed (all of it, in another round or for another side, or
    /// when the terrain changed, or with fog of war).
    pub(super) fn refresh(&mut self, game: &Game, side: Side) {
        let map = &game.map;
        // (Without fog of war, kept from round to round too, where nothing
        // changed: what it knows of the map is all of it. A seventh of a
        // game's time was the others' reach, worked out anew each round.)
        let round = if game.setup().fog.on() { game.turn() } else { 0 };
        let at = (round, side, map.terrain_revision());
        let mut units: Vec<Seen> = map
            .units()
            .iter()
            .filter(|u| map.contains(u.pos()))
            .map(|u| (u.id(), u.pos(), (u.movement, u.base_move_points), u.fighting_power()))
            .collect();
        units.sort_by_key(|(id, ..)| (id.side.index(), id.index, id.generation));
        let cities: Vec<(Hex, Side)> = map.cities().iter().map(|c| (c.pos, c.side)).collect();
        if self.at != Some(at) || changes_sight(game) || cities.len() != self.cities.len() {
            self.ranges.clear();
            self.foes.clear();
        } else {
            let mut changed: Vec<Hex> = Vec::new();
            let (mut i, mut j) = (0, 0);
            let key = |s: &Seen| (s.0.side.index(), s.0.index, s.0.generation);
            while i < self.units.len() || j < units.len() {
                match (self.units.get(i), units.get(j)) {
                    (Some(a), Some(b)) if key(a) == key(b) => {
                        if a != b {
                            changed.extend([a.1, b.1]);
                        }
                        (i, j) = (i + 1, j + 1);
                    }
                    (Some(a), Some(b)) if key(a) < key(b) => {
                        changed.push(a.1);
                        i += 1;
                    }
                    (Some(_), Some(b)) => {
                        changed.push(b.1);
                        j += 1;
                    }
                    (Some(a), None) => {
                        changed.push(a.1);
                        i += 1;
                    }
                    (None, Some(b)) => {
                        changed.push(b.1);
                        j += 1;
                    }
                    (None, None) => break,
                }
            }
            changed.extend(self.cities.iter().zip(&cities).filter(|(a, b)| a != b).map(|(_, b)| b.0));
            changed.sort_by_key(|h| (h.row, h.col));
            changed.dedup();
            if !changed.is_empty() {
                let near = |from: Hex, reach: u32| changed.iter().any(|h| h.distance(from) <= reach + 1);
                self.ranges.retain(|(_, at, movement, _), _| !near(*at, *movement));
                self.foes.retain(|(at, _), (_, reach)| !near(*at, *reach));
            }
        }
        (self.at, self.units, self.cities) = (Some(at), units, cities);
    }

    /// `unit`'s range as its side knows the map (`Game::known_range`).
    pub(super) fn range(&mut self, game: &Game, unit: &Unit, sight: &Sight) -> Rc<MoveRange> {
        if changes_sight(game) {
            return Rc::new(game.known_range(unit, sight));
        }
        let key = (unit.id(), unit.pos(), unit.movement, unit.move_cost);
        self.ranges.entry(key).or_insert_with(|| Rc::new(game.known_range(unit, sight))).clone()
    }
}

/// True if what a side knows of the map may change between its orders: with
/// fog of war, in turns (its units go as it gives them orders). In rounds
/// they go when the round plays out.
fn changes_sight(game: &Game) -> bool {
    game.setup().fog.on() && game.setup().mode != crate::setup::Mode::Rounds
}
