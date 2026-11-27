//! The planner's warships (the sea units that carry fewer than two: the
//! ferries, `overseas`, carry the armies). They went with the ferries and
//! fought nobody; enemy transports crossed unhindered, and its own sailed
//! alone. Now each warship, in turns and in rounds:
//!
//! 1. attacks another side's units on the water within its reach, at the
//!    odds its style attacks at (a loaded transport first: its riders go
//!    down with it);
//! 2. else goes with the nearest of its side's ships at sea with riders
//!    (an escort, to stand with it where it waits or lands);
//! 3. else keeps its home waters: back to the nearest of its ports.
//!
//! A side that has ships that carry, or has seen another side's ships,
//! builds warships, one for every two of its ferries (at least one, at the
//! most `MAX_WARSHIPS`), at a port that can.
//!
//! Not a port: the C++ had no players.

use super::{Planner, daring, spare_leader, worth};
use crate::game::{Game, Sight};
use crate::orders::Order;
use crate::state::{CityId, Hex, Side, Travel, Unit, UnitId, UnitProd, hostile};

/// The most warships it builds.
const MAX_WARSHIPS: usize = 4;
/// What a ferry carries at the least (fewer: a warship).
const FERRY: u32 = 2;
/// How near one of its cities another side's ship is, at the most, for it
/// to want warships against it.
const NEAR_COAST: u32 = 15;

/// True if `unit` is a warship: it goes by sea and carries fewer than a
/// ferry.
pub(super) fn warship(game: &Game, unit: UnitId) -> bool {
    game.map.travel(unit) == Travel::Sea && game.map.carries(unit) < FERRY
}

impl Planner {
    /// The next warship's order, if one has something to do (see the
    /// module).
    pub(super) fn navy(&mut self, game: &Game, (side, sight): (Side, &Sight)) -> Option<Order> {
        let map = &game.map;
        let ships: Vec<&Unit> = map
            .units()
            .of_side(side)
            .filter(|u| map.contains(u.pos()) && u.movement > 0 && warship(game, u.id()))
            .filter(|u| !self.done.contains(&u.id()))
            .collect();
        let (dare, _, _) = daring(&self.style, game);
        for ship in ships {
            self.done.push(ship.id());
            let here = ship.pos();
            // Those aboard go with it.
            let mut stack: Vec<UnitId> = vec![ship.id()];
            if map.open_water(here) {
                stack.extend(
                    map.units_at(here)
                        .iter()
                        .copied()
                        .filter(|id| id.side == side && *id != ship.id() && map.travel(*id) == Travel::Land),
                );
            }
            let range = game.known_range(ship, sight);
            // 1. Another side's units on the water it can get to and beat:
            // the hex most worth sinking first (riders count).
            let mut prey: Vec<Hex> = map
                .units()
                .iter()
                .filter(|u| u.side() != side && u.side() != Side::Grey && map.contains(u.pos()))
                .filter(|u| map.open_water(u.pos()) && sight.sees(u.pos()) && range.cost(u.pos()).is_some())
                .map(|u| u.pos())
                .collect();
            prey.sort_by_key(|h| (h.row, h.col));
            prey.dedup();
            let worth_at = |at: Hex| -> f64 {
                map.units_at(at)
                    .iter()
                    .filter_map(|id| map.units().get(*id))
                    .map(|u| worth(u.fighting_power(), game))
                    .sum()
            };
            let mut sunk: Vec<(f64, Hex)> = prey.into_iter().map(|at| (worth_at(at), at)).collect();
            sunk.sort_by(|a, b| b.0.total_cmp(&a.0).then((a.1.row, a.1.col).cmp(&(b.1.row, b.1.col))));
            for (_, at) in sunk {
                let odds = game.battle_forecast(&stack, at).map_or(100, |f| f.odds);
                if odds >= dare && !self.is_blocked(at, game) {
                    if let Some(units) = spare_leader(game, stack.clone(), at, dare) {
                        self.done.extend(units.iter().copied());
                        return Some(Order::Move { units, to: at });
                    }
                }
            }
            // 2. With the nearest of its ships at sea with riders.
            let escorted = map
                .units()
                .of_side(side)
                .filter(|u| u.id() != ship.id() && map.contains(u.pos()) && map.open_water(u.pos()))
                .filter(|u| map.travel(u.id()) == Travel::Sea && map.carries(u.id()) >= FERRY)
                .filter(|u| map.units_at(u.pos()).iter().any(|id| map.travel(*id) == Travel::Land))
                .min_by_key(|u| (u.pos().distance(here), u.pos().row, u.pos().col));
            if let Some(ferry) = escorted {
                let to = ferry.pos();
                if to.distance(here) <= 1 {
                    continue;
                }
                // (Beside it, on open water nobody else stands on: or on
                // it, with room.)
                let beside = map
                    .neighbours(to)
                    .chain([to])
                    .filter(|h| map.open_water(*h) && !hostile(map, side, *h) && range.cost(*h).is_some())
                    .filter(|h| super::wary::room(game, side, &stack, *h))
                    .min_by_key(|h| (h.distance(here), h.row, h.col));
                if let Some(to) = beside {
                    return Some(Order::Move { units: stack, to });
                }
                if let Some(order) = super::overseas::sail_to(game, (side, sight), ship, &stack[1..], to) {
                    return Some(order);
                }
                continue;
            }
            // 3. Home waters: in or beside the nearest of its ports.
            let port = map
                .cities()
                .iter()
                .filter(|c| c.side == side && map.neighbours(c.pos).any(|h| map.open_water(h)))
                .min_by_key(|c| (c.pos.distance(here), c.pos.row, c.pos.col));
            if let Some(port) = port {
                if map.city_at(here).is_some() || here.distance(port.pos) <= 1 {
                    continue;
                }
                if let Some(order) = super::overseas::sail_to(game, (side, sight), ship, &stack[1..], port.pos) {
                    return Some(order);
                }
            }
        }
        None
    }

