//! Cities and what they can produce.
//!
//! C++: src/state/city.h, src/state/city.cpp (UnitProd, City, CityManager)

use std::cell::RefCell;
use std::rc::Rc;

use super::hex::Hex;
use super::units::Side;

/// A kind of unit a city can build.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnitProd {
    pub basename: String,
    /// Turns to build.
    pub time: u32,
    pub cost: u32,
    pub upkeep: u32,
    pub strength: u32,
    pub movement: u32,
}

/// Names a city in [`Cities`].
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub struct CityId(pub u32);

/// Where a city sends the units it builds (`City::sends`, `Order::Rally`).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum Sends {
    /// They stay in it, and wait for orders.
    #[default]
    Stay,
    /// They stay in it and defend it (`Order::Defend`): nobody need see to
    /// them (a garrison).
    Defend,
    /// They go along a route, a turn at a time (`Order::GoTo`): the stops in
    /// order, the last where they end. Never empty.
    Route(Vec<Hex>),
    /// They go to one of the side's rally points (`Game::rally_points`), by
    /// way of a temple near the way first if `bless`.
    Point { n: u8, bless: bool },
}

/// The most items a city's queue holds.
pub const MAX_QUEUE: usize = 8;

/// An item of a city's queue (`City::queue`, `Order::Queue`): what it
/// builds (an index into `City::units`), how many (one at least), and where
/// they go.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QueueItem {
    pub what: usize,
    pub count: u32,
    pub sends: Sends,
}

/// What a city's queue does once its last item is built.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum QueueEnd {
    /// It stops: the city builds nothing, and waits for orders.
    #[default]
    Stop,
    /// It goes back to the item `from` (0 is the first) and on from there,
    /// `times` times (`None`: for ever), and then stops.
    Repeat { from: usize, times: Option<u32> },
}

/// A city's production queue: what it builds, in turn. Empty: none (the
/// city builds what `City::building` says, one after another, for ever).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Queue {
    pub items: Vec<QueueItem>,
    pub end: QueueEnd,
    /// The item being built, and how many of it are out already.
    pub at: usize,
    pub made: u32,
    /// How many times it has gone back (`QueueEnd::Repeat`).
    pub rounds: u32,
}

impl Queue {
    /// True if there is no queue.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The item being built, if there is a queue.
    pub fn current(&self) -> Option<&QueueItem> {
        self.items.get(self.at)
    }
}

/// When a city holds a unit it has finished, rather than let it out: while
/// its holder's upkeep is at least so many percent of its taxes (the owner,
/// 2026-11-30: "production slowdown when upkeep raises to high ... Each city
/// can set a threshold to pause production ... (off by default) ... can
/// also be set above 100 ... a global setting each city can override"). It
/// waits, as one waits for gold, and comes out on a pay day the upkeep is
/// below it again.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Hash)]
pub enum Hold {
    /// As its holder holds all its cities (`Game::hold_of`): at first.
    #[default]
    Side,
    /// Never, whatever its holder's.
    Off,
    /// At this percent of the taxes.
    At(u32),
}

/// The highest share a city may hold at, in percent of the taxes.
pub const MAX_HOLD: u32 = 999;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct City {
    pub id: CityId,
    /// When it holds what it has finished (`Hold`): as its holder holds all
    /// its cities (at first), never, or at a share of its own.
    pub hold: Hold,
    pub side: Side,
    pub name: String,
    /// What the city can build.
    pub units: Vec<UnitProd>,
    pub pos: Hex,
    pub walls: u32,
    /// The gold it brings its holder at the start of each of its turns (its
    /// taxes).
    pub income: u32,
    /// The level the units it builds start at: 1, or more where it trains
    /// them (a veteran, 2; elite, 3).
    pub trains: u8,
    /// The side whose capital it is, if the map says (`capital` in
    /// `cities.txt`): its holder may be another. Read by the computer's
    /// players; no rule.
    pub capital: Option<Side>,
    /// Where the units it builds go (`Order::Rally`): they stay in it (at
    /// first), or defend it, or go somewhere. With a queue, the item's.
    pub sends: Sends,
    /// Its production queue (`Order::Queue`): while it has one, `building`
    /// and `sends` are its item's.
    pub queue: Queue,
    /// Its holder said it is to build nothing (it is no task that needs
    /// orders while it does not).
    pub resting: bool,
    /// What it is building: an index into `units`, or nothing. Set it with
    /// `Map::set_production`.
    pub building: Option<usize>,
    /// The turns it has worked on what it is building, toward that's `time`.
    pub progress: u32,
}

