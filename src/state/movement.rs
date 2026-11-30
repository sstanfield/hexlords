//! Where a unit can go: the cheapest cost to reach each hex.
//!
//! C++: src/state/mapmove.cpp (Map::selectUnit, Map::deSelectUnit and the flood
//! fill behind them). The C++ wrote the costs into the tiles and made a single
//! pass, so a cost could be higher than the cheapest path's. This is Dijkstra's
//! algorithm, which always finds the cheapest (deviation D3), and the result is a
//! value of its own instead of fields in the map.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use super::hex::Hex;
use super::map::Map;
use super::terrain::{MoveCost, TileType};
use super::units::{Side, Unit};

/// The cheapest movement cost from an origin to each hex within a limit.
///
/// Kept as the box of rows and columns around the hexes in reach, not the
/// whole map's: a range is a few dozen hexes, and kept by the thousand
/// (the planners' `memo`), each of them the map's size was much of the time
/// a game took, made and let go.
#[derive(Clone, Debug)]
pub struct MoveRange {
    origin: Hex,
    /// The box's first row and column, and its width.
    row0: u16,
    col0: u16,
    width: u16,
    /// Row-major within the box. `None`: out of reach (or the origin).
    cost: Vec<Option<u32>>,
}

impl PartialEq for MoveRange {
    /// The same origin and the same hexes in reach at the same costs (in
    /// boxes of whatever size).
    fn eq(&self, other: &MoveRange) -> bool {
        self.origin == other.origin && self.reachable().eq(other.reachable())
    }
}

impl Eq for MoveRange {}

impl MoveRange {
    /// A range from what costs what on a whole map of `cols` columns
    /// (row-major: `None`, out of reach), kept as its box.
    fn of_map(origin: Hex, cols: u16, full: &[Option<u32>]) -> MoveRange {
        let cols_n = usize::from(cols).max(1);
        let reached = || full.iter().enumerate().filter(|(_, c)| c.is_some()).map(|(i, _)| (i / cols_n, i % cols_n));
        let (mut rows, mut cols_in) = ((usize::MAX, 0), (usize::MAX, 0));
        for (row, col) in reached() {
            (rows.0, rows.1) = (rows.0.min(row), rows.1.max(row));
            (cols_in.0, cols_in.1) = (cols_in.0.min(col), cols_in.1.max(col));
        }
        MoveRange::boxed(origin, (rows, cols_in), |row, col| full[row * cols_n + col])
    }

    /// The range of the hexes in the box `(rows, cols)` (first and last of
    /// each; an empty one if the first is `usize::MAX`), each at `cost`.
    fn boxed(
        origin: Hex,
        (rows, cols): ((usize, usize), (usize, usize)),
        cost: impl Fn(usize, usize) -> Option<u32>,
    ) -> MoveRange {
        if rows.0 == usize::MAX || cols.0 == usize::MAX || rows.0 > rows.1 || cols.0 > cols.1 {
            return MoveRange { origin, row0: 0, col0: 0, width: 0, cost: Vec::new() };
        }
        let width = cols.1 - cols.0 + 1;
        let cells: Vec<Option<u32>> = (rows.0..=rows.1)
            .flat_map(|row| (cols.0..=cols.1).map(move |col| (row, col)))
            .map(|(r, c)| cost(r, c))
            .collect();
        MoveRange { origin, row0: rows.0 as u16, col0: cols.0 as u16, width: width as u16, cost: cells }
    }

    /// Where the unit stood when the range was computed.
    pub fn origin(&self) -> Hex {
        self.origin
    }

    /// The movement points it takes to get to `hex`, if it can be reached. The
    /// origin itself has no cost: it is `None`, like every hex out of reach.
    pub fn cost(&self, hex: Hex) -> Option<u32> {
        if hex.row < self.row0 || hex.col < self.col0 || hex.col - self.col0 >= self.width {
            return None;
        }
        let (row, col) = (usize::from(hex.row - self.row0), usize::from(hex.col - self.col0));
        *self.cost.get(row * usize::from(self.width) + col)?
    }

    /// The box's last row (one past it), for going over it.
    fn rows_end(&self) -> usize {
        let width = usize::from(self.width);
        if width == 0 { usize::from(self.row0) } else { usize::from(self.row0) + self.cost.len() / width }
    }

    /// Where two units can both go (a stack): the hexes in both ranges, at the
    /// dearer of the two costs.
    pub fn both(&self, other: &MoveRange) -> MoveRange {
        let rows = (usize::from(self.row0.max(other.row0)), self.rows_end().min(other.rows_end()));
        let cols = (
            usize::from(self.col0.max(other.col0)),
            (usize::from(self.col0) + usize::from(self.width)).min(usize::from(other.col0) + usize::from(other.width)),
        );
        if rows.0 >= rows.1 || cols.0 >= cols.1 {
            return MoveRange::boxed(self.origin, ((usize::MAX, 0), (usize::MAX, 0)), |_, _| None);
        }
        MoveRange::boxed(self.origin, ((rows.0, rows.1 - 1), (cols.0, cols.1 - 1)), |row, col| {
            let hex = Hex::new(row as u16, col as u16);
            Some(self.cost(hex)?.max(other.cost(hex)?))
        })
    }

    /// The cost of every hex of `map`, row-major (a test's, against a
    /// search of its own).
    #[cfg(test)]
    fn whole(&self, map: &Map) -> Vec<Option<u32>> {
        let hexes = (0..map.rows()).flat_map(|row| (0..map.cols()).map(move |col| Hex::new(row, col)));
        hexes.map(|hex| self.cost(hex)).collect()
    }

    /// Every hex in reach, with its cost, in row-major order.
    pub fn reachable(&self) -> impl Iterator<Item = (Hex, u32)> + '_ {
        let width = usize::from(self.width).max(1);
        let (row0, col0) = (usize::from(self.row0), usize::from(self.col0));
        self.cost
            .iter()
            .enumerate()
            .filter_map(move |(i, c)| c.map(|c| (Hex::new((row0 + i / width) as u16, (col0 + i % width) as u16), c)))
    }
}

/// The hexes `unit` can reach with the movement points it has left, as a unit
/// of its side ([`passage`]: others' units are in its way, others' cities end
/// its move).
///
/// The unit may stand on terrain it could not enter (the demo's unit starts on a
/// mountain): only the hexes it moves into are paid for.
pub fn compute_range(map: &Map, unit: &Unit) -> MoveRange {
    match map.units().move_cost(unit.move_cost) {
        Some(costs) => {
            let side = unit.side();
            let steps = |from: Hex, to: Hex| attack_or_step(map, side, costs, from, to);
            reach_with(map, unit.pos(), &steps, unit.movement, &|hex| passage(map, side, hex))
        }
        None => MoveRange::of_map(unit.pos(), map.cols(), &[]),
    }
}