    /// A port of its to build a warship at, and what: when it has ships
    /// that carry or has seen another side's ships, and has fewer warships
    /// than one for every two of its ferries (at least one, at the most
    /// `MAX_WARSHIPS`), built or being built; at a port that can build one
    /// and keep it (`can`), and builds no ship now.
    pub(super) fn wants_warship(
        &mut self,
        game: &Game,
        (side, sight): (Side, &Sight),
        can: &dyn Fn(&UnitProd) -> bool,
    ) -> Option<(CityId, usize)> {
        let map = &game.map;
        let units = map.units();
        let kind_of = |p: &UnitProd| units.kind_named(&p.basename).and_then(|k| units.kind(k));
        let sea = |p: &UnitProd| kind_of(p).is_some_and(|k| k.travel == Travel::Sea);
        let war = |p: &UnitProd| kind_of(p).is_some_and(|k| k.travel == Travel::Sea && k.carries < FERRY);
        let own = || map.cities().iter().filter(|c| c.side == side);
        let ferries = units
            .of_side(side)
            .filter(|u| map.contains(u.pos()) && map.travel(u.id()) == Travel::Sea && map.carries(u.id()) >= FERRY)
            .count();
        // (Another side's ships near its cities; or a crossing of its own to
        // go with. Not for a transport idle in port: blue built eight a game
        // for one, and lost each in a port that fell.)
        let mine: Vec<Hex> = own().map(|c| c.pos).collect();
        let theirs = map.units().iter().any(|u| {
            u.side() != side
                && u.side() != Side::Grey
                && map.travel(u.id()) == Travel::Sea
                && sight.sees(u.pos())
                && mine.iter().any(|h| h.distance(u.pos()) <= NEAR_COAST)
        });
        let crossing = ferries > 0 && !self.targets_across(game, side, sight).is_empty();
        if !theirs && !crossing {
            return None;
        }
        let have = units.of_side(side).filter(|u| map.contains(u.pos()) && warship(game, u.id())).count()
            + own().filter(|c| c.production().is_some_and(war)).count();
        let wanted = (ferries / 2).clamp(1, MAX_WARSHIPS);
        if have >= wanted {
            return None;
        }
        // (Not in a port another side could take next turn: the ship goes
        // down with it.)
        own()
            .filter(|c| c.production().is_none_or(|p| !sea(p)))
            .filter(|c| super::threat(game, side, c.pos, sight) <= 0.0)
            .find_map(|c| c.units.iter().position(|p| war(p) && can(p)).map(|i| (c.id, i)))
    }
}