impl City {
    /// What it is building, if anything.
    pub fn production(&self) -> Option<&UnitProd> {
        self.building.and_then(|i| self.units.get(i))
    }

    /// A turn of work on what it builds (`Map::produce`, and the forecast
    /// of it, `Game::forecast`): what it builds, if that is done now, ready
    /// to be paid for and placed (until it is, it stays done and waits).
    pub fn work(&mut self) -> Option<UnitProd> {
        let prod = self.production().cloned()?;
        let time = prod.time.max(1);
        self.progress = self.progress.saturating_add(1).min(time);
        (self.progress >= time).then_some(prod)
    }

    /// A unit of what it builds is out: its queue, if it has one, goes on
    /// (the next of the item, the next item, back to where it repeats from,
    /// or, at its end, nothing, and the city waits for orders).
    pub fn built_one(&mut self) {
        let Some(count) = self.queue.current().map(|item| item.count) else { return };
        self.queue.made += 1;
        if self.queue.made < count {
            return;
        }
        self.queue.made = 0;
        self.queue.at += 1;
        if self.queue.at >= self.queue.items.len() {
            match self.queue.end {
                QueueEnd::Repeat { from, times } if times.is_none_or(|t| self.queue.rounds < t) => {
                    self.queue.rounds += 1;
                    self.queue.at = from.min(self.queue.items.len() - 1);
                }
                _ => {
                    // (Where its last item sent its units is not where a
                    // later order's go.)
                    self.queue = Queue::default();
                    (self.building, self.progress, self.resting, self.sends) = (None, 0, false, Sends::Stay);
                    return;
                }
            }
        }
        self.follow_queue();
    }

    /// Its work and where its units go are its queue's item's.
    pub fn follow_queue(&mut self) {
        let Some(item) = self.queue.current().cloned() else { return };
        if self.building != Some(item.what) {
            (self.building, self.progress) = (Some(item.what), 0);
        }
        self.sends = item.sends;
        self.resting = false;
    }
}

/// What a city brings in a turn unless its map says otherwise.
pub const DEFAULT_INCOME: u32 = 10;

/// The owner's rules (2026-11-20): a city's holder raises its walls a level
/// at a time (`Order::Walls`), once a turn, up to `WALLS_CAP`; a level costs
/// `WALL_PRICE` for each level it raises them to (to 3, 75 gold: nearly two
/// turns of a capital's taxes). A city that is taken loses a level.
pub const WALLS_CAP: u32 = 6;
pub const WALL_PRICE: u32 = 25;

/// What it costs to raise walls of `walls` a level.
pub fn wall_price(walls: u32) -> u32 {
    WALL_PRICE.saturating_mul(walls.saturating_add(1))
}

/// Every city on the map.
#[derive(Clone, Debug, Default)]
pub struct Cities {
    cities: Vec<City>,
    /// Where each city is, by hex, made when first asked (`at`). (The
    /// rules ask what city is on a hex for every hex a way is sought
    /// through: going down the list each time was much of a long game's
    /// time on a map of many cities; then a search of a sorted list was,
    /// asked several times for each hex of each way: now a hex is looked
    /// up at once.)
    index: RefCell<Index>,
}

/// Where the cities are (`Cities::index`).
#[derive(Clone, Debug, Default)]
struct Index {
    /// The first city on each hex; `None`: to be made again. (Shared by
    /// the copies of the map, which are many: a view for every order an
    /// agent gives.)
    by_hex: Option<Rc<ByHex>>,
    /// The cities lent out to be changed since it was made (`get_mut`),
    /// each with where it was: one that is somewhere else now (nothing
    /// moves a city, but nothing stops it) has it made again.
    lent: Vec<(u32, Hex)>,
}

/// Each hex's first city (`Cities::at`): row-major over the rows and
/// columns as far as the farthest city, its place in the list and one, or
/// 0 for none. Empty if that would be too big (cities far off any map
/// there can be, made by hand): then the list is gone through.
#[derive(Debug)]
struct ByHex {
    cols: usize,
    first: Vec<u32>,
}

impl ByHex {
    /// The most hexes it keeps: more than the biggest map has.
    const MOST: usize = 1 << 20;