/// What an attack costs: the movement points a unit must have left beside
/// the units it attacks (the owner's rule, 2026-11-20). The attack then uses
/// up the rest of its movement for the turn (`Game::move_units`).
pub const ATTACK_COST: u16 = 2;

/// What a step from `from` into `to` costs a unit of `side` paying `costs`:
/// into another side's units (an attack), `ATTACK_COST`, if it could go
/// onto that ground at all; else [`step_cost`].
pub fn attack_or_step(map: &Map, side: Side, costs: &MoveCost, from: Hex, to: Hex) -> Option<u16> {
    let step = step_cost(map, costs, from, to)?;
    Some(if hostile(map, side, to) { ATTACK_COST } else { step })
}

/// What a hex is to a unit that would move into it.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Passage {
    /// It goes in, and on if it has the points.
    Open,
    /// It goes in, and its move ends there.
    Stop,
    /// It does not go in.
    Blocked,
}

/// What a hex is to a unit of `side`. Another side's units there can be
/// attacked (going in is a battle), and not gone through; another side's
/// city, or nobody's, can be gone into, which takes it if nobody is in it:
/// either way the move ends there. (Nothing blocks a hex yet.)
pub fn passage(map: &Map, side: Side, hex: Hex) -> Passage {
    let others = map.units_at(hex).iter().filter_map(|id| map.units().get(*id)).any(|u| u.side() != side);
    if others || map.city_at(hex).is_some_and(|city| city.side != side) { Passage::Stop } else { Passage::Open }
}

/// True if `hex` has units of a side other than `side`: going in is a battle.
pub fn hostile(map: &Map, side: Side, hex: Hex) -> bool {
    map.units_at(hex).iter().filter_map(|id| map.units().get(*id)).any(|u| u.side() != side)
}

/// True if a unit that pays `costs` could get from `from` to `to` over the
/// terrain, in as many turns as it takes, whoever stands on the way (units
/// move; the terrain stays), going only over the hexes `known` says it may
/// (with total fog of war, those its side has seen).
pub fn way_over_land(map: &Map, costs: &MoveCost, (from, to): (Hex, Hex), known: &dyn Fn(Hex) -> bool) -> bool {
    if !map.contains(from) || !map.contains(to) {
        return false;
    }
    let cols = usize::from(map.cols());
    let index = |h: Hex| usize::from(h.row) * cols + usize::from(h.col);
    let mut seen = vec![false; usize::from(map.rows()) * cols];
    seen[index(from)] = true;
    let mut queue = std::collections::VecDeque::from([from]);
    while let Some(hex) = queue.pop_front() {
        if hex == to {
            return true;
        }
        for next in map.neighbours(hex) {
            if !seen[index(next)] && known(next) && step_cost(map, costs, hex, next).is_some() {
                seen[index(next)] = true;
                queue.push_back(next);
            }
        }
    }
    false
}

/// Where `unit` gets to this turn on the cheapest way toward `target`, and
/// what that costs: the target itself if it is in reach, else the farthest
/// hex along that way that it can pay for (and that has room for it). `None`
/// if there is no way there, or it cannot take the first step.
pub fn step_toward(map: &Map, unit: &Unit, target: Hex) -> Option<(Hex, u32)> {
    step_toward_with(map, unit, target, &|hex| map.has_room(hex, unit.id()))
}

/// [`step_toward`], where `room` says which hexes have room (for a stack
/// that goes along with `unit`, say). Another side's units always have
/// room: going in is an attack.
pub fn step_toward_with(map: &Map, unit: &Unit, target: Hex, room: &dyn Fn(Hex) -> bool) -> Option<(Hex, u32)> {
    let costs = map.units().move_cost(unit.move_cost)?;
    let steps = |from: Hex, to: Hex| step_cost(map, costs, from, to);
    step_toward_by(map, (unit, target), room, (&|hex| passage(map, unit.side(), hex), &steps))
}

/// What a step from a hex to its neighbour costs a unit, or `None` if it
/// cannot be made: [`step_cost`] on the terrain, or as the rules see it
/// (onto a ship, over land never seen: `Game::known_range`).
pub type Steps<'a> = &'a dyn Fn(Hex, Hex) -> Option<u16>;

/// [`step_toward_with`], where `open` says what each hex is to the unit and
/// `steps` what each step costs it (as its side knows the map, say:
/// `Game::known_step_toward`).
pub fn step_toward_by(
    map: &Map,
    (unit, target): (&Unit, Hex),
    room: &dyn Fn(Hex) -> bool,
    (open, steps): (&dyn Fn(Hex) -> Passage, Steps),
) -> Option<(Hex, u32)> {
    let side = unit.side();
    let cols = usize::from(map.cols());
    let index = |h: Hex| usize::from(h.row) * cols + usize::from(h.col);
    let size = usize::from(map.rows()) * cols;
    let origin = unit.pos();
    if !map.contains(origin) || !map.contains(target) || target == origin {
        return None;
    }
    // The cheapest way to every hex, and the hex it came from (in a grid
    // kept from search to search: `Trail`).
    with_trail(|t| {
        t.begin(size);
        t.set(index(origin), 0, None);
        let mut queue = BinaryHeap::from([Reverse((0u32, origin))]);
        while let Some(Reverse((spent, hex))) = queue.pop() {
            if t.best(index(hex)) != Some(spent) {
                continue;
            }
            // (The target's way is known for good once it comes off the queue:
            // the rest of the map would change nothing of it.)
            if hex == target {
                break;
            }
            if hex != origin && open(hex) == Passage::Stop {
                continue; // a city on the way: the move would end there
            }
            for next in map.neighbours(hex) {
                if open(next) == Passage::Blocked {
                    continue;
                }
                let Some(step) = steps(hex, next) else { continue };
                let total = spent + u32::from(step);
                if t.best(index(next)).is_none_or(|old| total < old) {
                    t.set(index(next), total, Some(hex));
                    queue.push(Reverse((total, next)));
                }
            }
        }
        t.best(index(target))?;
        // Back from the target: the first hex that is paid for, and has room.
        let mut way = vec![target];
        while let Some(prev) = t.from(index(*way.last()?)) {
            if prev == origin {
                break;
            }
            way.push(prev);
        }
        way.into_iter().find_map(|hex| {
            let cost = t.best(index(hex))?;
            let room = hostile(map, side, hex) || room(hex);
            (cost <= unit.movement && room).then_some((hex, cost))
        })
    })
}

