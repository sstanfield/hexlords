//! The planner across the water (the owner's word, 2026-11-25: "other maps
//! (including random) will require the AI to handle sea and air attacks";
//! on ondaril one side's island was never attacked, and never left). What
//! the land armies cannot walk to, the planner goes to by air or by sea:
//!
//! - **The land.** Its walkers' land, in pieces (`Lands`): the hexes a unit
//!   of its that walks can go between, at the prices of every kind of its
//!   that walks. Its *main* piece is the one with most of its cities; a
//!   city on another piece is *across* (`Planner::across`), wherever that
//!   piece is, and whoever holds it.
//! - **A wing.** While there is a city across, its flyers are not gathered
//!   into the armies that walk (a stack goes only where all of it can, and
//!   flyers among walkers walk): they go as a wing of their own, gather at
//!   the city of its main piece nearest to what is across, and go for the
//!   city across most worth it (`Planner::fly`). Its cities build flyers
//!   for it, while it has fewer than a stack of them.
//! - **Ferries.** A port of its main piece builds a ship that carries (one;
//!   two once it holds `TWO_FERRIES` cities), if the sea joins it to the
//!   land across. In port the ship takes on the units the planner sends it
//!   (`Planner::recruit`), and sails when it is full, or after
//!   `LOADING_TURNS` with a few aboard, to the water beside the city across
//!   most worth it: from there those aboard attack the city (the rules let
//!   them, from the ship), or land on the hex beside them nearest to it,
//!   and are an army of that land then. The ship goes back to its port for
//!   more (`Planner::ferry`). With nothing across, a ship is sent home for
//!   good (its upkeep).
//!
//! What it keeps between turns is the ships' loading (since when), and lost
//! with a saved game's reload as the rest of the planner's memory is: an
//! empty ship in port starts loading again.
//!
//! Not a port: the C++ had no players.

use std::rc::Rc;

use super::{Planner, advance, daring, strongest_stack};
use crate::game::{Game, Sight};
use crate::orders::Order;
use crate::setup::Fog;
use crate::state::{City, CityId, Hex, MAX_STACK, Map, MoveCost, Side, Travel, Unit, UnitId, hostile, step_cost};

/// How many turns a ship in port waits for more aboard before it sails with
/// those it has (`LEAST_ABOARD` at the least).
const LOADING_TURNS: u32 = 3;
const LEAST_ABOARD: usize = 2;
/// How far a unit is sent to a ship that loads (hexes).
const RECRUIT_REACH: u32 = 15;
/// From how many cities it keeps two ferries.
const TWO_FERRIES: usize = 12;
/// What a crossing counts for, in hexes, against a city on its own land
/// (`Planner::targets_across`).
const CROSSING: u32 = 6;

/// The pieces of the land a side's walkers go between: a number for each
/// hex (0: none walks there).
pub(super) struct Lands {
    cols: usize,
    piece: Vec<u32>,
}

impl Lands {
    /// The piece `hex` is on (0: none).
    pub(super) fn of(&self, hex: Hex) -> u32 {
        self.piece.get(usize::from(hex.row) * self.cols + usize::from(hex.col)).copied().unwrap_or(0)
    }
}

/// The pieces of `map`'s land for walkers that go at the prices `costs`
/// (one way, at any of them, joins two hexes); with total fog, land the
/// side has never seen is land that joins (it may be: it goes to see).
fn lands(map: &Map, costs: &[MoveCost], unseen: &dyn Fn(Hex) -> bool) -> Lands {
    let (rows, cols) = (usize::from(map.rows()), usize::from(map.cols()));
    let mut piece = vec![0u32; rows * cols];
    let at = |h: Hex| usize::from(h.row) * cols + usize::from(h.col);
    let walks = |h: Hex| {
        unseen(h)
            || map.tile(h).is_some_and(|t| costs.iter().any(|c| c.entry(t.kind).is_some() || (t.road && c.bridge > 0)))
    };
    let joins = |a: Hex, b: Hex| unseen(a) || unseen(b) || costs.iter().any(|c| step_cost(map, c, a, b).is_some());
    let mut next = 0;
    for row in 0..map.rows() {
        for col in 0..map.cols() {
            let start = Hex::new(row, col);
            if piece[at(start)] != 0 || !walks(start) {
                continue;
            }
            next += 1;
            piece[at(start)] = next;
            let mut todo = vec![start];
            while let Some(here) = todo.pop() {
                for there in map.neighbours(here) {
                    if piece[at(there)] == 0 && walks(there) && (joins(here, there) || joins(there, here)) {
                        piece[at(there)] = next;
                        todo.push(there);
                    }
                }
            }
        }
    }
    Lands { cols, piece }
}