    fn of(cities: &[City]) -> ByHex {
        let rows = cities.iter().map(|c| usize::from(c.pos.row) + 1).max().unwrap_or(0);
        let cols = cities.iter().map(|c| usize::from(c.pos.col) + 1).max().unwrap_or(0);
        if rows.saturating_mul(cols) > ByHex::MOST {
            return ByHex { cols: 0, first: Vec::new() };
        }
        let mut first = vec![0u32; rows * cols];
        for (i, city) in cities.iter().enumerate() {
            let cell = &mut first[usize::from(city.pos.row) * cols + usize::from(city.pos.col)];
            if *cell == 0 {
                *cell = i as u32 + 1;
            }
        }
        ByHex { cols, first }
    }

    /// The place in the list of the first city on `pos`.
    fn find(&self, cities: &[City], pos: Hex) -> Option<usize> {
        if self.first.is_empty() && !cities.is_empty() {
            return cities.iter().position(|c| c.pos == pos);
        }
        let col = usize::from(pos.col);
        if col >= self.cols {
            return None;
        }
        let i = *self.first.get(usize::from(pos.row) * self.cols + col)?;
        i.checked_sub(1).map(|i| i as usize)
    }
}

impl Cities {
    pub fn new() -> Cities {
        Cities::default()
    }

    /// Add a neutral city. C++: CityManager::newCity
    pub fn new_city(&mut self, name: &str, pos: Hex, walls: u32) -> CityId {
        let id = CityId(self.cities.len() as u32);
        let city = City {
            id,
            side: Side::Grey,
            name: name.to_string(),
            units: Vec::new(),
            pos,
            walls,
            income: DEFAULT_INCOME,
            trains: 1,
            capital: None,
            sends: Sends::Stay,
            queue: Queue::default(),
            resting: false,
            building: None,
            progress: 0,
            hold: Hold::Side,
        };
        self.cities.push(city);
        self.index.get_mut().by_hex = None;
        id
    }

    /// Add a kind of unit to what a city can build. Returns false if there is no
    /// such city. C++: CityManager::addCityProd
    pub fn add_city_prod(&mut self, id: CityId, prod: UnitProd) -> bool {
        match self.get_mut(id) {
            Some(city) => {
                city.units.push(prod);
                true
            }
            None => false,
        }
    }

    /// C++: CityManager::numCities
    pub fn len(&self) -> usize {
        self.cities.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cities.is_empty()
    }

    /// C++: CityManager::getCity
    pub fn get(&self, id: CityId) -> Option<&City> {
        self.cities.get(id.0 as usize)
    }

    pub fn get_mut(&mut self, id: CityId) -> Option<&mut City> {
        let was = self.cities.get(id.0 as usize)?.pos;
        // (Its place could be changed: if it is, where the cities are is
        // found again.)
        let index = self.index.get_mut();
        if index.by_hex.is_some() {
            if index.lent.len() >= self.cities.len() {
                *index = Index::default();
            } else {
                index.lent.push((id.0, was));
            }
        }
        self.cities.get_mut(id.0 as usize)
    }

    /// C++: CityManager::firstCity / nextCity
    pub fn iter(&self) -> impl Iterator<Item = &City> {
        self.cities.iter()
    }