/// The hexes [`step_toward_by`] finds a way to from where `unit` stands
/// (by row, then column): whatever its target, a hex it has no way to is
/// one it gives no step toward. One search for many targets.
pub fn reach_by(map: &Map, unit: &Unit, (open, steps): (&dyn Fn(Hex) -> Passage, Steps)) -> Vec<bool> {
    let cols = usize::from(map.cols());
    let index = |h: Hex| usize::from(h.row) * cols + usize::from(h.col);
    let mut seen = vec![false; usize::from(map.rows()) * cols];
    let origin = unit.pos();
    if !map.contains(origin) {
        return seen;
    }
    seen[index(origin)] = true;
    let mut queue = vec![origin];
    while let Some(hex) = queue.pop() {
        if hex != origin && open(hex) == Passage::Stop {
            continue;
        }
        for next in map.neighbours(hex) {
            if seen[index(next)] || open(next) == Passage::Blocked || steps(hex, next).is_none() {
                continue;
            }
            seen[index(next)] = true;
            queue.push(next);
        }
    }
    seen
}

/// [`reach_with`] with no limit, as it goes: it searches only as far as it
/// must to give the cost of the way to a hex (the whole of the reach, for
/// one it has no way to), and keeps what it found for the next. The same
/// costs.
pub struct Ways<'a> {
    map: &'a Map,
    open: Box<dyn Fn(Hex) -> Passage + 'a>,
    steps: Box<dyn Fn(Hex, Hex) -> Option<u16> + 'a>,
    origin: Hex,
    best: Vec<Option<u32>>,
    done: Vec<bool>,
    queue: BinaryHeap<Reverse<(u32, Hex)>>,
}

impl<'a> Ways<'a> {
    pub fn new(
        map: &'a Map,
        origin: Hex,
        open: Box<dyn Fn(Hex) -> Passage + 'a>,
        steps: Box<dyn Fn(Hex, Hex) -> Option<u16> + 'a>,
    ) -> Ways<'a> {
        let size = usize::from(map.rows()) * usize::from(map.cols());
        let mut ways = Ways {
            map,
            open,
            steps,
            origin,
            best: vec![None; size],
            done: vec![false; size],
            queue: BinaryHeap::new(),
        };
        if map.contains(origin) {
            let i = ways.index(origin);
            ways.best[i] = Some(0);
            ways.queue.push(Reverse((0, origin)));
        }
        ways
    }

    fn index(&self, h: Hex) -> usize {
        usize::from(h.row) * usize::from(self.map.cols()) + usize::from(h.col)
    }

    /// What the way to `target` costs, if there is one (none to where it
    /// stands).
    pub fn cost(&mut self, target: Hex) -> Option<u32> {
        if !self.map.contains(target) || target == self.origin {
            return None;
        }
        let t = self.index(target);
        while !self.done[t] {
            let Some(Reverse((spent, hex))) = self.queue.pop() else { break };
            let i = self.index(hex);
            if self.done[i] || self.best[i] != Some(spent) {
                continue;
            }
            self.done[i] = true;
            if hex != self.origin && (self.open)(hex) == Passage::Stop {
                continue;
            }
            for next in self.map.neighbours(hex) {
                if (self.open)(next) == Passage::Blocked {
                    continue;
                }
                let Some(step) = (self.steps)(hex, next) else { continue };
                let total = spent + u32::from(step);
                let n = self.index(next);
                if self.best[n].is_none_or(|old| total < old) {
                    self.best[n] = Some(total);
                    self.queue.push(Reverse((total, next)));
                }
            }
        }
        if self.done[t] { self.best[t] } else { None }
    }
}

/// What a step from `from` to the neighbouring hex `to` costs, or `None` if it
/// cannot be made.
///
/// A step is paid for by the terrain it enters. A step *along a road*, from a
/// hex that joins roads (it has a road, or it is a city) onto a hex with a
/// road, costs the unit's road price instead, or its bridge price over water,
/// if that is cheaper or the terrain cannot be entered at all. So a bridge
/// and a mountain pass can only be entered along the road, and a road is no
/// help to a unit that crosses it. A unit without a road price pays for the
/// terrain as if no road were there.
///
/// A ship ([`MoveCost::sails`]) goes under a bridge, from wherever it comes,
/// for its bridge price if it has one (the owner, 2026-11-27: a little more
/// than open water), else for its water price.
pub fn step_cost(map: &Map, costs: &MoveCost, from: Hex, to: Hex) -> Option<u16> {
    let tile = map.tile(to)?;
    if tile.kind == TileType::Water && tile.road && costs.sails() && costs.bridge > 0 {
        return Some(costs.bridge);
    }
    let terrain = costs.entry(tile.kind);
    if tile.road && map.joins_roads(from) {
        let along = if tile.kind == TileType::Water { costs.bridge } else { costs.road };
        if along > 0 {
            return Some(terrain.map_or(along, |t| t.min(along)));
        }
    }
    terrain
}

/// The cheapest cost from `origin` to every hex that costs at most `limit` to
/// reach, at the prices in `costs` (see [`step_cost`]), whoever is on the way.
pub fn reach(map: &Map, origin: Hex, costs: &MoveCost, limit: u32) -> MoveRange {
    reach_with(map, origin, &|from, to| step_cost(map, costs, from, to), limit, &|_| Passage::Open)
}

/// The cheapest way from `origin` to `to` for a unit that pays `costs`, with
/// what each hex is to it (`passage`), at most `limit` points: each hex of it
/// after the origin, with what it costs to get that far. `None` if there is
/// no such way.
pub fn path_with(
    map: &Map,
    (origin, to): (Hex, Hex),
    steps: Steps,
    limit: u32,
    passage: &dyn Fn(Hex) -> Passage,
) -> Option<Vec<(Hex, u32)>> {
    if !map.contains(origin) || !map.contains(to) || origin == to {
        return None;
    }
    let cols = usize::from(map.cols());
    let index = |h: Hex| usize::from(h.row) * cols + usize::from(h.col);
    let size = usize::from(map.rows()) * cols;
    with_trail(|t| {
        t.begin(size);
        t.set(index(origin), 0, None);
        let mut queue = BinaryHeap::from([Reverse((0u32, origin))]);
        while let Some(Reverse((spent, hex))) = queue.pop() {
            if t.best(index(hex)) != Some(spent) {
                continue;
            }
            // (The way to `to` is known for good once it comes off the queue:
            // every hex of it came off before, and the rest of the map would
            // change nothing of it. Its cost is the range's there,
            // `reach_with`: the same search, stopped sooner.)
            if hex == to {
                break;
            }
            if hex != origin && passage(hex) == Passage::Stop {
                continue;
            }
            for next in map.neighbours(hex) {
                if passage(next) == Passage::Blocked {
                    continue;
                }
                let Some(step) = steps(hex, next) else { continue };
                let total = spent + u32::from(step);
                if total <= limit && t.best(index(next)).is_none_or(|old| total < old) {
                    t.set(index(next), total, Some(hex));
                    queue.push(Reverse((total, next)));
                }
            }
        }
        t.best(index(to))?;
        let mut way = vec![(to, t.best(index(to))?)];
        while let Some(prev) = t.from(index(way.last()?.0)) {
            if prev == origin {
                break;
            }
            way.push((prev, t.best(index(prev))?));
        }
        way.reverse();
        Some(way)
    })
}