/// What it knows of the land this turn: its pieces and its main one.
pub(super) struct Across {
    lands: Rc<Lands>,
    main: u32,
}

impl Across {
    /// True if `hex` is on a piece of land other than its main one.
    pub(super) fn far(&self, hex: Hex) -> bool {
        let piece = self.lands.of(hex);
        piece != 0 && piece != self.main
    }

    pub(super) fn piece(&self, hex: Hex) -> u32 {
        self.lands.of(hex)
    }

    pub(super) fn main(&self) -> u32 {
        self.main
    }
}

/// What it worked the land out from last: the turn and side; the land's
/// look (the tiles, and with total fog what it has seen) and its walkers'
/// kinds; the pieces.
pub(super) type Remembered = ((u32, Side), (u64, Vec<usize>), Rc<Lands>, u32);

/// A number for how the land looks to `side`: each tile's ground and road,
/// and with total fog whether it has seen it.
fn look(map: &Map, sight: &Sight, total: bool) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for row in 0..map.rows() {
        for col in 0..map.cols() {
            let hex = Hex::new(row, col);
            let t = map.tile(hex).map_or(0u64, |t| t.kind as u64 * 2 + u64::from(t.road));
            let seen = if total { u64::from(sight.knows(hex)) } else { 0 };
            h = (h ^ (t * 2 + seen)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    h
}

impl Planner {
    /// The land as it knows it this turn (`Lands`), and its main piece.
    pub(super) fn across(&mut self, game: &Game, side: Side, sight: &Sight) -> Across {
        let map = &game.map;
        let now = (game.turn(), side);
        if let Some((when, _, lands, main)) = &self.lands {
            if *when == now {
                return Across { lands: lands.clone(), main: *main };
            }
        }
        // Its walkers' kinds: those it has, and those its cities build.
        let units = map.units();
        let walker = |k: &&crate::state::UnitKind| k.travel == Travel::Land && k.commander == 0;
        let mut kinds: Vec<usize> = units
            .of_side(side)
            .filter_map(|u| units.kind_of(u))
            .chain(
                map.cities()
                    .iter()
                    .filter(|c| c.side == side)
                    .flat_map(|c| c.units.iter())
                    .filter_map(|p| units.kind_named(&p.basename).and_then(|k| units.kind(k))),
            )
            .filter(walker)
            .filter_map(|k| units.kinds().iter().position(|o| std::ptr::eq(o, k)))
            .collect();
        kinds.sort_unstable();
        kinds.dedup();
        let total = game.setup().fog == Fog::Total;
        let key = (look(map, sight, total), kinds.clone());
        let lands = match &self.lands {
            Some((_, was, lands, _)) if *was == key => lands.clone(),
            _ => {
                let costs: Vec<MoveCost> = kinds.iter().map(|i| units.kinds()[*i].cost).collect();
                let unseen = |h: Hex| total && !sight.knows(h);
                Rc::new(lands(map, &costs, &unseen))
            }
        };
        // Its main piece: the one with most of its cities (else its units).
        let mut count: Vec<(u32, usize)> = Vec::new();
        let mut add = |piece: u32| {
            if piece == 0 {
                return;
            }
            match count.iter_mut().find(|(p, _)| *p == piece) {
                Some((_, n)) => *n += 1,
                None => count.push((piece, 1)),
            }
        };
        let own: Vec<Hex> = map.cities().iter().filter(|c| c.side == side).map(|c| c.pos).collect();
        if own.is_empty() {
            units.of_side(side).filter(|u| map.contains(u.pos())).for_each(|u| add(lands.of(u.pos())));
        } else {
            own.iter().for_each(|h| add(lands.of(*h)));
        }
        let main = count.iter().max_by_key(|(p, n)| (*n, std::cmp::Reverse(*p))).map_or(0, |(p, _)| *p);
        self.lands = Some((now, key, lands.clone(), main));
        Across { lands, main }
    }

    /// The cities it knows of across (on a piece other than its main one),
    /// not its own, that it does not leave be, and that are worth the
    /// crossing: as near to one of its cities as the nearest to take on its
    /// own land is, the crossing counted as `CROSSING` hexes more (its
    /// own land first: an island's side sent its flyers and its ships to
    /// the mainland while six cities of its island were nobody's, and lost
    /// its capital). With nothing to take on its own land, all of them.
    pub(super) fn targets_across<'a>(&mut self, game: &'a Game, side: Side, sight: &Sight) -> Vec<&'a City> {
        let across = self.across(game, side, sight);
        let map = &game.map;
        let own: Vec<Hex> = map.cities().iter().filter(|c| c.side == side).map(|c| c.pos).collect();
        let near = |h: Hex| own.iter().map(|o| o.distance(h)).min().unwrap_or(0);
        let open = |c: &&City| c.side != side && sight.knows(c.pos) && !self.is_blocked(c.pos, game);
        let home = map
            .cities()
            .iter()
            .filter(open)
            .filter(|c| across.piece(c.pos) == across.main())
            .map(|c| near(c.pos))
            .min();
        map.cities()
            .iter()
            .filter(open)
            .filter(|c| across.far(c.pos))
            .filter(|c| home.is_none_or(|home| near(c.pos) + CROSSING <= home))
            .collect()
    }

    /// Its flyers across the water (see the module): one order for a stack
    /// of its wing, or none (they have theirs, or there is nothing across).
    /// `free`: its units free to go; `heed`: an order made wary.
    pub(super) fn fly(
        &mut self,
        game: &Game,
        (side, sight): (Side, &Sight),
        free: &[&Unit],
        heed: &dyn Fn(&Planner, Order) -> Option<Order>,
    ) -> Option<Order> {
        let map = &game.map;
        let flyers: Vec<&Unit> = free
            .iter()
            .copied()
            .filter(|u| map.travel(u.id()) == Travel::Air && !map.is_commander(u.id()) && !self.done.contains(&u.id()))
            .collect();
        if flyers.is_empty() {
            return None;
        }
        let targets: Vec<Hex> = self.targets_across(game, side, sight).iter().map(|c| c.pos).collect();
        if targets.is_empty() {
            return None;
        }
        let across = self.across(game, side, sight);
        // Where the wing gathers: its city of the main piece nearest to what
        // is across.
        let near = |h: Hex| targets.iter().map(|t| t.distance(h)).min().unwrap_or(u32::MAX);
        let base = map
            .cities()
            .iter()
            .filter(|c| c.side == side && across.piece(c.pos) == across.main())
            .min_by_key(|c| (near(c.pos), c.pos.row, c.pos.col))
            .map(|c| c.pos);
        let all = flyers.len();
        let mut hexes: Vec<Hex> = flyers.iter().map(|u| u.pos()).collect();
        hexes.sort_by_key(|h| (near(*h), h.row, h.col));
        hexes.dedup();
        for here in hexes {
            let stack: Vec<&Unit> = flyers.iter().copied().filter(|u| u.pos() == here).collect();
            let ids: Vec<UnitId> = stack.iter().map(|u| u.id()).collect();
            self.done.extend(ids.iter().copied());
            let lead = stack.iter().copied().min_by_key(|u| u.movement)?;
            let blocked = |h: Hex| self.is_blocked(h, game);
            // Too few by themselves: to the base, where the others come.
            let small = ids.len() < self.style.muster && all > ids.len();
            if let Some(base) = base.filter(|b| small && *b != here) {
                if let Some(order) =
                    advance(game, (side, sight), (&ids, lead), base, &blocked).and_then(|o| heed(self, o))
                {
                    return Some(order);
                }
            }
            if small && base == Some(here) {
                continue;
            }
            // (A city across; not, as an army with no city to go for does,
            // a stack on its own land.)
            let target = self.objective_among(game, (side, sight), here, lead, ids.len(), &|c| across.far(c.pos));
            let Some(target) = target.filter(|t| across.far(*t)) else {
                continue;
            };
            // Within reach, and the odds were not enough to strike: they wait
            // for more.
            if ids
                .iter()
                .all(|id| map.units().get(*id).is_some_and(|u| game.known_range(u, sight).cost(target).is_some()))
            {
                continue;
            }
            if let Some(order) =
                advance(game, (side, sight), (&ids, lead), target, &blocked).and_then(|o| heed(self, o))
            {
                return Some(order);
            }
        }
        None
    }

    /// Its ships that carry (see the module): one order for a ship or those
    /// aboard it, or none. Every ship, and every unit aboard one at sea, is
    /// done with when it gives none: the other orders leave them be.
    pub(super) fn ferry(&mut self, game: &Game, (side, sight): (Side, &Sight), staying: &[UnitId]) -> Option<Order> {
        let map = &game.map;
        let ships: Vec<&Unit> = map
            .units()
            .of_side(side)
            .filter(|u| map.contains(u.pos()) && map.carries(u.id()) > 0 && !self.done.contains(&u.id()))
            .collect();
        if ships.is_empty() {
            return None;
        }
        let targets: Vec<CityId> = self.targets_across(game, side, sight).iter().map(|c| c.id).collect();
        let across = self.across(game, side, sight);
        for ship in ships {
            let here = ship.pos();
            self.done.push(ship.id());
            let at_sea = map.city_at(here).is_none();
            let aboard: Vec<UnitId> = map
                .units_at(here)
                .iter()
                .copied()
                .filter(|id| *id != ship.id() && map.travel(*id) == Travel::Land)
                .filter(|id| at_sea || !staying.contains(id))
                .collect();
            if at_sea {
                self.done.extend(aboard.iter().copied());
            }
            if targets.is_empty() {
                // Nothing across: those aboard land anywhere they can, and an
                // empty ship goes home for good.
                if at_sea && !aboard.is_empty() {
                    if let Some(order) = self.land(game, (side, sight), &aboard, None) {
                        return Some(order);
                    }
                    continue;
                }
                self.loading.retain(|(id, _)| *id != ship.id());
                return Some(Order::Disband { units: vec![ship.id()] });
            }
            let mut riders: Vec<UnitId> = aboard.iter().copied().filter(|id| !map.is_commander(*id)).collect();
            let capacity = map.carries(ship.id()) as usize;
            riders.truncate(capacity);
            riders.extend(aboard.iter().copied().filter(|id| map.is_commander(*id)).take(1));
            if at_sea && !riders.is_empty() {
                if let Some(order) = self.sail_or_land(game, (side, sight), ship, &riders, &targets, &across) {
                    return Some(order);
                }
                continue;
            }
            if at_sea {
                // Empty at sea: back to the port nearest to it.
                let port = map
                    .cities()
                    .iter()
                    .filter(|c| c.side == side && across.piece(c.pos) == across.main())
                    .filter(|c| map.neighbours(c.pos).any(|h| map.open_water(h)))
                    .min_by_key(|c| (c.pos.distance(here), c.pos.row, c.pos.col))
                    .map(|c| c.pos);
                if let Some(order) = port.and_then(|p| sail(game, (side, sight), ship, &[], p)) {
                    return Some(order);
                }
                continue;
            }
            // In port: it loads, and sails when it is full, or has waited
            // long enough with a few aboard.
            let since = match self.loading.iter().find(|(id, _)| *id == ship.id()) {
                Some((_, since)) => *since,
                None => {
                    self.loading.push((ship.id(), game.turn()));
                    game.turn()
                }
            };
            let soldiers = riders.iter().filter(|id| !map.is_commander(**id)).count();
            let waited = game.turn().saturating_sub(since) >= LOADING_TURNS;
            if soldiers >= capacity || (waited && soldiers >= LEAST_ABOARD.min(capacity)) {
                self.done.extend(riders.iter().copied());
                if let Some(order) = self.sail_or_land(game, (side, sight), ship, &riders, &targets, &across) {
                    self.loading.retain(|(id, _)| *id != ship.id());
                    return Some(order);
                }
            } else {
                // (Those aboard wait with it.)
                self.done.extend(riders.iter().copied());
            }
        }
        None
    }

    /// Units sent to a ship that loads, in its port: the free walkers of the
    /// main piece nearest to it, as many as it has room for. One order, or
    /// none.
    pub(super) fn recruit(&mut self, game: &Game, (side, sight): (Side, &Sight), free: &[&Unit]) -> Option<Order> {
        let map = &game.map;
        if self.loading.is_empty() {
            return None;
        }
        let across = self.across(game, side, sight);
        for (ship, _) in self.loading.clone() {
            let Some(ship) = map.units().get(ship) else { continue };
            let port = ship.pos();
            if map.city_at(port).is_none_or(|c| c.side != side) {
                continue;
            }
            let there = map.units_at(port).iter().filter(|id| map.travel(**id) == Travel::Land).count();
            let room = (map.carries(ship.id()) as usize).saturating_sub(there.saturating_sub(1));
            if room == 0 {
                continue;
            }
            let mut near: Vec<&Unit> = free
                .iter()
                .copied()
                .filter(|u| {
                    u.pos() != port
                        && map.travel(u.id()) == Travel::Land
                        && !map.is_commander(u.id())
                        && !self.done.contains(&u.id())
                        && across.piece(u.pos()) == across.piece(port)
                        && u.pos().distance(port) <= RECRUIT_REACH
                })
                .collect();
            near.sort_by_key(|u| (u.pos().distance(port), u.id().index));
            let Some(first) = near.first().copied() else { continue };
            let from = first.pos();
            let ids: Vec<UnitId> = near.iter().filter(|u| u.pos() == from).map(|u| u.id()).take(room).collect();
            self.done.extend(ids.iter().copied());
            let blocked = |h: Hex| self.is_blocked(h, game);
            if let Some(order) = advance(game, (side, sight), (&ids, first), port, &blocked) {
                return Some(order);
            }
        }
        None
    }

    /// A ship with `riders` aboard (at sea, or setting out from its port):
    /// those aboard attack the city across from beside it, or land; or the
    /// ship sails on toward the water beside the city across most worth it.
    fn sail_or_land(
        &mut self,
        game: &Game,
        (side, sight): (Side, &Sight),
        ship: &Unit,
        riders: &[UnitId],
        targets: &[CityId],
        across: &Across,
    ) -> Option<Order> {
        let map = &game.map;
        let here = ship.pos();
        // Where it goes: of the water it can get to, beside a city across or
        // beside land of the city's piece; the soonest there, and nearest to
        // the city, of the city most worth it.
        let mut far = ship.clone();
        far.movement = u32::MAX / 2;
        let range = game.known_range(&far, sight);
        let moves = f64::from(ship.base_move_points.max(1));
        let mut best: Option<(f64, Hex, Hex)> = None;
        for id in targets {
            let Some(city) = map.cities().get(*id) else { continue };
            let value = f64::from(20 + city.income * 3 + if city.side == Side::Grey { 0 } else { 10 });
            let piece = across.piece(city.pos);
            // (Where it is too, which its range leaves out.)
            for (water, cost) in std::iter::once((here, 0)).chain(range.reachable()) {
                if !map.open_water(water) {
                    continue;
                }
                let shore = map
                    .neighbours(water)
                    .filter(|h| across.piece(*h) == piece)
                    .min_by_key(|h| (h.distance(city.pos), h.row, h.col));
                let Some(shore) = shore else { continue };
                // (In turns, at sea and then ashore; where it is, on a tie.)
                let turns = f64::from(cost) / moves + f64::from(shore.distance(city.pos)) / 4.0;
                let score = value / (1.0 + turns);
                let better = best.is_none_or(|(s, w, _)| score > s || (score == s && water == here && w != here));
                if better {
                    best = Some((score, water, shore));
                }
            }
        }
        let (_, water, shore) = best?;
        if water != here {
            return sail(game, (side, sight), ship, riders, water);
        }
        // There: the city beside them, if the odds are good enough; else
        // ashore, beside it.
        if let Some(city) = map.city_at(shore).filter(|c| c.side != side) {
            let stack = strongest_stack(game, riders.to_vec(), city.pos);
            let forecast = game.battle_forecast(&stack, city.pos);
            let (dare, _, _) = daring(&self.style, game);
            if forecast.map_or(100, |f| f.odds) >= dare || crate::agents::siege(game, side, city.pos, forecast) {
                return Some(Order::Move { units: stack, to: city.pos });
            }
        }
        self.land(game, (side, sight), riders, Some(shore))
    }

    /// Those aboard a ship at sea step ashore: on the land beside it nearest
    /// to `toward` (anywhere, if none) where they have room and nobody
    /// else's units are.
    fn land(
        &self,
        game: &Game,
        (side, sight): (Side, &Sight),
        riders: &[UnitId],
        toward: Option<Hex>,
    ) -> Option<Order> {
        let map = &game.map;
        let first = map.units().get(*riders.first()?)?;
        let here = first.pos();
        let goal = toward.unwrap_or(here);
        let fits = |h: Hex| {
            let there = map.units_at(h);
            there.iter().all(|id| id.side == side) && there.len() + riders.len() <= MAX_STACK + 1
        };
        let reach = |h: Hex| {
            riders.iter().all(|id| map.units().get(*id).is_some_and(|u| game.known_range(u, sight).cost(h).is_some()))
        };
        let to = map
            .neighbours(here)
            .filter(|h| !map.open_water(*h) && !hostile(map, side, *h) && fits(*h) && reach(*h))
            .min_by_key(|h| (h.distance(goal), h.row, h.col))?;
        Some(Order::Move { units: riders.to_vec(), to })
    }

    /// The best city for `lead`'s stack of `size` from `here` of those
    /// `among` lets it go for (`objective`, with a filter).
    pub(super) fn objective_among(
        &self,
        game: &Game,
        (side, sight): (Side, &Sight),
        here: Hex,
        lead: &Unit,
        size: usize,
        among: &dyn Fn(&City) -> bool,
    ) -> Option<Hex> {
        self.objective_of(game, (side, sight), (here, lead, size), among)
    }

    /// A city of its that builds a ship it no longer wants (it has as many
    /// as it wants, or nothing is across), and has not begun the next.
    pub(super) fn ship_surplus(&mut self, game: &Game, (side, sight): (Side, &Sight)) -> Option<CityId> {
        let map = &game.map;
        let units = map.units();
        let sea = |p: &crate::state::UnitProd| {
            units.kind_named(&p.basename).and_then(|k| units.kind(k)).is_some_and(|k| k.travel == Travel::Sea)
        };
        let building =
            map.cities().iter().find(|c| c.side == side && c.production().is_some_and(sea) && c.progress == 0)?;
        let own = map.cities().iter().filter(|c| c.side == side).count();
        let wanted = if own >= TWO_FERRIES { 2 } else { 1 };
        let have = units.of_side(side).filter(|u| map.contains(u.pos()) && map.carries(u.id()) > 1).count();
        let across = !self.targets_across(game, side, sight).is_empty();
        (have >= wanted || !across).then_some(building.id)
    }

    /// Which city to build a ship that carries in, if it wants one (see the
    /// module): a port of its main piece the sea joins to land across, the
    /// nearest to a city across, that can build one and keep it; what it
    /// builds there. `Err` if it wants one and none can keep it (its taxes
    /// are spent on its units' upkeep: it makes room).
    pub(super) fn wants_ship(
        &mut self,
        game: &Game,
        (side, sight): (Side, &Sight),
        affordable: &dyn Fn(&crate::state::UnitProd) -> bool,
    ) -> Option<Result<(CityId, usize), ()>> {
        let map = &game.map;
        let units = map.units();
        let carrier = |p: &crate::state::UnitProd| {
            units
                .kind_named(&p.basename)
                .and_then(|k| units.kind(k))
                .map_or(0, |k| if k.travel == Travel::Sea { k.carries } else { 0 })
        };
        let own = || map.cities().iter().filter(|c| c.side == side);
        let wanted = if own().count() >= TWO_FERRIES { 2 } else { 1 };
        let have = units.of_side(side).filter(|u| map.contains(u.pos()) && map.carries(u.id()) > 1).count();
        let building = own().filter(|c| c.production().is_some_and(|p| carrier(p) > 1)).count();
        if have + building >= wanted {
            // One done that waits for the gold: it makes room, and the gold
            // comes (an island's side waited for its ship for sixty rounds).
            let waits = own().any(|c| {
                c.production().is_some_and(|p| carrier(p) > 1)
                    && crate::game::CityState::of(c) == crate::game::CityState::Waiting
                    && c.production().is_some_and(|p| game.gold(side) < p.cost)
            });
            return waits.then_some(Err(()));
        }
        let targets: Vec<Hex> = self.targets_across(game, side, sight).iter().map(|c| c.pos).collect();
        if targets.is_empty() {
            return None;
        }
        let across = self.across(game, side, sight);
        let pieces: Vec<u32> = {
            let mut p: Vec<u32> = targets.iter().map(|t| across.piece(*t)).collect();
            p.sort_unstable();
            p.dedup();
            p
        };
        let near = |h: Hex| targets.iter().map(|t| t.distance(h)).min().unwrap_or(u32::MAX);
        let mut ports: Vec<&City> = own()
            .filter(|c| across.piece(c.pos) == across.main())
            .filter(|c| c.units.iter().any(|p| carrier(p) > 1))
            .filter(|c| sea_joins(map, c.pos, &|h| pieces.contains(&across.piece(h))))
            .collect();
        if ports.is_empty() {
            return None;
        }
        // (A port that can pay for one: none, and it has to make room.)
        ports.retain(|c| c.units.iter().any(|p| carrier(p) > 1 && affordable(p)));
        // (An idle one first: one at work loses what it has done.)
        ports.sort_by_key(|c| (c.production().is_some(), near(c.pos), c.pos.row, c.pos.col));
        let Some(port) = ports.first() else { return Some(Err(())) };
        let i = (0..port.units.len())
            .filter(|i| carrier(&port.units[*i]) > 1 && affordable(&port.units[*i]))
            .max_by_key(|i| (carrier(&port.units[*i]), std::cmp::Reverse(port.units[*i].cost)))?;
        Some(Ok((port.id, i)))
    }
}