    /// The city on a hex, if there is one. C++: Map::getCity
    pub fn at(&self, pos: Hex) -> Option<&City> {
        // (As it is most often: made, and nothing lent since.)
        let found = match self.index.try_borrow() {
            Ok(index) if index.lent.is_empty() => index.by_hex.as_ref().map(|by_hex| by_hex.find(&self.cities, pos)),
            _ => None,
        };
        let found = match found {
            Some(found) => found,
            None => {
                let mut index = self.index.borrow_mut();
                let index = &mut *index;
                if index.lent.drain(..).any(|(i, was)| self.cities.get(i as usize).is_none_or(|c| c.pos != was)) {
                    index.by_hex = None;
                }
                index.by_hex.get_or_insert_with(|| Rc::new(ByHex::of(&self.cities))).find(&self.cities, pos)
            }
        };
        self.cities.get(found?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_counts_a_turn_and_a_done_unit_stays_done() {
        let mut cities = Cities::new();
        let id = cities.new_city("Alder", Hex::new(3, 4), 2);
        let city = cities.get_mut(id).unwrap();
        assert_eq!(city.work(), None, "nothing to build");
        let prod = UnitProd { basename: "pikes".into(), time: 2, cost: 5, upkeep: 1, strength: 2, movement: 10 };
        city.units.push(prod.clone());
        city.building = Some(0);
        assert_eq!((city.work(), city.progress), (None, 1));
        assert_eq!((city.work(), city.progress), (Some(prod.clone()), 2));
        // Not paid for: it stays done, and is done again the next turn.
        assert_eq!((city.work(), city.progress), (Some(prod.clone()), 2));
        // A unit of no turns takes one.
        city.units[0].time = 0;
        city.progress = 0;
        assert_eq!((city.work(), city.progress), (Some(UnitProd { time: 0, ..prod }), 1));
    }

    #[test]
    fn cities_start_neutral_and_are_found_by_position() {
        let mut cities = Cities::new();
        assert!(cities.is_empty());
        let a = cities.new_city("Alder", Hex::new(3, 4), 2);
        let b = cities.new_city("Birch", Hex::new(9, 1), 0);
        assert_eq!((a, b), (CityId(0), CityId(1)));
        assert_eq!(cities.len(), 2);
        let city = cities.get(a).unwrap();
        assert_eq!((city.name.as_str(), city.side, city.walls), ("Alder", Side::Grey, 2));
        assert_eq!(cities.at(Hex::new(9, 1)).map(|c| c.id), Some(b));
        assert!(cities.at(Hex::new(0, 0)).is_none());
        assert_eq!(cities.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Alder", "Birch"]);
        // Found where they are after a city is added, and after one moves
        // (nothing moves one, but nothing stops it); of two on a hex, the
        // first: a few, and many (which are looked up by hex).
        for many in [false, true] {
            let mut cities = cities.clone();
            if many {
                for i in 0..20 {
                    cities.new_city("Elm", Hex::new(20 + i, 7), 0);
                }
            }
            let at = |cities: &Cities, row: u16, col: u16| cities.at(Hex::new(row, col)).map(|c| c.id);
            assert_eq!(at(&cities, 9, 1), Some(b));
            assert_eq!(at(&cities, 25, 7), many.then_some(CityId(7)));
            let c = cities.new_city("Cedar", Hex::new(9, 1), 0);
            assert_eq!(at(&cities, 9, 1), Some(b));
            cities.get_mut(a).unwrap().walls = 3;
            cities.get_mut(b).unwrap().pos = Hex::new(5, 5);
            assert_eq!(at(&cities, 9, 1), Some(c));
            assert_eq!(at(&cities, 5, 5), Some(b));
            assert_eq!(at(&cities, 3, 4), Some(a));
            assert!(at(&cities, 0, 0).is_none());
            // (Lent out many times before it is asked again.)
            for _ in 0..50 {
                cities.get_mut(a).unwrap().walls += 1;
            }
            cities.get_mut(c).unwrap().pos = Hex::new(6, 6);
            assert_eq!(at(&cities, 6, 6), Some(c));
            assert!(at(&cities, 9, 1).is_none());
        }
    }

    /// Cities far off any map there can be (made by hand) are found too:
    /// by going down the list, not by a picture of hexes that big.
    #[test]
    fn cities_far_off_are_found_too() {
        let mut cities = Cities::new();
        assert!(cities.at(Hex::new(0, 0)).is_none());
        let a = cities.new_city("Alder", Hex::new(3, 4), 0);
        let far = cities.new_city("Yonder", Hex::new(u16::MAX, u16::MAX), 0);
        let b = cities.new_city("Birch", Hex::new(3, 4), 0);
        assert_eq!(cities.at(Hex::new(u16::MAX, u16::MAX)).map(|c| c.id), Some(far));
        assert_eq!(cities.at(Hex::new(3, 4)).map(|c| c.id), Some(a));
        assert!(cities.at(Hex::new(4, 3)).is_none());
        cities.get_mut(far).unwrap().pos = Hex::new(1, 1);
        assert_eq!(cities.at(Hex::new(1, 1)).map(|c| c.id), Some(far));
        cities.get_mut(a).unwrap().pos = Hex::new(2, 2);
        assert_eq!(cities.at(Hex::new(3, 4)).map(|c| c.id), Some(b));
    }

    #[test]
    fn production_is_added_to_the_named_city() {
        let mut cities = Cities::new();
        let a = cities.new_city("Alder", Hex::new(3, 4), 2);
        let prod = UnitProd { basename: "Militia".to_string(), time: 1, cost: 4, upkeep: 2, strength: 1, movement: 8 };
        assert!(cities.add_city_prod(a, prod.clone()));
        assert!(!cities.add_city_prod(CityId(5), prod.clone()));
        assert_eq!(cities.get(a).unwrap().units, [prod]);
    }
}