/// The same, with what each hex is to the one who moves (see [`passage`]).
pub fn reach_with(map: &Map, origin: Hex, steps: Steps, limit: u32, passage: &dyn Fn(Hex) -> Passage) -> MoveRange {
    if !map.contains(origin) {
        return MoveRange::of_map(origin, map.cols(), &[]);
    }
    // (In a scratch grid kept from search to search, as long as no search
    // is under way in this one's steps: the map's size made and cleared
    // for every range was much of a game's time.)
    SCRATCH.with(|scratch| match scratch.try_borrow_mut() {
        Ok(mut grid) => search_range(map, origin, (steps, limit, passage), &mut grid),
        Err(_) => search_range(map, origin, (steps, limit, passage), &mut Scratch::default()),
    })
}

thread_local! {
    static SCRATCH: std::cell::RefCell<Scratch> = std::cell::RefCell::new(Scratch::default());
}

thread_local! {
    static TRAIL: std::cell::RefCell<Trail> = std::cell::RefCell::new(Trail::default());
}

/// Run `f` with the grid kept for the searches for a way (`path_with`,
/// `step_toward_by`), or a new one if a search is under way in it (one
/// started from within another's steps). A way's two grids, the cost and
/// where it came from, made the map's size anew for every search, were
/// much of the time a saved game took to load.
fn with_trail<R>(f: impl FnOnce(&mut Trail) -> R) -> R {
    TRAIL.with(|trail| match trail.try_borrow_mut() {
        Ok(mut grid) => f(&mut grid),
        Err(_) => f(&mut Trail::default()),
    })
}

/// The cheapest cost found to each hex of a search for a way, and the hex
/// it came from; a cell is of this search if its mark is this search's.
#[derive(Default)]
struct Trail {
    search: u32,
    mark: Vec<u32>,
    best: Vec<u32>,
    from: Vec<Option<Hex>>,
}

impl Trail {
    fn begin(&mut self, size: usize) {
        if self.mark.len() < size {
            self.mark.resize(size, 0);
            self.best.resize(size, 0);
            self.from.resize(size, None);
        }
        self.search = self.search.wrapping_add(1);
        if self.search == 0 {
            self.mark.fill(0);
            self.search = 1;
        }
    }

    fn best(&self, i: usize) -> Option<u32> {
        (self.mark[i] == self.search).then(|| self.best[i])
    }

    fn from(&self, i: usize) -> Option<Hex> {
        if self.mark[i] == self.search { self.from[i] } else { None }
    }

    fn set(&mut self, i: usize, cost: u32, from: Option<Hex>) {
        (self.mark[i], self.best[i], self.from[i]) = (self.search, cost, from);
    }
}

/// A grid of costs as large as the map, kept between searches: a cell is
/// of this search if its mark is this search's, so nothing is cleared.
/// It also keeps what each hex is to the one who moves (`passage`, asked
/// once a hex in a search, not once for each of its neighbours), and the
/// buckets of the search's queue.
#[derive(Default)]
struct Scratch {
    search: u32,
    mark: Vec<u32>,
    best: Vec<u32>,
    pass_mark: Vec<u32>,
    pass: Vec<Passage>,
    buckets: std::collections::VecDeque<Vec<u32>>,
    spare: Vec<Vec<u32>>,
}

impl Scratch {
    /// Begin a search on a map of `size` hexes.
    fn begin(&mut self, size: usize) {
        if self.mark.len() < size {
            self.mark.resize(size, 0);
            self.best.resize(size, 0);
            self.pass_mark.resize(size, 0);
            self.pass.resize(size, Passage::Open);
        }
        self.search = self.search.wrapping_add(1);
        if self.search == 0 {
            self.mark.fill(0);
            self.pass_mark.fill(0);
            self.search = 1;
        }
        while let Some(bucket) = self.buckets.pop_front() {
            self.spare.push(bucket);
        }
    }

    /// What `hex` (at `i`) is to the one who moves: asked of `passage` the
    /// first time in a search.
    fn passage(&mut self, i: usize, hex: Hex, passage: &dyn Fn(Hex) -> Passage) -> Passage {
        if self.pass_mark[i] != self.search {
            (self.pass_mark[i], self.pass[i]) = (self.search, passage(hex));
        }
        self.pass[i]
    }

    /// Queue `i` at `cost`, `base` being the cost of the first bucket.
    fn push(&mut self, base: u32, cost: u32, i: u32) {
        let slot = (cost - base) as usize;
        while self.buckets.len() <= slot {
            let bucket = self.spare.pop().unwrap_or_default();
            self.buckets.push_back(bucket);
        }
        self.buckets[slot].push(i);
    }

    fn get(&self, i: usize) -> Option<u32> {
        (self.mark[i] == self.search).then(|| self.best[i])
    }

    fn set(&mut self, i: usize, cost: u32) {
        (self.mark[i], self.best[i]) = (self.search, cost);
    }
}

/// `reach_with`'s search, in `grid`.
fn search_range(
    map: &Map,
    origin: Hex,
    (steps, limit, passage): (Steps, u32, &dyn Fn(Hex) -> Passage),
    grid: &mut Scratch,
) -> MoveRange {
    let cols = usize::from(map.cols());
    let index = |h: Hex| usize::from(h.row) * cols + usize::from(h.col);
    grid.begin(usize::from(map.rows()) * cols);
    grid.set(index(origin), 0);
    let (mut rows, mut cols_in) = ((usize::MAX, 0), (usize::MAX, 0));
    // A bucket for each cost from the cheapest still to be looked at
    // (`base`) on (the steps are small): each hex ends with the cheapest
    // cost of all the ways within the limit, whatever the order a cost's
    // hexes are looked at in, as on the binary heap it was.
    let mut base = 0u32;
    grid.push(base, 0, index(origin) as u32);
    let hex_at = |i: usize| Hex::new((i / cols) as u16, (i % cols) as u16);
    while let Some(front) = grid.buckets.front_mut() {
        let Some(at) = front.pop() else {
            if let Some(empty) = grid.buckets.pop_front() {
                grid.spare.push(empty);
            }
            base += 1;
            continue;
        };
        let (at, spent) = (at as usize, base);
        if grid.get(at) != Some(spent) {
            continue; // a cheaper way here was found after this entry was queued
        }
        let hex = hex_at(at);
        if hex != origin && grid.passage(at, hex, passage) == Passage::Stop {
            continue; // the move ends here
        }
        for next in map.neighbours(hex) {
            let i = index(next);
            if grid.passage(i, next, passage) == Passage::Blocked {
                continue;
            }
            let Some(step) = steps(hex, next) else { continue };
            let total = spent + u32::from(step);
            if total <= limit && grid.get(i).is_none_or(|old| total < old) {
                grid.set(i, total);
                let (row, col) = (usize::from(next.row), usize::from(next.col));
                (rows.0, rows.1) = (rows.0.min(row), rows.1.max(row));
                (cols_in.0, cols_in.1) = (cols_in.0.min(col), cols_in.1.max(col));
                grid.push(base, total, i as u32);
            }
        }
    }
    let at = index(origin);
    MoveRange::boxed(origin, (rows, cols_in), |row, col| {
        let i = row * cols + col;
        if i == at { None } else { grid.get(i) }
    })
}