/// True if the open water beside `port` joins, by open water, the water
/// beside a hex that `shore` takes.
fn sea_joins(map: &Map, port: Hex, shore: &dyn Fn(Hex) -> bool) -> bool {
    let cols = usize::from(map.cols());
    let at = |h: Hex| usize::from(h.row) * cols + usize::from(h.col);
    let mut seen = vec![false; usize::from(map.rows()) * cols];
    let mut todo: Vec<Hex> = map.neighbours(port).filter(|h| map.open_water(*h)).collect();
    for h in &todo {
        seen[at(*h)] = true;
    }
    while let Some(here) = todo.pop() {
        if map.neighbours(here).any(|h| h != port && shore(h)) {
            return true;
        }
        for there in map.neighbours(here) {
            if !seen[at(there)] && map.open_water(there) {
                seen[at(there)] = true;
                todo.push(there);
            }
        }
    }
    false
}

/// The ship's step this turn toward `to` (open water, or a port), with
/// those aboard: a move of them all, or none.
fn sail(game: &Game, (side, sight): (Side, &Sight), ship: &Unit, riders: &[UnitId], to: Hex) -> Option<Order> {
    let map = &game.map;
    let room = |h: Hex| {
        let there = map.units_at(h);
        let more = there.iter().filter(|id| **id != ship.id() && !riders.contains(id)).count();
        there.iter().all(|id| id.side == side) && more + 1 + riders.len() <= MAX_STACK + 1
    };
    let (step, _) = game.known_step_toward(ship, to, &room, sight)?;
    if step == ship.pos() || hostile(map, side, step) {
        return None;
    }
    let mut units = vec![ship.id()];
    units.extend_from_slice(riders);
    Some(Order::Move { units, to: step })
}
