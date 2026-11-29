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

use super::wary::{force, room};
use super::{Planner, advance, daring, strongest_stack};
use crate::game::{Game, Sight};
use crate::orders::Order;
use crate::setup::Fog;
use crate::state::{City, CityId, Hex, MAX_STACK, Map, MoveCost, Side, Travel, Unit, UnitId, hostile, step_cost};

/// How many turns a ship in port waits for more aboard before it sails with
/// those it has (`LEAST_ABOARD` at the least).
const LOADING_TURNS: u32 = 3;
const LEAST_ABOARD: usize = 2;
/// How many soldiers a city it took across should hold before its ships
/// go on to the next city instead of into it (`Planner::reinforce`).
const HOLD: usize = 5;
/// How many turns a ship at the water beside its target waits for the other
/// ships on their way before its riders land.
const HOLD_TURNS: u32 = 2;
/// How many turns at the most a ship at the water beside its target waits
/// offshore for a landing strong enough for what could come to the shore.
const LANDING_WAIT: u32 = 3;
/// How many soldiers aboard at the least for a commander in port to sail
/// with them.
const COMMANDER_ABOARD: usize = 4;
/// How much nearer (in hexes) to the city across another port of its must
/// be for an empty ship to go there to load (`stage`): about a turn's
/// sailing.
const STAGE_SLACK: u32 = 8;
/// How many cities more another piece of land must hold for its main piece
/// to change (`across`).
const HOME_MARGIN: usize = 2;
/// How many steps by land a city of its own land is from the nearest of its
/// cities at the least for its ships to go for it (`coastal`).
const COAST_LAND: u32 = 15;
/// How many soldiers a stack ashore across the water waits to be before it
/// goes on by itself (`Planner::hold_across`): a shipload.
const GATHER: usize = 6;
/// How far a unit is sent to a ship that loads (hexes).
const RECRUIT_REACH: u32 = 15;
/// From how many cities it keeps two ferries; how many at the most (with
/// nothing left on its own land, one for every eight cities).
const TWO_FERRIES: usize = 12;
const MAX_FERRIES: usize = 6;
/// What a crossing counts for, in hexes, against a city on its own land
/// (`Planner::targets_across`).
const CROSSING: u32 = 6;
/// How far apart, in hexes, the second front's city is from the first's at
/// the least; how near a foothold of its is to a city across for it to
/// count (`Planner::second_beachhead`); from how many ferries it keeps a
/// second front.
const SECOND_APART: u32 = 20;
const FOOTHOLD: u32 = 10;
const SECOND_SHIPS: usize = 3;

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
        let most = count.iter().max_by_key(|(p, n)| (*n, std::cmp::Reverse(*p))).map_or(0, |(p, _)| *p);
        // (The one it had stays its main piece until another has
        // `HOME_MARGIN` cities more: two islands that a city changing hands
        // made even turned its home armies into ones across, which held,
        // and sent its loading ships home empty; and back the next round.)
        let was = match &self.lands {
            Some((_, known, _, main)) if *known == key => Some(*main),
            _ => None,
        };
        let cities_on = |piece: u32| count.iter().find(|(p, _)| *p == piece).map_or(0, |(_, n)| *n);
        let main = match was {
            Some(old) if cities_on(old) > 0 && cities_on(most) < cities_on(old) + HOME_MARGIN => old,
            _ => most,
        };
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
        let home = self.home_left(game, side, sight);
        let coast = self.coastal(game, side, sight);
        let open = |c: &&City| {
            c.side != side && sight.knows(c.pos) && !self.is_blocked(c.pos, game) && !self.is_left(c.pos, game)
        };
        map.cities()
            .iter()
            .filter(open)
            .filter(|c| {
                (across.far(c.pos) && home.is_none_or(|home| near(c.pos) + CROSSING <= home)) || coast.contains(&c.id)
            })
            .collect()
    }

    /// The cities of its own land, not its own, that its ships go for: by
    /// the shore, a long way by land (`COAST_LAND` steps or more) from the
    /// nearest of its cities, and much the shorter way by sea from one of
    /// its ports (two thirds of it at the most). Its ships carried armies
    /// only across the water: a side whose land was a long coast walked it,
    /// its ships idle in port (the owner, 2026-11-27: "so blue can be a naval
    /// power"). Worked out once a turn.
    pub(super) fn coastal(&mut self, game: &Game, side: Side, sight: &Sight) -> Vec<CityId> {
        let now = (game.turn(), side);
        if let Some((when, cities)) = &self.coast {
            if *when == now {
                return cities.clone();
            }
        }
        let across = self.across(game, side, sight);
        let map = &game.map;
        let cols = usize::from(map.cols());
        let size = usize::from(map.rows()) * cols;
        let index = |h: Hex| usize::from(h.row) * cols + usize::from(h.col);
        let main = across.main();
        let own: Vec<Hex> =
            map.cities().iter().filter(|c| c.side == side && across.piece(c.pos) == main).map(|c| c.pos).collect();
        let ports: Vec<Hex> = own.iter().copied().filter(|h| map.by_the_sea(*h)).collect();
        let mut found = Vec::new();
        if !ports.is_empty() {
            // Steps by land from its cities, and by sea from its ports.
            let search = |starts: Vec<Hex>, open: &dyn Fn(Hex) -> bool| {
                let mut steps: Vec<u32> = vec![u32::MAX; size];
                let mut todo = std::collections::VecDeque::new();
                for h in starts {
                    steps[index(h)] = 0;
                    todo.push_back(h);
                }
                while let Some(h) = todo.pop_front() {
                    let next = steps[index(h)] + 1;
                    for n in map.neighbours(h) {
                        if steps[index(n)] == u32::MAX && open(n) {
                            steps[index(n)] = next;
                            todo.push_back(n);
                        }
                    }
                }
                steps
            };
            let land = search(own.clone(), &|h| across.piece(h) == main);
            let water: Vec<Hex> = ports.iter().flat_map(|p| map.neighbours(*p)).filter(|h| map.sea(*h)).collect();
            let sea = search(water, &|h| map.sea(h));
            // (What is near by land first: a side that shipped its army off
            // to a far coast while the cities beside it were nobody's lost
            // its capital.)
            let open = |c: &&City| c.side != side && across.piece(c.pos) == main && sight.knows(c.pos);
            let nearest = map.cities().iter().filter(open).map(|c| land[index(c.pos)]).min().unwrap_or(u32::MAX);
            // (Or an army big enough for both: two stacks' worth on its land.)
            let soldiers = map
                .units()
                .of_side(side)
                .filter(|u| map.contains(u.pos()) && across.piece(u.pos()) == main && !map.is_commander(u.id()))
                .filter(|u| map.travel(u.id()) == Travel::Land)
                .count();
            let free_to = nearest >= COAST_LAND || soldiers >= 2 * crate::state::MAX_STACK;
            for city in map.cities().iter().filter(|c| free_to && open(c)) {
                if self.is_blocked(city.pos, game) {
                    continue;
                }
                let by_land = land[index(city.pos)];
                let by_sea = map.neighbours(city.pos).map(|h| sea[index(h)]).min().unwrap_or(u32::MAX);
                if by_land != u32::MAX && by_land >= COAST_LAND && by_sea != u32::MAX && by_sea * 3 <= by_land * 2 {
                    found.push(city.id);
                }
            }
        }
        self.coast = Some((now, found.clone()));
        found
    }

    /// True if there is any city across it knows of that is not its own,
    /// whether it goes for it now or not (one it leaves be for a few rounds,
    /// after an order there was refused, is across still).
    pub(super) fn anything_across(&mut self, game: &Game, side: Side, sight: &Sight) -> bool {
        let across = self.across(game, side, sight);
        game.map.cities().iter().any(|c| c.side != side && sight.knows(c.pos) && across.far(c.pos))
            || !self.coastal(game, side, sight).is_empty()
    }

    /// How near to one of its cities the nearest city to take on its main
    /// piece is; `None` if there is none left.
    pub(super) fn home_left(&mut self, game: &Game, side: Side, sight: &Sight) -> Option<u32> {
        let across = self.across(game, side, sight);
        let map = &game.map;
        let own: Vec<Hex> = map.cities().iter().filter(|c| c.side == side).map(|c| c.pos).collect();
        let near = |h: Hex| own.iter().map(|o| o.distance(h)).min().unwrap_or(0);
        map.cities()
            .iter()
            .filter(|c| {
                c.side != side && sight.knows(c.pos) && !self.is_blocked(c.pos, game) && !self.is_left(c.pos, game)
            })
            .filter(|c| across.piece(c.pos) == across.main())
            .map(|c| near(c.pos))
            .min()
    }

    /// The one city across that its ships and its wing go for together
    /// (the review of the first crossings, 2026-11-25: one ship at a time,
    /// each to the city across it liked best, landed too few to hold
    /// anything): the one it went for, while it is across and not its own;
    /// else one on a land where it has a foothold (cities or units), else
    /// the one most worth it nearest to its land.
    pub(super) fn beachhead(&mut self, game: &Game, side: Side, sight: &Sight) -> Option<CityId> {
        let targets: Vec<CityId> = self.targets_across(game, side, sight).iter().map(|c| c.id).collect();
        if let Some(kept) = self.beachhead.filter(|b| targets.contains(b)) {
            return Some(kept);
        }
        let across = self.across(game, side, sight);
        let map = &game.map;
        let mine: Vec<Hex> = map
            .cities()
            .iter()
            .filter(|c| c.side == side)
            .map(|c| c.pos)
            .chain(
                map.units()
                    .of_side(side)
                    .filter(|u| map.contains(u.pos()) && map.travel(u.id()) == Travel::Land)
                    .map(|u| u.pos()),
            )
            .collect();
        let mut goes = goes_to(game, side, &across);
        let chosen = targets
            .iter()
            .filter_map(|id| map.cities().get(*id))
            .filter(|c| goes(across.piece(c.pos)))
            .map(|c| {
                let piece = across.piece(c.pos);
                let foothold = mine.iter().filter(|h| across.piece(**h) == piece).map(|h| h.distance(c.pos)).min();
                let from = foothold.unwrap_or_else(|| mine.iter().map(|h| h.distance(c.pos)).min().unwrap_or(99));
                let value = f64::from(20 + c.income * 3 + if c.side == Side::Grey { 0 } else { 10 });
                let score = value / (1.0 + f64::from(from) / 8.0) * if foothold.is_some() { 2.0 } else { 1.0 };
                (score, c.id)
            })
            .max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.0.cmp(&a.1.0)))
            .map(|(_, id)| id);
        self.beachhead = chosen;
        chosen
    }

    /// The second front's city across (`Style::fronts`): of the cities
    /// across `SECOND_APART` hexes or more from the first front's, the one
    /// most worth it, by how near anything of its is (its island too: the
    /// first front's foothold, on the same land, counted for the far end of
    /// it); twice that with a foothold of its own near it (`FOOTHOLD`). The
    /// one it went for, while it is across, not its own, and far enough.
    pub(super) fn second_beachhead(&mut self, game: &Game, side: Side, sight: &Sight) -> Option<CityId> {
        let map = &game.map;
        let first = self.beachhead(game, side, sight).and_then(|b| map.cities().get(b)).map(|c| c.pos)?;
        let targets: Vec<CityId> = self.targets_across(game, side, sight).iter().map(|c| c.id).collect();
        let apart = |id: CityId| map.cities().get(id).is_some_and(|c| c.pos.distance(first) >= SECOND_APART);
        if let Some(kept) = self.second.filter(|b| targets.contains(b) && apart(*b)) {
            return Some(kept);
        }
        let across = self.across(game, side, sight);
        let mine: Vec<Hex> = map
            .cities()
            .iter()
            .filter(|c| c.side == side)
            .map(|c| c.pos)
            .chain(
                map.units()
                    .of_side(side)
                    .filter(|u| map.contains(u.pos()) && map.travel(u.id()) == Travel::Land)
                    .map(|u| u.pos()),
            )
            .collect();
        let mut goes = goes_to(game, side, &across);
        let chosen = targets
            .iter()
            .copied()
            .filter(|id| apart(*id))
            .filter_map(|id| map.cities().get(id))
            .filter(|c| goes(across.piece(c.pos)))
            .map(|c| {
                let from = mine.iter().map(|h| h.distance(c.pos)).min().unwrap_or(99);
                let foothold = mine.iter().any(|h| {
                    across.far(*h) && across.piece(*h) == across.piece(c.pos) && h.distance(c.pos) <= FOOTHOLD
                });
                let value = f64::from(20 + c.income * 3 + if c.side == Side::Grey { 0 } else { 10 });
                let score = value / (1.0 + f64::from(from) / 8.0) * if foothold { 2.0 } else { 1.0 };
                (score, c.id)
            })
            .max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.0.cmp(&a.1.0)))
            .map(|(_, id)| id);
        self.second = chosen;
        chosen
    }

    /// Which of its ferries go to the second front, of `ferries` (in the
    /// order of their ids): one in `Style::fronts`, once it has
    /// `SECOND_SHIPS`; a ship keeps its front while it floats, and one is
    /// given to it (or taken from it) when it is empty.
    fn assign_fronts(&mut self, game: &Game, ferries: &[&Unit]) {
        let map = &game.map;
        let fronts = self.style.fronts;
        let wanted = if fronts == 0 || ferries.len() < SECOND_SHIPS || self.second.is_none() {
            0
        } else {
            (ferries.len() / fronts).max(1)
        };
        self.seconds.retain(|id| ferries.iter().any(|f| f.id() == *id));
        // (Free to change fronts: not loading, and nobody aboard at sea.)
        let free = |u: &Unit| {
            !self.loading.iter().any(|(id, _)| *id == u.id())
                && (map.city_at(u.pos()).is_some()
                    || !map.units_at(u.pos()).iter().any(|id| id.side == u.side() && map.travel(*id) == Travel::Land))
        };
        // (Taken from the last first; given to the free ones nearest the
        // second front.)
        while self.seconds.len() > wanted {
            let Some(i) = self.seconds.iter().rposition(|id| ferries.iter().any(|f| f.id() == *id && free(f))) else {
                break;
            };
            self.seconds.remove(i);
        }
        let Some(goal) = self.second.and_then(|b| map.cities().get(b)).map(|c| c.pos) else { return };
        let mut given: Vec<&Unit> =
            ferries.iter().copied().filter(|f| !self.seconds.contains(&f.id()) && free(f)).collect();
        given.sort_by_key(|f| (f.pos().distance(goal), f.id().index));
        let more = wanted.saturating_sub(self.seconds.len());
        let ids: Vec<UnitId> = given.into_iter().take(more).map(|f| f.id()).collect();
        self.seconds.extend(ids);
    }

    /// How many ships that carry it wants: one, two from `TWO_FERRIES`
    /// cities; with nothing left to take on its own land, one for every
    /// eight of its cities or every twelve soldiers on its land, whichever
    /// is more, up to `MAX_FERRIES` (a wave lands where the last did).
    pub(super) fn ferries_wanted(&mut self, game: &Game, side: Side, sight: &Sight) -> usize {
        let map = &game.map;
        let own = map.cities().iter().filter(|c| c.side == side).count();
        if self.home_left(game, side, sight).is_none() {
            // (And one for every twelve soldiers on its land: an island's
            // side of eight cities had one ship, four aboard, and forty
            // units at home; its first city across fell forty rounds in.)
            let across = self.across(game, side, sight);
            let soldiers = map
                .units()
                .of_side(side)
                .filter(|u| map.contains(u.pos()) && map.travel(u.id()) == Travel::Land && !map.is_commander(u.id()))
                .filter(|u| across.piece(u.pos()) == across.main())
                .count();
            (own / 8).max(soldiers / 12).clamp(1, MAX_FERRIES)
        } else if own >= TWO_FERRIES {
            2
        } else {
            1
        }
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
        let beach = self.beachhead(game, side, sight).and_then(|b| map.cities().get(b)).map(|c| across.piece(c.pos));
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
            // (Not alone at the enemy, when the way to the base is shut.)
            if small && base.is_some() {
                continue;
            }
            // (A city across; not, as an army with no city to go for does,
            // a stack on its own land.)
            // (The land its ships go to first, then any across.)
            let target = beach
                .and_then(|piece| {
                    self.objective_among(game, (side, sight), here, lead, ids.len(), &|c| across.piece(c.pos) == piece)
                })
                .or_else(|| self.objective_among(game, (side, sight), here, lead, ids.len(), &|c| across.far(c.pos)));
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
            // (Ships that carry an army: the warships are `navy`'s.)
            .filter(|u| map.contains(u.pos()) && !super::navy::warship(game, u.id()) && map.carries(u.id()) > 0)
            .filter(|u| !self.done.contains(&u.id()))
            .collect();
        if ships.is_empty() {
            return None;
        }
        let mut targets: Vec<CityId> = self.targets_across(game, side, sight).iter().map(|c| c.id).collect();
        // (The city they went for, kept before it is chosen again: with no
        // target for now it is forgotten, and the waves at sea split up.)
        let went_for = self.beachhead;
        // (All of them to the one city: waves that land together.)
        if let Some(beach) = self.beachhead(game, side, sight) {
            targets = vec![beach];
        }
        // (And one ship in `Style::fronts` to a second, far from it: the
        // other side has to defend there too.)
        let second = if self.style.fronts > 0 { self.second_beachhead(game, side, sight) } else { None };
        let ferries: Vec<&Unit> = map
            .units()
            .of_side(side)
            .filter(|u| map.contains(u.pos()) && !super::navy::warship(game, u.id()) && map.carries(u.id()) > 1)
            .collect();
        self.assign_fronts(game, &ferries);
        let main_targets = targets;
        let across = self.across(game, side, sight);
        for ship in ships {
            let here = ship.pos();
            self.done.push(ship.id());
            let seconds = self.seconds.contains(&ship.id());
            let targets: Vec<CityId> = match second.filter(|_| seconds) {
                Some(second) if !main_targets.is_empty() => vec![second],
                _ => main_targets.clone(),
            };
            let went_for = if seconds { second.or(went_for) } else { went_for };
            let at_sea = map.city_at(here).is_none();
            // (Not those another ship on its hex has taken: each its own,
            // as many as it carries, and a commander.)
            let mut aboard: Vec<UnitId> = map
                .units_at(here)
                .iter()
                .copied()
                .filter(|id| *id != ship.id() && map.travel(*id) == Travel::Land && !self.done.contains(id))
                .filter(|id| at_sea || !staying.contains(id))
                .collect();
            if at_sea {
                let carries = map.carries(ship.id()) as usize;
                let soldiers: Vec<UnitId> =
                    aboard.iter().copied().filter(|id| !map.is_commander(*id)).take(carries).collect();
                let leader = aboard.iter().copied().find(|id| map.is_commander(*id));
                aboard = soldiers.into_iter().chain(leader).collect();
                self.done.extend(aboard.iter().copied());
            }
            // In a port of its across (a city it took there): those aboard
            // are its garrison now, and the ship goes home for more.
            if !at_sea && across.far(here) {
                self.loading.retain(|(id, _)| *id != ship.id());
                if let Some(order) = self.home_waters(game, (side, sight), (ship, &[]), &across) {
                    return Some(order);
                }
                continue;
            }
            // Nothing it goes for now, but something across: with riders at
            // sea, it goes on for the city across it went for (or any), home
            // or not (a raid on its own land stopped every ship at sea, and
            // the island's army sank them); else it waits.
            if targets.is_empty() && self.anything_across(game, side, sight) {
                let any: Vec<CityId> = map
                    .cities()
                    .iter()
                    .filter(|c| c.side != side && sight.knows(c.pos) && across.far(c.pos))
                    .map(|c| c.id)
                    .collect();
                // (The city it set out for, only: when that was a coast of its
                // own land, now taken or near by land again, any city across
                // sent its army to the far end of the map while its own land
                // fell. Without one, they land at home.)
                let kept = if seconds { second } else { self.beachhead };
                let going: Vec<CityId> = kept.or(went_for).filter(|b| any.contains(b)).into_iter().collect();
                let riders: Vec<UnitId> = aboard.iter().copied().take(map.carries(ship.id()) as usize).collect();
                if at_sea && !riders.is_empty() {
                    let order = if going.is_empty() {
                        self.land(game, (side, sight), &riders, None)
                            .or_else(|| self.home_waters(game, (side, sight), (ship, &riders), &across))
                    } else {
                        self.sail_or_land(game, (side, sight), ship, &riders, &going, &across)
                    };
                    if let Some(order) = order {
                        return Some(order);
                    }
                }
                // (In port nobody is aboard yet: they are free. It held them
                // all, a whole starting army in its capital port, round after
                // round, while it had nothing across to go for.)
                if at_sea {
                    self.done.extend(aboard.iter().copied());
                }
                continue;
            }
            if targets.is_empty() {
                // Nothing across: those aboard land anywhere they can, and an
                // empty ship goes home for good. (Not while there is: a city
                // it left be for a few rounds sent every ship home, and the
                // ports built them again, a dozen times a game.)
                if at_sea && !aboard.is_empty() {
                    if let Some(order) = self.land(game, (side, sight), &aboard, None) {
                        return Some(order);
                    }
                    // (Far from any shore: home with them, not at sea for
                    // good, paid for every round.)
                    let riders: Vec<UnitId> = aboard.iter().copied().take(map.carries(ship.id()) as usize).collect();
                    if let Some(order) = self.home_waters(game, (side, sight), (ship, &riders), &across) {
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
            // (A commander goes with a landing worth leading, not with two:
            // the army it gathers is left without it.)
            if riders.len() >= COMMANDER_ABOARD || at_sea {
                riders.extend(aboard.iter().copied().filter(|id| map.is_commander(*id)).take(1));
            }
            // It loads, in port or on the water beside its own land (a ship
            // done in a full port steps out onto the water: six once sat
            // there for a hundred rounds, empty, going for a port with no
            // room); or it sails, with those aboard.
            let home = |h: Hex| {
                map.city_at(h).is_some_and(|c| c.side == side && across.piece(h) == across.main())
                    || (map.open_water(h) && map.neighbours(h).any(|n| across.piece(n) == across.main()))
            };
            let loading = self.loading.iter().find(|(id, _)| *id == ship.id()).map(|(_, since)| *since);
            if loading.is_none() && !riders.is_empty() && at_sea {
                if let Some(order) = self.reinforce(game, (side, sight), (ship, &riders), (&targets, &across)) {
                    return Some(order);
                }
                if let Some(order) = self.sail_or_land(game, (side, sight), ship, &riders, &targets, &across) {
                    return Some(order);
                }
                continue;
            }
            if loading.is_none() && !home(here) {
                // Empty, away from its land: back to it, to the nearest of its
                // ports (or the water beside it, if it is full).
                let port = map
                    .cities()
                    .iter()
                    .filter(|c| c.side == side && across.piece(c.pos) == across.main())
                    .filter(|c| map.by_the_sea(c.pos))
                    .min_by_key(|c| (c.pos.distance(here), c.pos.row, c.pos.col));
                let to = port.map(|c| {
                    let full = MAX_STACK.saturating_sub(map.units_at(c.pos).len()) < LEAST_ABOARD + 1;
                    let water = map.neighbours(c.pos).filter(|h| map.open_water(*h) && map.units_at(*h).is_empty());
                    if full { water.min_by_key(|h| (h.distance(here), h.row, h.col)).unwrap_or(c.pos) } else { c.pos }
                });
                if let Some(order) = to.and_then(|to| sail(game, (side, sight), ship, &[], to)) {
                    return Some(order);
                }
                continue;
            }
            // Empty, in a port far from where it goes, when another of its
            // ports is much nearer: there first, to load (one built in the
            // far south took forty rounds to reach the island with four
            // aboard, while a port beside it built none).
            if loading.is_none() && riders.is_empty() {
                if let Some(order) = self.stage(game, (side, sight), ship, &targets, &across) {
                    return Some(order);
                }
            }
            let since = match loading {
                Some(since) => since,
                None => {
                    self.loading.push((ship.id(), game.turn()));
                    game.turn()
                }
            };
            let soldiers = riders.iter().filter(|id| !map.is_commander(**id)).count();
            let waited = game.turn().saturating_sub(since) >= LOADING_TURNS;
            // Nobody can come aboard here (a full port): onto the water
            // beside it, where they step aboard from the shore.
            if soldiers == 0 && room_to_load(map, ship, staying) == 0 && !at_sea {
                let water = map
                    .neighbours(here)
                    .filter(|h| map.open_water(*h) && map.units_at(*h).is_empty())
                    .min_by_key(|h| (h.row, h.col));
                if let Some(order) = water.and_then(|w| sail(game, (side, sight), ship, &[], w)) {
                    return Some(order);
                }
                continue;
            }
            if soldiers >= capacity || (waited && soldiers >= LEAST_ABOARD.min(capacity)) {
                let order = self
                    .reinforce(game, (side, sight), (ship, &riders), (&targets, &across))
                    .or_else(|| self.sail_or_land(game, (side, sight), ship, &riders, &targets, &across));
                if let Some(order) = order {
                    self.done.extend(riders.iter().copied());
                    self.loading.retain(|(id, _)| *id != ship.id());
                    self.bound.retain(|(_, s)| *s != ship.id());
                    return Some(order);
                }
                // (Loaded, and nowhere to sail: those aboard are free again,
                // and it loads anew; held, they waited in port for good.)
                self.loading.retain(|(id, _)| *id != ship.id());
            } else {
                // (Those aboard wait with it.)
                self.done.extend(riders.iter().copied());
            }
        }
        None
    }

    /// A stack ashore across the water (on a piece other than its main one)
    /// smaller than `GATHER`: it holds, in its nearest city there if it can
    /// get in this turn, else where it stands, until the next waves make it
    /// more (landed a few at a time, they walked into the island's army one
    /// by one). `None` if it is no such stack; `Some(None)` if it waits.
    pub(super) fn hold_across(
        &mut self,
        game: &Game,
        (side, sight): (Side, &Sight),
        ids: &[UnitId],
        lead: &Unit,
    ) -> Option<Option<Order>> {
        let map = &game.map;
        let here = lead.pos();
        let across = self.across(game, side, sight);
        let soldiers = ids.iter().filter(|id| !map.is_commander(**id)).count();
        if !across.far(here) || soldiers >= GATHER || map.travel(lead.id()) != Travel::Land {
            return None;
        }
        if map.city_at(here).is_some_and(|c| c.side == side) {
            return Some(None);
        }
        let piece = across.piece(here);
        let reach = |h: Hex| {
            ids.iter().all(|id| map.units().get(*id).is_some_and(|u| game.known_range(u, sight).cost(h).is_some()))
        };
        let city = map
            .cities()
            .iter()
            .filter(|c| c.side == side && across.piece(c.pos) == piece)
            .filter(|c| room(game, side, ids, c.pos) && reach(c.pos))
            .min_by_key(|c| (c.pos.distance(here), c.pos.row, c.pos.col));
        Some(city.map(|c| Order::Move { units: ids.to_vec(), to: c.pos }))
    }

    /// An empty ship, or one that has put its riders ashore, back to its own
    /// land: the nearest of its ports there (or the water beside it, if it
    /// is full).
    fn home_waters(
        &self,
        game: &Game,
        (side, sight): (Side, &Sight),
        (ship, riders): (&Unit, &[UnitId]),
        across: &Across,
    ) -> Option<Order> {
        let map = &game.map;
        let here = ship.pos();
        let port = map
            .cities()
            .iter()
            .filter(|c| c.side == side && across.piece(c.pos) == across.main())
            .filter(|c| map.by_the_sea(c.pos))
            .min_by_key(|c| (c.pos.distance(here), c.pos.row, c.pos.col))?;
        let aboard: Vec<UnitId> = riders.iter().copied().chain([ship.id()]).collect();
        let full = if riders.is_empty() {
            MAX_STACK.saturating_sub(map.units_at(port.pos).len()) < LEAST_ABOARD + 1
        } else {
            !room(game, side, &aboard, port.pos)
        };
        let water = map.neighbours(port.pos).filter(|h| map.open_water(*h) && map.units_at(*h).is_empty());
        let to =
            if full { water.min_by_key(|h| (h.distance(here), h.row, h.col)).unwrap_or(port.pos) } else { port.pos };
        sail(game, (side, sight), ship, riders, to)
    }

    /// An empty ship's way to the port of its own land nearest to the city
    /// across it goes for, if that is `STAGE_SLACK` hexes nearer to it than
    /// where it is: it loads there (to the water beside the port, if the
    /// port is full). `None` if it is near enough, or cannot get there.
    fn stage(
        &self,
        game: &Game,
        (side, sight): (Side, &Sight),
        ship: &Unit,
        targets: &[CityId],
        across: &Across,
    ) -> Option<Order> {
        let map = &game.map;
        let here = ship.pos();
        let goal =
            targets.iter().filter_map(|id| map.cities().get(*id)).map(|c| c.pos).min_by_key(|h| h.distance(here))?;
        let port = map
            .cities()
            .iter()
            .filter(|c| c.side == side && across.piece(c.pos) == across.main())
            .filter(|c| map.by_the_sea(c.pos))
            .min_by_key(|c| (c.pos.distance(goal), c.pos.row, c.pos.col))?;
        if port.pos.distance(goal) + STAGE_SLACK >= here.distance(goal) {
            return None;
        }
        let full = MAX_STACK.saturating_sub(map.units_at(port.pos).len()) < LEAST_ABOARD + 1;
        let water = map.neighbours(port.pos).filter(|h| map.open_water(*h) && map.units_at(*h).is_empty());
        let to =
            if full { water.min_by_key(|h| (h.distance(here), h.row, h.col)).unwrap_or(port.pos) } else { port.pos };
        sail(game, (side, sight), ship, &[], to)
    }

    /// A city it took across that holds too few (`HOLD` soldiers) and that a
    /// ship can sail into (a port of its, on the shore): the ship goes there
    /// with its riders, who are its garrison when it gets in. (Island cities
    /// fell, and were taken back at once: nothing came after the first
    /// wave.) The nearest such city to the ship, on its front: within
    /// `SECOND_APART` hexes of a city it goes for (the main front's waves
    /// turned back to the second front's first city, and gave theirs up).
    fn reinforce(
        &self,
        game: &Game,
        (side, sight): (Side, &Sight),
        (ship, riders): (&Unit, &[UnitId]),
        (targets, across): (&[CityId], &Across),
    ) -> Option<Order> {
        let map = &game.map;
        let goals: Vec<Hex> = targets.iter().filter_map(|id| map.cities().get(*id)).map(|c| c.pos).collect();
        let front = |h: Hex| goals.is_empty() || goals.iter().any(|g| g.distance(h) < SECOND_APART);
        let here = ship.pos();
        let soldiers = |h: Hex| map.units_at(h).iter().filter(|id| id.side == side && !map.is_commander(**id)).count();
        let aboard: Vec<UnitId> = riders.iter().copied().chain([ship.id()]).collect();
        let room = |h: Hex| room(game, side, &aboard, h);
        let mut ports: Vec<Hex> = map
            .cities()
            .iter()
            .filter(|c| c.side == side && across.far(c.pos))
            .filter(|c| map.by_the_sea(c.pos))
            .map(|c| c.pos)
            .filter(|h| soldiers(*h) < HOLD && room(*h) && front(*h))
            .collect();
        ports.sort_by_key(|h| (h.distance(here), h.row, h.col));
        ports.into_iter().find_map(|port| sail(game, (side, sight), ship, riders, port))
    }

    /// Units sent to a ship that loads (in port, or on the water beside its
    /// land, where they step aboard from the shore): the free walkers of the
    /// main piece nearest to it, as many as it has room for, counting those
    /// already on their way to it (`bound`); and those on their way go on.
    /// One order, or none. (Every ship's room was counted by who was
    /// aboard: the first ship that loaded called the whole army to it, turn
    /// after turn, and the others never had anyone.)
    pub(super) fn recruit(
        &mut self,
        game: &Game,
        (side, sight): (Side, &Sight),
        free: &[&Unit],
        staying: &[UnitId],
    ) -> Option<Order> {
        let map = &game.map;
        if self.loading.is_empty() {
            self.bound.clear();
            return None;
        }
        // Those bound to a ship that loads still, not aboard yet, alive.
        let loading: Vec<UnitId> = self.loading.iter().map(|(id, _)| *id).collect();
        self.bound.retain(|(unit, ship)| {
            let (Some(u), Some(s)) = (map.units().get(*unit), map.units().get(*ship)) else { return false };
            loading.contains(ship) && u.pos() != s.pos()
        });
        // They go on to it, a hex's of them at a time.
        let (left_be, turn) = (self.blocked.clone(), game.turn());
        let blocked = move |h: Hex| left_be.iter().any(|(b, until)| *b == h && turn <= *until);
        for (unit, ship) in self.bound.clone() {
            let Some(first) = free.iter().copied().find(|u| u.id() == unit && !self.done.contains(&u.id())) else {
                continue;
            };
            let Some(to) = map.units().get(ship).map(|s| s.pos()) else { continue };
            let from = first.pos();
            let ids: Vec<UnitId> = self
                .bound
                .iter()
                .filter(|(u, s)| *s == ship && free.iter().any(|f| f.id() == *u && f.pos() == from))
                .map(|(u, _)| *u)
                .filter(|u| !self.done.contains(u))
                .collect();
            self.done.extend(ids.iter().copied());
            if let Some(order) = advance(game, (side, sight), (&ids, first), to, &blocked) {
                return Some(order);
            }
        }
        let across = self.across(game, side, sight);
        // (With nothing left to take on its own land, its whole army is
        // free for the crossing: six ships waited in ports for recruits from
        // within 15 hexes, and the army was elsewhere.)
        let reach = if self.home_left(game, side, sight).is_none() { u32::MAX } else { RECRUIT_REACH };
        for ship in loading {
            let Some(ship) = map.units().get(ship) else { continue };
            let port = ship.pos();
            let coming = self.bound.iter().filter(|(_, s)| *s == ship.id()).count();
            // Room aboard (those of the city who stay in it do not go), and
            // room on its hex (six transports sat in full ports, empty, for
            // a hundred rounds: their room was counted with the garrison).
            let room = room_to_load(map, ship, staying).saturating_sub(coming);
            if room == 0 {
                continue;
            }
            let bound: Vec<UnitId> = self.bound.iter().map(|(u, _)| *u).collect();
            let mut near: Vec<&Unit> = free
                .iter()
                .copied()
                .filter(|u| {
                    u.pos() != port
                        && map.travel(u.id()) == Travel::Land
                        && !map.is_commander(u.id())
                        && !self.done.contains(&u.id())
                        && !bound.contains(&u.id())
                        && across.piece(u.pos()) == across.main()
                        && u.pos().distance(port) <= reach
                })
                .collect();
            near.sort_by_key(|u| (u.pos().distance(port), u.id().index));
            let Some(first) = near.first().copied() else { continue };
            let from = first.pos();
            let ids: Vec<UnitId> = near.iter().filter(|u| u.pos() == from).map(|u| u.id()).take(room).collect();
            self.done.extend(ids.iter().copied());
            self.bound.extend(ids.iter().map(|id| (*id, ship.id())));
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
                if !map.open_water(water) || self.is_blocked(water, game) {
                    continue;
                }
                // Beside the city (to attack it from the ship), or beside
                // land of its piece where they can step ashore: nobody
                // else's, and room for them. (Ships sat for rounds beside a
                // shore the island's army stood on, thirty aboard, and were
                // sunk there.)
                let free = |h: Hex| h == city.pos || (!hostile(map, side, h) && room(game, side, riders, h));
                let shore = map
                    .neighbours(water)
                    .filter(|h| across.piece(*h) == piece && free(*h))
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
            self.held.retain(|(id, _)| *id != ship.id());
            return sail(game, (side, sight), ship, riders, water);
        }
        // There, and too few to strike: it waits a little for the others on
        // their way (loaded ships within two turns' sailing), so that they
        // land together. (One wave at a time took a city and lost it the
        // round after to the island's counterattack.)
        let strikes = map.city_at(shore).filter(|c| c.side != side).is_some_and(|city| {
            let stack = strongest_stack(game, riders.to_vec(), city.pos);
            let forecast = game.battle_forecast(&stack, city.pos);
            forecast.map_or(100, |f| f.odds) >= daring(&self.style, game).0
        });
        if !strikes {
            // The landing's force: those aboard, its own already ashore near
            // the shore, and those aboard its other ships waiting near; against
            // what could come to the shore the next turn. Enough, they land
            // (every ship there weighs the same, and they land together); too
            // few, they wait offshore for more, up to `LANDING_WAIT` rounds.
            // (Two at a time landed, took a city held by one, and lost it
            // the round after.)
            let near = |h: Hex| h.distance(shore) <= 2;
            let ashore: Vec<UnitId> = map
                .units()
                .of_side(side)
                .filter(|u| near(u.pos()) && !map.open_water(u.pos()) && map.travel(u.id()) == Travel::Land)
                .map(|u| u.id())
                .collect();
            let afloat: Vec<UnitId> = map
                .units()
                .of_side(side)
                .filter(|u| u.pos() != here && map.open_water(u.pos()) && u.pos().distance(here) <= 2)
                .filter(|u| map.travel(u.id()) == Travel::Land)
                .map(|u| u.id())
                .collect();
            let force = force(game, riders) + force(game, &ashore) + force(game, &afloat);
            let danger = super::threat(game, side, shore, sight);
            let coming = map.units().of_side(side).any(|other| {
                other.id() != ship.id()
                    && map.carries(other.id()) > 0
                    && map.city_at(other.pos()).is_none()
                    && map.units_at(other.pos()).iter().any(|id| map.travel(*id) == Travel::Land)
                    && other.pos().distance(here) <= 2 * other.base_move_points.max(2) / 2
            });
            let since = match self.held.iter().find(|(id, _)| *id == ship.id()) {
                Some((_, since)) => *since,
                None => {
                    self.held.push((ship.id(), game.turn()));
                    game.turn()
                }
            };
            let waited = game.turn().saturating_sub(since);
            let enough = force >= danger;
            if (!enough && waited < LANDING_WAIT) || (enough && coming && waited < HOLD_TURNS) {
                return None;
            }
        }
        self.held.retain(|(id, _)| *id != ship.id());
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
        let landed = self.land(game, (side, sight), riders, Some(shore));
        if landed.is_none() {
            // Nowhere to step ashore here after all: another place, the next
            // rounds.
            self.blocked.push((here, game.turn() + super::BLOCKED_ROUNDS));
        }
        landed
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
        let fits = |h: Hex| room(game, side, riders, h);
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

    /// A city of its whose ship is done and waits for room (the city full):
    /// the weakest walker there steps out onto a hex beside it that has room
    /// and nobody else's, or, if none has, goes home for good.
    pub(super) fn room_for_ship(&self, game: &Game, side: Side) -> Option<Order> {
        let map = &game.map;
        let units = map.units();
        let sea = |p: &crate::state::UnitProd| {
            units.kind_named(&p.basename).and_then(|k| units.kind(k)).is_some_and(|k| k.travel == Travel::Sea)
        };
        let city = map.cities().iter().find(|c| {
            c.side == side
                && c.production().is_some_and(sea)
                && crate::game::CityState::of(c) == crate::game::CityState::Waiting
                && map.units_at(c.pos).iter().filter(|id| !map.is_commander(**id)).count() >= MAX_STACK
        })?;
        let weakest = map
            .units_at(city.pos)
            .iter()
            .filter_map(|id| units.get(*id))
            .filter(|u| map.travel(u.id()) == Travel::Land && !map.is_commander(u.id()) && u.movement > 0)
            .min_by_key(|u| (u.power(), u.id().index))?;
        let out = map
            .neighbours(city.pos)
            .filter(|h| !map.open_water(*h) && !hostile(map, side, *h))
            .filter(|h| map.units_at(*h).iter().all(|id| id.side == side) && map.units_at(*h).len() < MAX_STACK)
            .find(|h| game.known_range(weakest, &game.sight(side)).cost(*h).is_some());
        Some(match out {
            Some(to) => Order::Move { units: vec![weakest.id()], to },
            None => Order::Disband { units: vec![weakest.id()] },
        })
    }

    /// A city of its that builds a ship it no longer wants: it has as many
    /// as it wants, and has not begun the next; or nothing is across.
    pub(super) fn ship_surplus(&mut self, game: &Game, (side, sight): (Side, &Sight)) -> Option<CityId> {
        let map = &game.map;
        let units = map.units();
        // (A ferry: a warship is `navy`'s, and was stopped as soon as it
        // was begun, round after round.)
        let sea = |p: &crate::state::UnitProd| {
            units
                .kind_named(&p.basename)
                .and_then(|k| units.kind(k))
                .is_some_and(|k| k.travel == Travel::Sea && k.carries > 1)
        };
        let building: Vec<&City> =
            map.cities().iter().filter(|c| c.side == side && c.production().is_some_and(sea)).collect();
        if building.is_empty() {
            return None;
        }
        let across = self.anything_across(game, side, sight);
        // (With nothing across, one begun is stopped too: it is paid for
        // when done, and was disbanded in port the round it was.)
        if !across {
            return building.first().map(|c| c.id);
        }
        let building = building.into_iter().find(|c| c.progress == 0)?;
        let wanted = self.ferries_wanted(game, side, sight);
        let have = units.of_side(side).filter(|u| map.contains(u.pos()) && map.carries(u.id()) > 1).count();
        (have >= wanted).then_some(building.id)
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
        let wanted = self.ferries_wanted(game, side, sight);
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
            // (Not one building a ship already: the nearest port was told to
            // build the one it was building, a thousand times a turn, and
            // the turn ran out before any ship sailed.)
            .filter(|c| c.production().is_none_or(|p| carrier(p) == 0))
            // (Full or not: a ship done in a full port steps out onto the
            // water beside it, and loads from the shore there. Only ports
            // with room built them, and an island's ports were all full: it
            // built none in forty rounds.)
            .filter(|c| sea_joins(map, c.pos, &|h| pieces.contains(&across.piece(h))))
            .collect();
        if ports.is_empty() {
            return None;
        }
        // (A port that can pay for one: none, and it has to make room.)
        ports.retain(|c| c.units.iter().any(|p| carrier(p) > 1 && affordable(p)));
        // (The nearest to what is across, and an idle one of those as near as
        // makes little odds, 8 hexes: one at work loses what it has done.
        // Idle first, any distance, built ships sixty hexes off.)
        ports.sort_by_key(|c| (near(c.pos) / 8, c.production().is_some(), near(c.pos), c.pos.row, c.pos.col));
        let Some(port) = ports.first() else { return Some(Err(())) };
        let i = (0..port.units.len())
            .filter(|i| carrier(&port.units[*i]) > 1 && affordable(&port.units[*i]))
            .max_by_key(|i| (carrier(&port.units[*i]), std::cmp::Reverse(port.units[*i].cost)))?;
        Some(Ok((port.id, i)))
    }
}

/// How many more `ship`, in a port, can take aboard: what it carries less
/// those aboard (not those of the city who stay), and no more than its hex
/// has room for.
fn room_to_load(map: &Map, ship: &Unit, staying: &[UnitId]) -> usize {
    let here = map.units_at(ship.pos());
    let soldier = |id: &&UnitId| map.travel(**id) == Travel::Land && !map.is_commander(**id);
    let aboard = here.iter().filter(soldier).filter(|id| !staying.contains(id)).count();
    let on_hex = here.iter().filter(|id| !map.is_commander(**id)).count();
    (map.carries(ship.id()) as usize).saturating_sub(aboard).min(MAX_STACK.saturating_sub(on_hex))
}

/// True if the open water beside `port` joins, by open water, the water
/// beside a hex that `shore` takes.
/// Which pieces of land `side` can go to across the water: any, if it has
/// flyers or no port; else those the sea joins to one of the ports of its
/// main piece. (Only land its ships can sail to: one by straight line on a
/// lake or the other ocean kept its ships in port for good.) Each piece is
/// searched once.
fn goes_to<'a>(game: &'a Game, side: Side, across: &'a Across) -> impl FnMut(u32) -> bool + 'a {
    let map = &game.map;
    let ports: Vec<Hex> = map
        .cities()
        .iter()
        .filter(|c| c.side == side && across.piece(c.pos) == across.main())
        .filter(|c| map.by_the_sea(c.pos))
        .map(|c| c.pos)
        .collect();
    let flies = map.units().of_side(side).any(|u| map.contains(u.pos()) && map.travel(u.id()) == Travel::Air);
    let mut by_sea: Vec<(u32, bool)> = Vec::new();
    move |piece: u32| {
        if flies || ports.is_empty() {
            return true;
        }
        match by_sea.iter().find(|(p, _)| *p == piece) {
            Some((_, joins)) => *joins,
            None => {
                let joins = ports.iter().any(|port| sea_joins(map, *port, &|h| across.piece(h) == piece));
                by_sea.push((piece, joins));
                joins
            }
        }
    }
}

fn sea_joins(map: &Map, port: Hex, shore: &dyn Fn(Hex) -> bool) -> bool {
    let cols = usize::from(map.cols());
    let at = |h: Hex| usize::from(h.row) * cols + usize::from(h.col);
    let mut seen = vec![false; usize::from(map.rows()) * cols];
    // (Under bridges too: a ship goes there. Alqarin, whose only water was
    // under its bridge, was no port.)
    let mut todo: Vec<Hex> = map.neighbours(port).filter(|h| map.sea(*h)).collect();
    for h in &todo {
        seen[at(*h)] = true;
    }
    while let Some(here) = todo.pop() {
        if map.neighbours(here).any(|h| h != port && shore(h)) {
            return true;
        }
        for there in map.neighbours(here) {
            if !seen[at(there)] && map.sea(there) {
                seen[at(there)] = true;
                todo.push(there);
            }
        }
    }
    false
}

/// [`sail`], for the warships (`navy`).
pub(super) fn sail_to(
    game: &Game,
    (side, sight): (Side, &Sight),
    ship: &Unit,
    riders: &[UnitId],
    to: Hex,
) -> Option<Order> {
    sail(game, (side, sight), ship, riders, to)
}

/// The ship's step this turn toward `to` (open water, or a port), with
/// those aboard: a move of them all, or none.
fn sail(game: &Game, (side, sight): (Side, &Sight), ship: &Unit, riders: &[UnitId], to: Hex) -> Option<Order> {
    let map = &game.map;
    // (The ship counts: it is no commander. Room was once a unit too
    // many, and the game refused the move every turn.)
    let aboard: Vec<UnitId> = riders.iter().copied().chain([ship.id()]).collect();
    let room = |h: Hex| h == ship.pos() || super::wary::room(game, side, &aboard, h);
    let (step, _) = game.known_step_toward(ship, to, &room, sight)?;
    if step == ship.pos() || hostile(map, side, step) {
        return None;
    }
    let mut units = vec![ship.id()];
    units.extend_from_slice(riders);
    Some(Order::Move { units, to: step })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::scenario::{self, Scenario};

    /// A ship in port has room for what it carries less those aboard, not
    /// counting the city's garrison that stays, and no more than its hex has
    /// room for: six transports once sat empty in full ports for a hundred
    /// rounds, their room counted with the garrison.
    #[test]
    fn a_ship_in_port_has_room_for_all_but_who_stays() {
        let mut rows = vec![format!("{}{}", "g".repeat(10), "w".repeat(10)); 20];
        rows[10] = format!("{}c{}", "g".repeat(9), "w".repeat(10));
        let terrain = format!("20\n20\n{}\n", rows.join("\n"));
        let units = "unit soldiers\nname Soldiers\nstrength 3\nmoves 12\nenter grass 2, city 1\n\
                     unit transport\nname Transport\nstrength 1\nmoves 12\ntravels sea\ncarries 4\nenter water 2, city 2\n";
        let cities = "city 10 9\nname Redport\nside red\n";
        let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
        let mut game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let port = Hex::new(10, 9);
        let put = |game: &mut Game, kind: &str| {
            let kind = game.map.units().kind_named(kind).unwrap();
            let id = game.map.new_unit_of(Side::Red, kind).unwrap();
            game.map.place_unit(id, port).unwrap();
            id
        };
        let ship = put(&mut game, "transport");
        let garrison: Vec<UnitId> = (0..3).map(|_| put(&mut game, "soldiers")).collect();
        let at = |game: &Game| game.map.units().get(ship).unwrap().clone();
        assert_eq!(room_to_load(&game.map, &at(&game), &garrison), 4, "the garrison stays: room for four");
        assert_eq!(room_to_load(&game.map, &at(&game), &[]), 1, "three of them aboard: one more");
        let more: Vec<UnitId> = (0..4).map(|_| put(&mut game, "soldiers")).collect();
        let staying: Vec<UnitId> = garrison.iter().chain(&more).copied().collect();
        assert_eq!(room_to_load(&game.map, &at(&game), &staying), 0, "a full hex: no room");
    }

    /// Two islands, red's cities even on them: one city more on the other
    /// does not make it red's home (its main piece); two more do. (Even
    /// islands, a city changing hands turned its home armies into ones
    /// across, and back the next round.)
    #[test]
    fn its_home_island_changes_only_when_another_clearly_outgrows_it() {
        let mut rows = vec![format!("{}{}{}", "g".repeat(9), "w".repeat(3), "g".repeat(9)); 21];
        let at = [(2, 2), (8, 2), (14, 2), (2, 18), (8, 18), (14, 18), (18, 14), (18, 16)];
        for (r, c) in at {
            rows[r].replace_range(c..c + 1, "c");
        }
        let terrain = format!("21\n21\n{}\n", rows.join("\n"));
        let units = "unit soldiers\nname Soldiers\nstrength 3\nmoves 12\nenter grass 2, city 1\n";
        let mut cities = String::new();
        for (i, (r, c)) in at.iter().enumerate() {
            let side = if i < 6 { "side red\n" } else { "" };
            cities.push_str(&format!("city {r} {c}\nname C{i}\n{side}produce soldiers 1\n"));
        }
        cities.push_str("city 20 8\nname Bluemoor\nside blue\n");
        let mut rows2 = rows.clone();
        rows2[20].replace_range(8..9, "c");
        let terrain = terrain.replace(&rows[20], &rows2[20]);
        let (map, warnings) = scenario::parse(&terrain, Some(units), Some(&cities)).unwrap();
        let game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let mut setup = crate::setup::Setup::solo(&game.map, None, "passive");
        setup.set_players("red=passive,blue=passive").unwrap();
        let mut game = game.with_setup(setup);
        let mut planner = Planner::new(crate::planner::STEADY);
        let home = |planner: &mut Planner, game: &Game| {
            let across = planner.across(game, Side::Red, &game.sight(Side::Red));
            across.piece(Hex::new(2, 2)) == across.main()
        };
        assert!(home(&mut planner, &game), "even: the first, the west");
        let next = |game: &mut Game, city: usize| {
            let id = game.map.city_at(Hex::new(at[city].0 as u16, at[city].1 as u16)).unwrap().id;
            game.map.city_mut(id).unwrap().side = Side::Red;
            game.apply(Order::EndTurn).unwrap();
            game.apply(Order::EndTurn).unwrap();
        };
        next(&mut game, 6);
        assert!(home(&mut planner, &game), "one city more in the east: the west is home still");
        next(&mut game, 7);
        assert!(!home(&mut planner, &game), "two more: the east is home now");
    }
}