/// One of the units that go together (`reach_together`): what each hex is
/// to it, what a step costs it, and what it has left to spend.
pub struct Walker<'a> {
    pub passage: &'a dyn Fn(Hex) -> Passage,
    pub steps: Steps<'a>,
    pub left: u32,
}

/// A way units took together so far: where it has got to, what it has cost
/// each of them, the one it goes on from, and the largest share any of
/// them has spent of what it had (of [`WHOLE`]).
struct Leg {
    hex: Hex,
    spent: Vec<u32>,
    from: Option<usize>,
    share: u64,
    /// Another way to the same hex costs none of them more.
    beaten: bool,
}

/// All of what a unit has left, as a `Leg`'s share counts it.
const WHOLE: u64 = 55_440;

/// Where units that pay different prices can go together (`reach_together`):
/// the hexes with one way to them that every one of the units can pay for.
pub struct Together {
    origin: Hex,
    cols: u16,
    legs: Vec<Leg>,
    /// Row-major: of the ways to each hex, the one that leaves them most.
    best: Vec<Option<usize>>,
    /// The least any of them had to spend.
    least: u32,
}

impl Together {
    /// The hexes they can all go to, each at a cost in points of the one
    /// that had the least: its share of that, by the unit the way is
    /// dearest for.
    pub fn range(&self) -> MoveRange {
        let cost = |leg: &usize| (self.legs[*leg].share * u64::from(self.least)).div_ceil(WHOLE).max(1) as u32;
        let full: Vec<Option<u32>> = self.best.iter().map(|b| b.as_ref().map(cost)).collect();
        MoveRange::of_map(self.origin, self.cols, &full)
    }

    /// The way to `to` that leaves them most: each hex after the origin,
    /// with what it has cost each of them (in the walkers' order) by then.
    /// `None` if they cannot all get there.
    pub fn way(&self, to: Hex) -> Option<Vec<(Hex, Vec<u32>)>> {
        if to.col >= self.cols {
            return None;
        }
        let mut at = (*self.best.get(usize::from(to.row) * usize::from(self.cols) + usize::from(to.col))?)?;
        let mut way = Vec::new();
        while let Some(from) = self.legs[at].from {
            way.push((self.legs[at].hex, self.legs[at].spent.clone()));
            at = from;
        }
        way.reverse();
        Some(way)
    }
}

/// Where `walkers` can go together from `origin`: every hex with a way to
/// it that each of them can pay for with what it has left, a hex shut to
/// one of them being shut to all, and a hex that ends one's move ending
/// theirs. Units that pay different prices do not have one cheapest way:
/// a way dear for one may be cheap for another. So every way that is not
/// beaten (another to the same hex costing none of them more) is followed,
/// the ones that leave them most first.
pub fn reach_together(map: &Map, origin: Hex, walkers: &[Walker]) -> Together {
    let cols = usize::from(map.cols());
    let index = |h: Hex| usize::from(h.row) * cols + usize::from(h.col);
    let size = usize::from(map.rows()) * cols;
    let least = walkers.iter().map(|w| w.left).min().unwrap_or(0);
    let mut together = Together { origin, cols: map.cols(), legs: Vec::new(), best: vec![None; size], least };
    if !map.contains(origin) || walkers.is_empty() {
        return together;
    }
    let passage = |hex: Hex| {
        let mut worst = Passage::Open;
        for walker in walkers {
            match (walker.passage)(hex) {
                Passage::Blocked => return Passage::Blocked,
                Passage::Stop => worst = Passage::Stop,
                Passage::Open => {}
            }
        }
        worst
    };
    // The ways to each hex that are not beaten.
    let mut ways: Vec<Vec<usize>> = vec![Vec::new(); size];
    together.legs.push(Leg { hex: origin, spent: vec![0; walkers.len()], from: None, share: 0, beaten: false });
    ways[index(origin)].push(0);
    let mut queue = BinaryHeap::from([Reverse((0u64, 0usize))]);
    while let Some(Reverse((_, at))) = queue.pop() {
        if together.legs[at].beaten {
            continue;
        }
        let hex = together.legs[at].hex;
        if hex != origin && passage(hex) == Passage::Stop {
            continue; // the move ends here
        }
        for next in map.neighbours(hex) {
            if next == origin || passage(next) == Passage::Blocked {
                continue;
            }
            let mut spent = together.legs[at].spent.clone();
            let mut share = 0u64;
            let mut paid = true;
            for (i, walker) in walkers.iter().enumerate() {
                let Some(step) = (walker.steps)(hex, next) else {
                    paid = false;
                    break;
                };
                spent[i] += u32::from(step);
                if spent[i] > walker.left {
                    paid = false;
                    break;
                }
                share = share.max(u64::from(spent[i]) * WHOLE / u64::from(walker.left.max(1)));
            }
            if !paid {
                continue;
            }
            let there = &mut ways[index(next)];
            let no_dearer = |a: &[u32], b: &[u32]| a.iter().zip(b).all(|(a, b)| a <= b);
            if there.iter().any(|leg| no_dearer(&together.legs[*leg].spent, &spent)) {
                continue;
            }
            for leg in there.iter() {
                if no_dearer(&spent, &together.legs[*leg].spent) {
                    together.legs[*leg].beaten = true;
                }
            }
            there.retain(|leg| !together.legs[*leg].beaten);
            let leg = together.legs.len();
            there.push(leg);
            together.legs.push(Leg { hex: next, spent, from: Some(at), share, beaten: false });
            queue.push(Reverse((share, leg)));
        }
    }
    for (i, there) in ways.iter().enumerate() {
        together.best[i] = there.iter().copied().min_by_key(|leg| (together.legs[*leg].share, *leg));
    }
    together.best[index(origin)] = None;
    together
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cav() -> MoveCost {
        MoveCost {
            grass: 2,
            forest: 4,
            swamp: 5,
            desert: 3,
            hill: 4,
            bridge: 1,
            road: 2,
            city: 1,
            ..MoveCost::default()
        }
    }

    fn grass() -> Map {
        Map::new(20, 20, TileType::Grass).unwrap()
    }

    fn set(map: &mut Map, row: u16, col: u16, kind: TileType) {
        map.tile_mut(Hex::new(row, col)).unwrap().kind = kind;
    }

    /// The same costs by repeated relaxation until nothing changes (Bellman-Ford):
    /// slow, and written without a queue so that it shares nothing with `reach`.
    fn brute_force(map: &Map, origin: Hex, costs: &MoveCost, limit: u32) -> Vec<Option<u32>> {
        let (rows, cols) = (map.rows(), map.cols());
        let at = |h: Hex| usize::from(h.row) * usize::from(cols) + usize::from(h.col);
        let mut best: Vec<Option<u32>> = vec![None; usize::from(rows) * usize::from(cols)];
        best[at(origin)] = Some(0);
        loop {
            let mut changed = false;
            for row in 0..rows {
                for col in 0..cols {
                    let hex = Hex::new(row, col);
                    for from in hex.neighbours(rows, cols) {
                        let Some(step) = step_cost(map, costs, from, hex) else { continue };
                        let Some(spent) = best[at(from)] else { continue };
                        let total = spent + u32::from(step);
                        if total <= limit && best[at(hex)].is_none_or(|old| total < old) {
                            best[at(hex)] = Some(total);
                            changed = true;
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }
        best[at(origin)] = None;
        best
    }

    #[test]
    fn open_grass_costs_two_a_step() {
        let map = grass();
        let origin = Hex::new(10, 10);
        let range = reach(&map, origin, &cav(), 6);
        assert_eq!(range.origin(), origin);
        assert_eq!(range.cost(origin), None);
        for n in map.neighbours(origin) {
            assert_eq!(range.cost(n), Some(2), "{n}");
        }
        // Straight up and down the column, and along the row.
        assert_eq!(range.cost(Hex::new(8, 10)), Some(4));
        assert_eq!(range.cost(Hex::new(7, 10)), Some(6));
        assert_eq!(range.cost(Hex::new(6, 10)), None);
        assert_eq!(range.cost(Hex::new(10, 13)), Some(6));
        assert_eq!(range.cost(Hex::new(10, 14)), None);
        // Three steps reach 1 + 6 + 12 + 18 hexes, less the origin.
        assert_eq!(range.reachable().count(), 36);
        assert!(range.reachable().all(|(_, c)| c == 2 || c == 4 || c == 6));
        // Off the map is out of reach.
        assert_eq!(range.cost(Hex::new(10, 20)), None);
        assert_eq!(range.cost(Hex::new(20, 10)), None);
    }

    #[test]
    fn the_limit_is_inclusive_and_zero_reaches_nothing() {
        let map = grass();
        let origin = Hex::new(10, 10);
        assert_eq!(reach(&map, origin, &cav(), 0).reachable().count(), 0);
        assert_eq!(reach(&map, origin, &cav(), 1).reachable().count(), 0);
        assert_eq!(reach(&map, origin, &cav(), 2).reachable().count(), 6);
        assert_eq!(reach(&map, origin, &cav(), 3).reachable().count(), 6);
    }

    #[test]
    fn terrain_costs_are_paid_on_entry() {
        let mut map = grass();
        set(&mut map, 10, 11, TileType::Forest);
        set(&mut map, 10, 12, TileType::Swamp);
        let range = reach(&map, Hex::new(10, 10), &cav(), 20);
        assert_eq!(range.cost(Hex::new(10, 11)), Some(4));
        // Into the swamp from the grass at (11, 11): 2 + 5. Through the forest it
        // would be 4 + 5.
        assert_eq!(range.cost(Hex::new(10, 12)), Some(7));
        // Past both: forest, then two grass steps (4 + 2 + 2), which beats going
        // through the swamp (2 + 5 + 2). Over open grass it would be 6.
        assert_eq!(range.cost(Hex::new(10, 13)), Some(8));
        let want = brute_force(&map, Hex::new(10, 10), &cav(), 20);
        assert_eq!(range.reachable().count(), want.iter().flatten().count());
    }

    #[test]
    fn a_mountain_wall_must_be_walked_around() {
        let mut map = grass();
        // A wall down column 12 from row 5 to row 15, with the unit to its left.
        for row in 5..=15 {
            set(&mut map, row, 12, TileType::Mountain);
        }
        let origin = Hex::new(10, 10);
        let range = reach(&map, origin, &cav(), 40);
        for row in 5..=15 {
            assert_eq!(range.cost(Hex::new(row, 12)), None, "the wall, row {row}");
        }
        // Just behind the wall: 3 columns away, but the way round is much longer.
        let behind = range.cost(Hex::new(10, 13)).unwrap();
        let open = reach(&grass(), origin, &cav(), 40).cost(Hex::new(10, 13)).unwrap();
        assert_eq!(open, 6);
        assert!(behind > open + 6, "{behind}");
        assert_eq!(Some(behind), brute_force(&map, origin, &cav(), 40)[10 * 20 + 13]);
        // With too few points the far side is out of reach.
        assert_eq!(reach(&map, origin, &cav(), 10).cost(Hex::new(10, 13)), None);
    }

    #[test]
    fn a_walled_in_pocket_is_out_of_reach() {
        let mut map = grass();
        let pocket = Hex::new(5, 5);
        for n in map.neighbours(pocket).collect::<Vec<_>>() {
            map.tile_mut(n).unwrap().kind = TileType::Water;
        }
        let range = reach(&map, Hex::new(10, 10), &cav(), 1000);
        assert_eq!(range.cost(pocket), None);
        // Everything else that is not water is reached.
        let grass_tiles = 20 * 20 - 6 - 1;
        assert_eq!(range.reachable().count(), grass_tiles - 1);
        // And from inside the pocket there is no way out.
        assert_eq!(reach(&map, pocket, &cav(), 1000).reachable().count(), 0);
    }

    #[test]
    fn a_unit_on_terrain_it_cannot_enter_can_still_leave() {
        // The demo's unit starts on a mountain.
        let mut map = grass();
        let origin = Hex::new(10, 10);
        set(&mut map, 10, 10, TileType::Mountain);
        let range = reach(&map, origin, &cav(), 4);
        assert_eq!(range.cost(origin), None);
        assert_eq!(range.reachable().count(), 18);
    }

    #[test]
    fn compute_range_uses_the_units_costs_and_movement() {
        let mut map = grass();
        let mc = map.acquire_move_cost(cav());
        let id = map.new_unit(Side::Black, "Cav", 3, 5, 4, mc);
        let origin = Hex::new(10, 10);
        map.place_unit(id, origin).unwrap();
        let range = compute_range(&map, map.units().get(id).unwrap());
        assert_eq!(range, reach(&map, origin, &cav(), 4));
        assert_eq!(range.reachable().count(), 18);
        // Selecting does not change the map: the costs are in the range.
        assert_eq!(map.to_text(), grass().to_text());
    }

    #[test]
    fn agrees_with_brute_force_on_random_maps() {
        // A small fixed-seed generator (no `rand`): the maps are the same every run.
        let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
        let mut next = move |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        for case in 0..40 {
            let mut map = grass();
            for row in 0..20 {
                for col in 0..20 {
                    // Mostly passable, with enough mountains and water to make walls.
                    let kind = match next(10) {
                        0..=3 => TileType::Grass,
                        4 => TileType::Forest,
                        5 => TileType::Swamp,
                        6 => TileType::Hill,
                        7 => TileType::Desert,
                        8 => TileType::Mountain,
                        _ => TileType::Water,
                    };
                    set(&mut map, row, col, kind);
                }
            }
            let origin = Hex::new(next(20) as u16, next(20) as u16);
            let limit = next(40) as u32;
            let got = reach(&map, origin, &cav(), limit);
            let want = brute_force(&map, origin, &cav(), limit);
            for row in 0..20 {
                for col in 0..20 {
                    let h = Hex::new(row, col);
                    assert_eq!(got.cost(h), want[usize::from(row) * 20 + usize::from(col)], "case {case}: {h}");
                }
            }
        }
    }

    /// The cheapest way to a hex (`path_with`, which stops searching once
    /// it has it) costs what the range says it costs (`reach_with`, which
    /// searches all of it), hex by hex along it, whatever ends a move on
    /// the way: `Game::move_units` takes one for the other.
    #[test]
    fn the_cheapest_way_costs_what_the_range_says() {
        let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next = move |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        for case in 0..30 {
            let mut map = grass();
            let mut stops = vec![false; 400];
            for row in 0..20 {
                for col in 0..20 {
                    let kind = match next(8) {
                        0..=3 => TileType::Grass,
                        4 => TileType::Forest,
                        5 => TileType::Hill,
                        6 => TileType::Mountain,
                        _ => TileType::Swamp,
                    };
                    set(&mut map, row, col, kind);
                    stops[usize::from(row) * 20 + usize::from(col)] = next(12) == 0;
                }
            }
            let passage = |h: Hex| {
                if stops[usize::from(h.row) * 20 + usize::from(h.col)] { Passage::Stop } else { Passage::Open }
            };
            let costs = cav();
            let steps = |from: Hex, to: Hex| step_cost(&map, &costs, from, to);
            let origin = Hex::new(next(20) as u16, next(20) as u16);
            let limit = next(30) as u32;
            let range = reach_with(&map, origin, &steps, limit, &passage);
            for row in 0..20 {
                for col in 0..20 {
                    let to = Hex::new(row, col);
                    let way = path_with(&map, (origin, to), &steps, limit, &passage);
                    assert_eq!(
                        way.as_ref().and_then(|w| w.last()).map(|(_, c)| *c),
                        range.cost(to),
                        "case {case}: {to}"
                    );
                    for (hex, cost) in way.iter().flatten() {
                        assert_eq!(Some(*cost), range.cost(*hex), "case {case}: {to} by {hex}");
                    }
                }
            }
        }
    }

    /// A unit that walks: roads are cheap, and it can cross bridges.
    fn foot() -> MoveCost {
        MoveCost { grass: 3, forest: 5, hill: 6, city: 2, road: 1, bridge: 2, ..MoveCost::default() }
    }

    fn road(map: &mut Map, row: u16, col: u16) {
        map.tile_mut(Hex::new(row, col)).unwrap().road = true;
    }

    #[test]
    fn a_step_along_a_road_costs_the_roads_price() {
        let mut map = grass();
        // A road along row 10 from column 5 to 9, through a forest at column 7.
        for col in 5..=9 {
            road(&mut map, 10, col);
        }
        set(&mut map, 10, 7, TileType::Forest);
        let (a, b, forest) = (Hex::new(10, 5), Hex::new(10, 6), Hex::new(10, 7));
        assert_eq!(step_cost(&map, &foot(), a, b), Some(1));
        assert_eq!(step_cost(&map, &foot(), b, forest), Some(1), "the road goes through the forest");
        // Onto the road from beside it, and off it again: the terrain's price.
        let beside = Hex::new(11, 6);
        assert!(beside.is_adjacent(b) && !map.tile(beside).unwrap().road);
        assert_eq!(step_cost(&map, &foot(), beside, b), Some(3));
        assert_eq!(step_cost(&map, &foot(), b, beside), Some(3));
        assert_eq!(step_cost(&map, &foot(), Hex::new(9, 7), forest), Some(5), "into the forest from beside the road");
        // A unit with no price for roads walks on them as on the ground under them.
        let no_roads = MoveCost { road: 0, ..foot() };
        assert_eq!(step_cost(&map, &no_roads, a, b), Some(3));
        // And a road is never dearer than the ground.
        let slow_roads = MoveCost { road: 9, ..foot() };
        assert_eq!(step_cost(&map, &slow_roads, a, b), Some(3));
        // Off the map is no step.
        assert_eq!(step_cost(&map, &foot(), a, Hex::new(40, 40)), None);
    }

    #[test]
    fn a_ship_goes_under_a_bridge_for_its_bridge_price() {
        let mut map = grass();
        // Column 10 a river, a road over it at row 10, a city on the bank at
        // the road's end.
        for row in 0..20 {
            set(&mut map, row, 10, TileType::Water);
        }
        for col in 8..=12 {
            road(&mut map, 10, col);
        }
        set(&mut map, 10, 9, TileType::City);
        let (bridge, above, city) = (Hex::new(10, 10), Hex::new(9, 10), Hex::new(10, 9));
        let ship = MoveCost { water: 2, city: 2, bridge: 3, ..MoveCost::default() };
        assert!(ship.sails() && !foot().sails());
        // From the water, and from the city along the road: its bridge price.
        assert_eq!(step_cost(&map, &ship, above, bridge), Some(3));
        assert_eq!(step_cost(&map, &ship, city, bridge), Some(3));
        // On out to open water: its water price.
        assert_eq!(step_cost(&map, &ship, bridge, Hex::new(11, 10)), Some(2));
        // A ship with no bridge price goes under for its water price (as
        // maps made before it did).
        assert_eq!(step_cost(&map, &MoveCost { bridge: 0, ..ship }, above, bridge), Some(2));
        // Those who walk cross it as before.
        assert_eq!(step_cost(&map, &foot(), city, bridge), Some(2));
    }

    #[test]
    fn a_bridge_and_a_pass_are_entered_only_along_the_road() {
        let mut map = grass();
        // Column 10 is a river with a bridge at row 10, and column 14 a
        // mountain range with a pass at row 10; a road runs along row 10.
        for row in 0..20 {
            set(&mut map, row, 10, TileType::Water);
            set(&mut map, row, 14, TileType::Mountain);
        }
        for col in 8..=16 {
            road(&mut map, 10, col);
        }
        let (bridge, pass) = (Hex::new(10, 10), Hex::new(10, 14));
        assert_eq!(step_cost(&map, &foot(), Hex::new(10, 9), bridge), Some(2));
        assert_eq!(step_cost(&map, &foot(), Hex::new(10, 13), pass), Some(1));
        // From the bank beside the road's end, the water is water.
        let bank = Hex::new(11, 9);
        assert!(bank.is_adjacent(bridge));
        assert_eq!(step_cost(&map, &foot(), bank, bridge), None);
        assert_eq!(step_cost(&map, &foot(), Hex::new(9, 10), bridge), None, "nor from the water beside it");
        // Without a price for bridges there is no crossing.
        assert_eq!(step_cost(&map, &MoveCost { bridge: 0, ..foot() }, Hex::new(10, 9), bridge), None);

        // The range of a unit west of the river goes over the bridge and on.
        let range = reach(&map, Hex::new(10, 8), &foot(), 12);
        assert_eq!(range.cost(Hex::new(10, 9)), Some(1));
        assert_eq!(range.cost(bridge), Some(3));
        assert_eq!(range.cost(Hex::new(10, 11)), Some(4));
        assert_eq!(range.cost(pass), Some(7));
        assert_eq!(range.cost(Hex::new(10, 16)), Some(9));
        assert_eq!(range.cost(Hex::new(9, 10)), None, "the river beside the bridge");
        assert_eq!(range.cost(Hex::new(9, 14)), None, "the mountains beside the pass");
        assert_eq!(range.whole(&map), brute_force(&map, Hex::new(10, 8), &foot(), 12));
        // Take the bridge away and the far bank is out of reach.
        map.tile_mut(bridge).unwrap().road = false;
        assert_eq!(reach(&map, Hex::new(10, 8), &foot(), 12).cost(Hex::new(10, 11)), None);
    }

    #[test]
    fn roads_run_up_to_a_city() {
        let mut map = grass();
        let city = Hex::new(10, 10);
        set(&mut map, 10, 10, TileType::City);
        road(&mut map, 10, 11);
        road(&mut map, 10, 12);
        // Out of the gate onto the road is a step along the road, though the
        // city has no road of its own; into the city costs what a city costs.
        assert!(map.joins_roads(city) && !map.tile(city).unwrap().road);
        assert_eq!(step_cost(&map, &foot(), city, Hex::new(10, 11)), Some(1));
        assert_eq!(step_cost(&map, &foot(), Hex::new(10, 11), city), Some(2));
    }

    /// A unit of `side` with the cavalry's costs on `hex`.
    fn rider(map: &mut Map, side: Side, hex: Hex, movement: u32) -> crate::state::UnitId {
        let cost = map.acquire_move_cost(cav());
        let id = map.new_unit(side, "Rider", 0, 1, movement, cost);
        map.place_unit(id, hex).unwrap();
        id
    }

    #[test]
    fn others_units_are_attacked_and_others_cities_end_a_move() {
        let mut map = grass();
        let me = rider(&mut map, Side::Red, Hex::new(10, 5), 8);
        // A blue unit two hexes east, a red one north, nobody's city south.
        rider(&mut map, Side::Blue, Hex::new(10, 7), 8);
        rider(&mut map, Side::Red, Hex::new(8, 5), 8);
        let city = map.add_city("Tarn", Hex::new(12, 5), 0).unwrap();
        let unit = map.units().get(me).unwrap().clone();
        assert_eq!(passage(&map, Side::Red, Hex::new(10, 7)), Passage::Stop);
        assert!(hostile(&map, Side::Red, Hex::new(10, 7)) && !hostile(&map, Side::Red, Hex::new(8, 5)));
        assert_eq!(passage(&map, Side::Red, Hex::new(8, 5)), Passage::Open);
        assert_eq!(passage(&map, Side::Red, Hex::new(12, 5)), Passage::Stop);
        let range = compute_range(&map, &unit);
        // The blue unit's hex can be gone into (an attack), not through.
        assert_eq!(range.cost(Hex::new(10, 7)), Some(4));
        assert_eq!(range.cost(Hex::new(8, 5)), Some(4), "a red one's is open");
        assert_eq!(range.cost(Hex::new(6, 5)), Some(8), "and through it");
        // Into the city (grass, then the city's 1), but not through it: beyond
        // it is farther round.
        assert_eq!(range.cost(Hex::new(12, 5)), Some(3));
        assert!(range.cost(Hex::new(13, 5)).is_none_or(|c| c > 5), "{:?}", range.cost(Hex::new(13, 5)));
        // A city of its own side is open.
        map.city_mut(city).unwrap().side = Side::Red;
        assert_eq!(passage(&map, Side::Red, Hex::new(12, 5)), Passage::Open);
        let range = compute_range(&map, &unit);
        assert_eq!(range.cost(Hex::new(13, 5)), Some(5));
        // Someone in it of another side: an attack.
        rider(&mut map, Side::Blue, Hex::new(12, 5), 8);
        assert_eq!(passage(&map, Side::Red, Hex::new(12, 5)), Passage::Stop);
    }

    #[test]
    fn a_far_hex_is_gone_toward_as_far_as_the_points_go() {
        let mut map = grass();
        let me = rider(&mut map, Side::Red, Hex::new(10, 2), 6);
        let unit = map.units().get(me).unwrap().clone();
        // In reach: there.
        assert_eq!(step_toward(&map, &unit, Hex::new(10, 4)), Some((Hex::new(10, 4), 4)));
        // Far: three steps of grass along the way, closer than it was.
        let (hex, cost) = step_toward(&map, &unit, Hex::new(10, 15)).unwrap();
        assert_eq!(cost, 6);
        assert_eq!(hex.distance(Hex::new(10, 15)), Hex::new(10, 2).distance(Hex::new(10, 15)) - 3);
        // Round what is in the way.
        rider(&mut map, Side::Blue, Hex::new(10, 3), 6);
        let (hex, _) = step_toward(&map, &unit, Hex::new(10, 4)).unwrap();
        assert_ne!(hex, Hex::new(10, 3));
        // Toward another side's units in reach: into them, an attack.
        assert_eq!(step_toward(&map, &unit, Hex::new(10, 3)), Some((Hex::new(10, 3), 2)));
        // No way: a target beyond water it cannot cross.
        for row in 0..20 {
            map.tile_mut(Hex::new(row, 8)).unwrap().kind = TileType::Water;
        }
        assert_eq!(step_toward(&map, &unit, Hex::new(10, 15)), None);
        assert_eq!(step_toward(&map, &unit, Hex::new(10, 2)), None, "where it is");
        // Without points it goes nowhere.
        map.unit_mut(me).unwrap().movement = 1;
        let tired = map.units().get(me).unwrap().clone();
        assert_eq!(step_toward(&map, &tired, Hex::new(10, 6)), None);
    }
}
