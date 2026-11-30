//! The computer's players that plan ahead: one agent, in a few styles
//! (`steady`, `bold`, `careful`). Each turn, order by order, it:
//!
//! 1. keeps its treasury in hand: what its cities build is what it can keep
//!    (their upkeep within its taxes, and a share of its gold a turn: the
//!    treasury is not a hoard) and what is worth most *under the rules
//!    of this game* (with little chance in battle a strong unit is worth far
//!    more than a weak one; with much, or with stacks that fight as one, the
//!    numbers count), and it keeps a commander;
//! 2. defends: a city with other sides' units near enough to strike keeps
//!    defenders enough for the threat, and free units near it come in;
//! 3. strikes where the odds are good enough for its style (the odds are the
//!    game's own, so the rules in effect are in them), waves at walls when
//!    more follow, and stacks it can beat in the field;
//! 4. gathers the rest into armies around its commander, blessed at the
//!    temples on the way (when half of a stack has a blessing to get), and
//!    sends each toward the city most worth taking for the trouble, never
//!    to stand where a stack it could not beat can come to it (`wary`).
//!
//! It is given its side's view of the game (`Game::view_for`) and knows no
//! more than a person would: with fog of war, a city it cannot see is one it
//! goes to look at before it attacks (what it remembers of its garrison
//! counts), the other sides' stacks it saw near its cities lately are a
//! threat to them still, and a place the game refuses to send it (something
//! unseen in the way) it leaves be for a while. With total fog, it goes by
//! the land it has seen, and when it knows of no city to go for, it goes to
//! see more.
//!
//! Not a port: the C++ had no players.

use crate::agents::Agent;
use crate::game::{Game, Sight};
use crate::orders::Order;
use crate::state::combat::{System, walls_bonus};
use crate::state::{
    CityId, Hex, HexSide, MAX_STACK, Side, TileType, Travel, Unit, UnitId, UnitProd, compute_range, hostile,
};

mod memo;
mod navy;
mod overseas;
mod rounds;
mod wary;

/// What makes one style of play another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    pub name: &'static str,
    /// Units that stay in each of its cities, at the least.
    pub keep: usize,
    /// The odds, in percent, it attacks at; and those it starts a wave at
    /// when more than a stack can follow.
    pub dare: u32,
    pub wear: u32,
    /// How much of a threat it answers with defenders, in percent of the
    /// threat's strength.
    pub guard: u32,
    /// Units it gathers before it marches on a city it cannot see, or that is
    /// held. (One fewer than it was, for each style and never under three:
    /// waiting is dear. With four, the steady planner won far fewer games
    /// than with three, in rounds and in turns.)
    pub muster: usize,
    /// What its cities' work weighs, in percent: speed (a unit's moves), and
    /// price (against what it is worth).
    pub speed: u32,
    pub thrift: u32,
    /// How much a stack of another side may be worth, in percent of its own
    /// stack's worth, for that stack to go where the other could come to
    /// it (`wary`).
    pub nerve: u32,
    /// Whether its stacks mass: one not full joins a bigger it can get to,
    /// and goes for a city another goes for (`join_mates`,
    /// `shared_target`). (A knob for a weaker player, one day.)
    pub masses: bool,
    /// For how many rounds of the game's start a city nothing threatens
    /// keeps nobody: the whole starting army takes the field, and what the
    /// cities build after keeps them (the owner's way, 2026-11-27: "send
    /// the entire starting stack into the field and then backfill a
    /// garrison").
    pub opening: u32,
    /// Under fog of war, how many a city near another side's keeps at the
    /// least: it cannot see a threat coming (a city sees three hexes, a turn
    /// on roads goes twenty), and one unit fell to any stack; four make an
    /// attacker bleed for it.
    pub border: usize,
    /// In the opening, how many defenders its capital builds of its quickest
    /// units, at once, while the starting army takes the field (the owner's
    /// way: "make sure the capitol is never left open"), before it builds
    /// what it would as any city. (A weaker player might keep its starters
    /// home.)
    pub founding: usize,
    /// Across the water, one ship in this many goes to a second front, a
    /// city far from the first (the owner, 2026-11-27: "devote more to one
    /// side and force the other to defend"), once it has three ferries;
    /// 0: one front. (A weaker player might keep to one.)
    pub fronts: usize,
    /// Under fog, how many its capital keeps when another side's city is
    /// within `HOME_MARCHES` marches of it (a fat stack is seen a march off,
    /// too late to call an army home: green's eights took Azrubel, four in
    /// it, the round after blue saw them). At least `border`.
    pub home: usize,
    /// Whether a fat stack coming calls its field army home (`recall`).
    pub recall: bool,
    /// Under fog, how many of its cities facing another side (its capital
    /// first) keep a patrol out on the way the enemy would come (`pickets`):
    /// one unit going back and forth along the road, to see what comes
    /// before it strikes (the owner, 2026-11-28: "utilize the patrol
    /// feature to get better coverage"). 0: none.
    pub pickets: usize,
    /// Under fog, how many its standing reserve holds at the most: a stack
    /// kept beside its capital while the capital faces another side, of a
    /// quarter of its field army (half, facing a side that holds more
    /// cities than it), to come in or strike what comes (`reserve`; blue's
    /// army was thirty hexes off when green's eights came). 0: none.
    pub reserve: usize,
    /// How much more, in percent, a city of a side that took one of its
    /// cities in the last `GRUDGE_ROUNDS` rounds is worth to it to go for;
    /// twice as much more for the city it lost itself (the owner, 2026-11-28:
    /// black took twenty cities a game from purple and yellow, who took one
    /// back and went on for their old targets; held to it, they turn on who
    /// takes from them, as a person would). 0: none.
    pub grudge: u32,
}

/// Balanced: armies around a commander, cities defended as they are
/// threatened, attacks at fair odds.
pub const STEADY: Style = Style {
    name: "steady",
    keep: 1,
    dare: 60,
    wear: 25,
    guard: 100,
    muster: 3,
    speed: 30,
    thrift: 100,
    nerve: 100,
    masses: true,
    opening: 10,
    border: 4,
    founding: 2,
    fronts: 3,
    home: 6,
    recall: true,
    pickets: 3,
    reserve: 6,
    grudge: 100,
};
/// Fast and many: grabs the empty and weak cities first, few defenders,
/// attacks at lower odds.
pub const BOLD: Style = Style {
    name: "bold",
    keep: 1,
    dare: 55,
    wear: 18,
    guard: 70,
    muster: 3,
    speed: 20,
    thrift: 140,
    nerve: 130,
    masses: true,
    opening: 12,
    border: 3,
    founding: 2,
    fronts: 2,
    home: 5,
    recall: true,
    pickets: 2,
    reserve: 4,
    grudge: 100,
};
/// Slow and sure: strong defenders, big armies, high odds.
pub const CAREFUL: Style = Style {
    name: "careful",
    keep: 1,
    dare: 68,
    wear: 30,
    guard: 150,
    muster: 4,
    speed: 10,
    thrift: 70,
    nerve: 80,
    masses: true,
    opening: 6,
    border: 5,
    founding: 2,
    fronts: 4,
    home: 8,
    recall: true,
    pickets: 4,
    reserve: 8,
    grudge: 100,
};

/// For a beginner (the owner, 2026-11-27: "eventually we will need 'dumber'
/// AI players for beginners"): timid and slow. It waits for sure odds and a
/// big army, shies from where it could be caught, builds cheap, answers
/// half a threat, keeps its stacks apart, keeps its starting army home in
/// the opening, keeps small garrisons, goes across the water on one front
/// only, and does not call its army home when a fat stack comes. (Bold, at
/// poor odds and walking into danger, it beat the steady planner.)
pub const NOVICE: Style = Style {
    name: "novice",
    keep: 1,
    dare: 75,
    wear: 40,
    guard: 50,
    muster: 5,
    speed: 10,
    thrift: 60,
    nerve: 60,
    masses: false,
    opening: 0,
    border: 2,
    founding: 0,
    fronts: 0,
    home: 2,
    recall: false,
    pickets: 0,
    reserve: 0,
    grudge: 0,
};

pub const STYLES: [Style; 4] = [STEADY, BOLD, CAREFUL, NOVICE];

/// The style of a name.
pub fn style(name: &str) -> Option<Style> {
    STYLES.into_iter().find(|s| s.name == name)
}

/// Over how many turns it would spend its treasury on upkeep: its cities
/// build what its taxes keep and a share of its gold besides
/// (`Planner::reserve`). (Played out: 6, 8 and 12 win alike, 24 less.)
/// How many times in a turn the economy sets one city to build something
/// before it stops for the turn (four is the most seen in games where its
/// rules did not go round in a circle; one that does went on for ever).
const MAX_BUILDS: usize = 5;

const SPEND: u32 = 12;

/// What threatens each of a side's cities (see [`threat`]).
type Threats = Vec<(CityId, f64)>;

/// A player of a [`Style`].
pub struct Planner {
    style: Style,
    /// The turn it is playing (round and side), and the units it has given an
    /// order this turn (or kept back).
    turn: Option<(u32, Side)>,
    done: Vec<UnitId>,
    /// In rounds, the hexes it has sent an attack (or gathered for one) at
    /// this round: nothing has moved yet, so each looks untouched, and
    /// stack after stack went for it, to come in one after the other.
    aimed: Vec<Hex>,
    /// The cities its stacks went for this turn: another goes for one of
    /// them rather than one of its own not much nearer (`shared_target`).
    goals: Vec<Hex>,
    /// The cities of its own land its ships go for, the sea way being much
    /// the shorter (`overseas::coastal`), worked out once a turn.
    coast: Option<((u32, Side), Vec<CityId>)>,
    /// The second half of a swap between two of its stacks (`swap_with`),
    /// given as its next order.
    swap: Option<Order>,
    /// What threatens each of its cities, worked out once a turn; and the
    /// fat stacks that menace each (`menace`).
    threats: Option<((u32, Side), Threats)>,
    menaces: Option<((u32, Side), Menaces)>,
    /// Its cities a fat stack menaces that what they hold would not hold,
    /// and what they lack (`homes`); and what it called home to each this
    /// turn (`recall`).
    menaced: Vec<(Hex, f64, u32)>,
    recalled: Vec<(Hex, f64)>,
    /// Its units sent home to a city a fat stack menaces, each with the
    /// city and the last round it was menaced: they keep to it while it is,
    /// and `DEFEND_ROUNDS` after (`recall`).
    defending: Vec<(UnitId, Hex, u32)>,
    /// Its capital, kept while it holds it (`Planner::seat`).
    seat: Option<CityId>,
    /// Its pickets, each on patrol with its waypoints; and the beats they
    /// patrol, as worked out in the round (`pickets`).
    pickets: Vec<(UnitId, Beat)>,
    covered: (u32, Vec<Hex>),
    /// Its standing reserve beside its capital (`reserve`).
    reserve: Vec<UnitId>,
    /// Under fog, its cities another side would go for next, as it guesses
    /// (`foreseen`), worked out once a turn.
    foreseen: Option<((u32, Side), Vec<Foreseen>)>,
    /// The strongest garrison of a city of nobody's it has seen, what it is
    /// worth outside walls (`likely_takes`).
    neutrals: Option<f64>,
    /// Where its armies gather this turn: its commander's hex at the start
    /// of the turn (or its biggest stack's).
    hub: Option<Hex>,
    /// Hexes the game refused to send it to (something it could not see is
    /// in the way, likely), and the round until which it leaves them be.
    blocked: Vec<(Hex, u32)>,
    /// The orders refused this turn.
    refusals: usize,
    /// Its cities when it last gave an order, and those it lost since, each
    /// with who took it and in what round (`Style::grudge`). (The game it
    /// plays on has no history, `Game::bare`: it keeps its own.)
    mine: Vec<CityId>,
    lost: Vec<(CityId, Side, u32)>,
    /// The cities its stacks stand by without an order to go on, each with
    /// the round they began to and the last round they did (`stalled`).
    stalls: Vec<(Hex, u32, u32)>,
    /// The cities it stood by too long to attack (`stalled`), and the round
    /// until which it goes for others (`is_left`): apart from `blocked`, as
    /// a strike that would win there is still made (the review,
    /// 2026-11-29: an emptied city beside the army was walked past).
    left: Vec<(Hex, u32)>,
    /// Units it sent to a temple this turn: they seek its blessing there.
    pilgrims: Vec<UnitId>,
    /// Where its stacks went to see more of the map this turn (total fog);
    /// and the unit that goes on seeing more while there is land it has not
    /// seen, its scout.
    scouted: Vec<Hex>,
    scout: Option<UnitId>,
    /// How many steps each unit has taken this turn to see more: a few, while
    /// it has the moves (the edge of what it knows is near).
    explored: Vec<(UnitId, u32)>,
    /// How many units it sent home this turn (to make room for better).
    disbanded: usize,
    /// The cities it set to build something this turn, once for each time;
    /// and whether it gave up on its economy for the turn: two of its rules
    /// could undo each other's choice for a city for ever (the review,
    /// 2026-11-30: a captain for want of a commander, then a warship there,
    /// then the captain again...), a thousand orders and no move made.
    built: Vec<CityId>,
    thrifty: bool,
    /// It plays a game of rounds as it plays turns (`<style>/turns`: to
    /// play the two against each other).
    turnwise: bool,
    /// The other sides' stacks it sees and where each could be, as last
    /// worked out (`spot`: the round, the side, and in turns the map's
    /// revision then).
    foes: Option<wary::Spotted>,
    /// Ranges kept between its orders (`memo`).
    memo: std::cell::RefCell<memo::Memo>,
    /// Its walkers' land, in pieces, as last worked out (`overseas`); and
    /// its ships that load in port, each since the turn it began.
    lands: Option<overseas::Remembered>,
    loading: Vec<(UnitId, u32)>,
    /// It was late in the game, last it looked (`economy`).
    late: bool,
    /// The city across its ships and its wing go for (`overseas`); and
    /// the units on their way to a ship that loads, each with its ship.
    beachhead: Option<CityId>,
    bound: Vec<(UnitId, UnitId)>,
    /// The second front's city across, and the ships that go there
    /// (`Style::fronts`).
    second: Option<CityId>,
    seconds: Vec<UnitId>,
    /// Its ships waiting at the water beside their target for the others,
    /// each since the turn it began.
    held: Vec<(UnitId, u32)>,
}

impl Planner {
    pub fn new(style: Style) -> Planner {
        Planner {
            style,
            turn: None,
            done: Vec::new(),
            aimed: Vec::new(),
            goals: Vec::new(),
            swap: None,
            coast: None,
            threats: None,
            menaces: None,
            menaced: Vec::new(),
            recalled: Vec::new(),
            defending: Vec::new(),
            seat: None,
            pickets: Vec::new(),
            covered: (0, Vec::new()),
            reserve: Vec::new(),
            foreseen: None,
            neutrals: None,
            hub: None,
            blocked: Vec::new(),
            refusals: 0,
            mine: Vec::new(),
            lost: Vec::new(),
            stalls: Vec::new(),
            left: Vec::new(),
            pilgrims: Vec::new(),
            scouted: Vec::new(),
            scout: None,
            explored: Vec::new(),
            disbanded: 0,
            built: Vec::new(),
            thrifty: false,
            turnwise: false,
            foes: None,
            memo: std::cell::RefCell::new(memo::Memo::default()),
            lands: None,
            loading: Vec::new(),
            late: false,
            beachhead: None,
            bound: Vec::new(),
            second: None,
            seconds: Vec::new(),
            held: Vec::new(),
        }
    }

    /// A player of `style` that plays a game of rounds as it plays turns:
    /// what the planners did in rounds before they had a way of their own
    /// for them, kept to measure that against.
    pub fn turnwise(style: Style) -> Planner {
        Planner { turnwise: true, ..Planner::new(style) }
    }

    /// True if it plays this game in its way for rounds (`rounds`).
    fn in_rounds(&self, game: &Game) -> bool {
        game.rounds() && !self.turnwise
    }

    /// What of its treasury pays for upkeep its taxes do not, a turn: a
    /// share of it (`SPEND`), so that it fields what it can pay for while
    /// the gold lasts. (Its cities built what its taxes kept, and the gold
    /// piled up: two hundred and more, with small armies.)
    fn reserve(&self, game: &Game, side: Side) -> i64 {
        i64::from(game.gold(side) / SPEND)
    }

    /// True if the unit `id` is one of its pickets or in its standing
    /// reserve: kept for that.
    fn kept(&self, id: UnitId) -> bool {
        self.reserve.contains(&id) || self.pickets.iter().any(|(p, _)| *p == id)
    }

    /// True while it leaves `hex` be (the game refused to send it there, or
    /// its stacks stood by it too long, `stalled`).
    fn is_blocked(&self, hex: Hex, game: &Game) -> bool {
        self.blocked.iter().any(|(h, until)| *h == hex && game.turn() <= *until)
    }

    /// True if it left `hex` be after standing by it too long to attack it
    /// (`stalled`): it goes for other cities, but strikes it if it can.
    fn is_left(&self, hex: Hex, game: &Game) -> bool {
        self.left.iter().any(|(h, until)| *h == hex && game.turn() <= *until)
    }

    /// The cities its stacks stand by (`stalled`), as long as no stack has
    /// stalled since without standing by them still. (The review of
    /// 2026-11-29 held an older stall to be over; let go after a round, the
    /// second stack came less: on ondaril, 128 games in rounds, black held
    /// 24.9 cities at round 100, against 22.3 and 22.9 as it is.)
    fn standing_by(&self) -> impl Iterator<Item = Hex> + '_ {
        self.stalls.iter().map(|(h, ..)| *h)
    }

    /// Its cities that another side holds now, each with that side and the
    /// round: what it has lost since its last order (`Style::grudge`); the
    /// older than `GRUDGE_ROUNDS` forgotten.
    fn note_losses(&mut self, game: &Game, side: Side) {
        let map = &game.map;
        let round = game.turn();
        for id in &self.mine {
            let Some(city) = map.cities().get(*id) else { continue };
            if city.side != side && city.side != Side::Grey {
                self.lost.retain(|(c, ..)| c != id);
                self.lost.push((*id, city.side, round));
            }
        }
        self.lost.retain(|(_, _, when)| when + GRUDGE_ROUNDS >= round);
        self.mine.clear();
        self.mine.extend(map.cities().iter().filter(|c| c.side == side).map(|c| c.id));
    }

    /// What `city` is worth to go for, in percent of its worth to anyone:
    /// more if it took it from it lately, or its holder took one of its own
    /// (`Style::grudge`).
    fn spite(&self, city: &crate::state::City) -> i64 {
        let grudge = i64::from(self.style.grudge);
        if self.lost.iter().any(|(id, ..)| *id == city.id) {
            100 + 2 * grudge
        } else if city.side != Side::Grey && self.lost.iter().any(|(_, taker, _)| *taker == city.side) {
            100 + grudge
        } else {
            100
        }
    }

    /// Its stack goes for `target` and stands by it this round without
    /// going on (near it, or kept from it by what it fears on the way): the
    /// `STALL_ROUNDS`th round running, it leaves the city be for
    /// `STALL_BLOCK` rounds, and its stacks go for another. (Counted only
    /// for a stack near the city, the review's of 2026-11-29, the second
    /// stack came less, as with `standing_by`.)
    fn stalled(&mut self, game: &Game, target: Hex) {
        let round = game.turn();
        self.stalls.retain(|(_, _, last)| last + 1 >= round);
        let since = match self.stalls.iter_mut().find(|(h, ..)| *h == target) {
            Some((_, since, last)) => {
                *last = round;
                *since
            }
            None => {
                self.stalls.push((target, round, round));
                round
            }
        };
        if round + 1 >= since + STALL_ROUNDS {
            self.stalls.retain(|(h, ..)| *h != target);
            self.left.push((target, round + STALL_BLOCK));
        }
    }
}

/// Each of its cities, with what the fat stacks near it are worth and how
/// near the nearest is (`menace`).
type Menaces = Vec<(CityId, (f64, u32))>;

/// A city of its short of defenders, how much worth it lacks, and how much
/// of that against a threat (what `rescue` weighs whether it could be saved
/// by: a border city short of its numbers alone is sent what it lacks
/// whatever comes).
pub(super) type Short = (Hex, f64, f64);

/// How many rounds it leaves a hex be after the game refused to send it
/// there.
const BLOCKED_ROUNDS: u32 = 3;
/// For how many rounds a city it lost, and the side that took it, weigh
/// more (`Style::grudge`).
const GRUDGE_ROUNDS: u32 = 30;
/// How many rounds running its stacks may stand by a city they go for
/// without going on (too weak to attack it, kept from it by what they fear),
/// before it leaves the city be for `STALL_BLOCK` rounds and goes for
/// another: purple's army stood by orange's ironguard for forty rounds
/// while black took its cities.
const STALL_ROUNDS: u32 = 4;
const STALL_BLOCK: u32 = 8;
/// How many refused orders a turn it tries again with other orders for the
/// same units.
const MAX_REFUSALS: usize = 4;
/// How many rounds a stack it saw near one of its cities, now out of its
/// sight, is still a threat to it.
const REMEMBERED_ROUNDS: u32 = 2;
/// How far apart, at the least, the places are its stacks go to see more of
/// the map from (total fog), and how many of the nearest it tries.
const SCOUT_SPREAD: u32 = 4;
const SCOUT_TRIES: usize = 6;
/// How many steps a turn a stack takes to see more, at the most.
const SCOUT_STEPS: u32 = 3;
/// In rounds, how far past the edge of the known land a stack that goes to
/// see more is sent (`beyond`): about a round's march.
const SCOUT_REACH: u32 = 8;
/// Late in the game (the owner, 2026-11-20: "late game should have a lot of
/// quality stacks, not just junk units"): with this many soldiers (two
/// stacks' worth, more than it fields at once), it builds the strongest it
/// can keep; and, a few a turn, it sends home its weakest to make room for
/// one at least `DISBAND_GAP` the stronger.
const LATE_SOLDIERS: usize = 2 * MAX_STACK;
const DISBAND_GAP: u32 = 3;
const MAX_DISBANDS: usize = 4;
/// A threatened city it cannot hold with those in it raises its walls a
/// level at a time, up to this (where they make its defenders 2 stronger,
/// `walls_bonus`), if its treasury has twice the price.
const WALLS_GOAL: u32 = 3;
/// How much further (in hexes) a city another of its stacks goes for may
/// be than its own choice, for a stack to go there instead.
const SHARED_GOAL: u32 = 6;
/// How many marches further a city one of its stacks stands by may be, for
/// another stack to go there instead of its own choice (`shared_target`): a
/// second stack to follow the first in. (Ondaril, 64 games a mode: sides
/// out by round 100, 59 to 44 in rounds and 67 to 56 in turns; yellow out
/// in 8 games of 64 in both, was 18 and 19.)
const SECOND_MARCHES: u32 = 2;
/// How much better (in 100) the odds must be for a commander to go into an
/// attack its stack could not make without it (`spare_leader`).
const LEADER_RISK: u32 = 15;
/// How much stronger a unit is than a full stack's weakest for the two to
/// change places (`swap_with`).
const SWAP_GAP: u32 = 2;
/// A threatened city is sent help only if all it could send makes up this
/// share of what it lacks at the least (`rescue`).
const FUTILE: f64 = 0.5;
/// With this many cities or fewer, a side holds them all to the end.
const LAST_CITIES: usize = 4;
/// Under fog of war, how near another side's city one of its own is a
/// border city (`Style::border`): about a turn's march on roads.
const FRONTIER: u32 = 15;
/// With this many times a wall's price in its treasury, it raises the walls
/// of a city in danger before it is short of defenders.
const RICH_WALLS: u32 = 10;

/// How much a unit is worth in battle under the rules in effect, against
/// one of strength 1: in lines a unit fights its duels alone, and its odds go
/// as its strength to the power the chance gives (`combat`: `k = 2 (10 -
/// chance) / 5`); in strength against strength, a stack's strengths add
/// up.
///
/// (In plain arithmetic, with no `powf`: `k` is a fifth of a whole number,
/// so `s^k` is the fifth root of `s` to that number; the same on every
/// machine, so a seed plays the same game everywhere.)
pub fn worth(strength: u32, game: &Game) -> f64 {
    let rules = game.setup().combat;
    // No more than the game's cap lets it fight with.
    let strength = rules.cap.map_or(strength, |cap| strength.min(cap));
    // k = m / 5.
    let m = 2 * u32::from(10u8.saturating_sub(rules.chance));
    let s = f64::from(strength.max(1));
    match rules.system {
        System::Lines => fifth_root(power(s, m.max(2))),
        System::Strength => s * (1.0 + f64::from(m) / 20.0),
    }
}

/// In rounds, where a stack that goes to see more of the map by way of
/// `edge` (a hex at the edge of the land its side knows, `sight`) is sent
/// (`Order::Toward`): a stack has one plan a round, made before it sees
/// anything new, so a plan to the edge would end there with most of its
/// movement unspent. It is sent on past the edge, straight out into the
/// land not seen (`SCOUT_REACH` hexes, or as far as it is not seen): it
/// goes as far as it can over the land it comes to see (`game::rounds`).
pub fn beyond(game: &Game, sight: &Sight, edge: Hex) -> Hex {
    let (rows, cols) = (game.map.rows(), game.map.cols());
    let on_map = |(row, col): (i32, i32)| Hex::on_map(row, col, rows, cols);
    let out = HexSide::ALL.into_iter().find(|side| on_map(edge.toward(*side)).is_some_and(|h| !sight.knows(h)));
    let Some(out) = out else { return edge };
    // (Only as far as the land is not seen: a hex it has seen and cannot
    // get to, the sea say, is nowhere to be sent.)
    let mut to = edge;
    for _ in 0..SCOUT_REACH {
        match on_map(to.toward(out)).filter(|h| !sight.knows(*h)) {
            Some(next) => to = next,
            None => break,
        }
    }
    to
}

/// In rounds, where a stack led by `lead` (its slowest) that goes to see
/// more by way of `edge` is sent: past the edge ([`beyond`]) if it gets to
/// the edge this round and its way past is by the edge; else to the edge
/// itself. The game sends a stack toward land not seen by the hex it knows
/// and can get to that is nearest to it as the crow flies, and refuses if
/// the stack is as near already. Three ways a stack sent past an edge never
/// got to it, round after round, while the armies of a side that held
/// eight cities of nine looked for the ninth for a hundred rounds:
///
/// - It stood as near to what lay past the edge as the edge is (across a
///   strip not seen): refused.
/// - The edge was rounds away: it went north round a lake one round,
///   toward the hex nearest to what lay past one edge, and back south the
///   next, toward the hex nearest to what lay past another. The way to an
///   edge it knows is a way it knows: each round along it is a round
///   nearer.
/// - The hex nearest to what lay past the edge was not the edge (the far
///   side of a range of mountains it cannot enter): it went there, saw
///   nothing new, and the edge was still the nearest the round after.
pub fn outward(game: &Game, sight: &Sight, lead: &Unit, edge: Hex) -> Hex {
    if game.known_range(lead, sight).cost(edge).is_none() {
        return edge;
    }
    let far = beyond(game, sight, edge);
    // Where the game would send it: as `Game::way_toward` chooses.
    let mut tireless = lead.clone();
    tireless.movement = u32::MAX / 2;
    let range = game.known_range(&tireless, sight);
    let by = range
        .reachable()
        .filter(|(hex, _)| !hostile(&game.map, lead.side(), *hex))
        .min_by_key(|(hex, cost)| (hex.distance(far), *cost, hex.row, hex.col))
        .map(|(hex, _)| hex);
    if by == Some(edge) && edge.distance(far) < lead.pos().distance(far) { far } else { edge }
}

/// `x` to the `n`th, by multiplying.
fn power(x: f64, n: u32) -> f64 {
    (0..n).fold(1.0, |p, _| p * x)
}

/// The fifth root of `x` (positive), by Newton's steps from a start above it.
fn fifth_root(x: f64) -> f64 {
    let mut r = x.max(1.0);
    for _ in 0..200 {
        let next = (4.0 * r + x / power(r, 4)) / 5.0;
        if (r - next).abs() <= 1e-12 * r {
            return next;
        }
        r = next;
    }
    r
}

/// The odds a style attacks at, and starts a wave at, under the rules in
/// effect: the more chance in battle (or with stacks that fight as one), the
/// nearer the odds of any battle are to even, and the less it waits for odds
/// it will seldom get.
pub fn daring(style: &Style, game: &Game) -> (u32, u32, u32) {
    let rules = game.setup().combat;
    let luck = u32::from(rules.chance.saturating_sub(5));
    // Played out over many games (the tournaments): with much chance it pays
    // to wait for better odds, and to keep fewer at home (walls and strength
    // do little for defenders then).
    // And a long game makes it bolder: two that wait for each other would
    // wait for ever.
    let late = game.turn().saturating_sub(40) / 4;
    let dare = (style.dare + luck * 3).saturating_sub(late).clamp(45, 90);
    let guard = style.guard * (10 - luck * 3 / 2).max(3) / 10;
    (dare, style.wear, guard)
}

/// What a city's work is worth to `style`: the unit's worth in battle, a
/// little more for its speed (and for a flyer, which no ground slows or
/// stops), for the turns and the gold it takes.
fn production_score(prod: &UnitProd, game: &Game, style: &Style) -> f64 {
    let units = game.map.units();
    let flies = units.kind_named(&prod.basename).and_then(|k| units.kind(k)).is_some_and(|k| k.travel == Travel::Air);
    let moves = f64::from(prod.movement) * if flies { FLIGHT } else { 1.0 };
    let speed = 1.0 + f64::from(style.speed) / 100.0 * moves / 10.0;
    let price = f64::from(prod.cost) + 8.0 * f64::from(prod.upkeep);
    let turns = f64::from(prod.time.max(1));
    worth(prod.strength, game) * speed / (turns * 6.0 + price * f64::from(style.thrift) / 100.0)
}

/// How much farther than its movement points say a flyer goes, to the
/// planner: rough country, rivers and the sea do not slow it.
const FLIGHT: f64 = 2.5;
/// How much more a flyer is worth to build while there is a city across the
/// water and it has fewer than a stack of them (`overseas`).
const AIR_NEED: f64 = 2.0;
/// `stack`, going for `target`, at `need` the odds it attacks at: without
/// its commander when it is enough without; with it, only at
/// `LEADER_RISK` in 100 better; else not (`None`). (Black's hero went at a
/// walled city with two skeletons at the odds the stack needed, and fell;
/// its side lost its leader for a village.)
pub(super) fn spare_leader(game: &Game, stack: Vec<UnitId>, target: Hex, need: u32) -> Option<Vec<UnitId>> {
    let odds = |ids: &[UnitId]| game.battle_forecast(ids, target).map_or(100, |f| f.odds);
    spare_leader_by(game, stack, need, &odds)
}

/// [`spare_leader`], with the odds of a stack as `odds` says (in rounds:
/// against those of the holder that could get into the city first too; the
/// commander was let go against those there only, the review, 2026-11-29).
pub(super) fn spare_leader_by(
    game: &Game,
    stack: Vec<UnitId>,
    need: u32,
    odds: &dyn Fn(&[UnitId]) -> u32,
) -> Option<Vec<UnitId>> {
    let map = &game.map;
    if !stack.iter().any(|id| map.is_commander(*id)) {
        return Some(stack);
    }
    let without: Vec<UnitId> = stack.iter().copied().filter(|id| !map.is_commander(*id)).collect();
    if !without.is_empty() && odds(&without) >= need {
        return Some(without);
    }
    (odds(&stack) >= (need + LEADER_RISK).min(100)).then_some(stack)
}

/// Of these units, as many as attack together (a hex's worth: the strongest
/// [`MAX_STACK`] and a commander), the strongest first; against a city with
/// walls, its best siege engine first of all.
fn strongest_stack(game: &Game, mut units: Vec<UnitId>, target: Hex) -> Vec<UnitId> {
    let map = &game.map;
    let walled = map.city_at(target).is_some_and(|c| c.walls > 0);
    let siege = |id: &UnitId| {
        let unit = map.units().get(*id);
        if walled { unit.and_then(|u| map.units().kind_of(u)).map_or(0, |k| k.siege) } else { 0 }
    };
    let power = |id: &UnitId| map.units().get(*id).map_or(0, |u| u.fighting_power());
    units.sort_by_key(|id| (std::cmp::Reverse(siege(id)), std::cmp::Reverse(power(id))));
    // One siege engine is enough: the others go by their strength.
    if units.first().is_some_and(|id| siege(id) > 0) {
        let rest = &mut units[1..];
        rest.sort_by_key(|id| std::cmp::Reverse(power(id)));
    }
    let (mut soldiers, mut leader) = (0, false);
    units.retain(|id| {
        if map.is_commander(*id) {
            !std::mem::replace(&mut leader, true)
        } else {
            soldiers += 1;
            soldiers <= MAX_STACK
        }
    });
    units
}

/// What the other sides' units that could strike `hex` next turn are worth
/// in battle (see [`worth`]): those that can get there with a whole turn's
/// moves, roads and all; and, with fog of war, the stacks it saw near it in
/// the last rounds that are out of its sight now (what it remembers of them:
/// how many, as strong as a unit of the map's is on the whole), if they were
/// within a turn's march.
/// A typical soldier's strength on the map (of its kinds that are no
/// commander), and a march: how far the fastest goes in a turn on open
/// ground, about.
fn soldiering(game: &Game) -> (u32, u32) {
    // (Those that walk: a fast ship or flyer made a march of the sea's.)
    let kinds: Vec<_> =
        game.map.units().kinds().iter().filter(|k| k.commander == 0 && k.travel == Travel::Land).collect();
    let typical = kinds.iter().map(|k| k.strength).sum::<u32>() / (kinds.len() as u32).max(1);
    let march = kinds.iter().map(|k| k.moves).max().unwrap_or(0) / 2;
    (typical, march.max(2))
}

/// How many marches off a fat stack menaces a city; how many units make a
/// stack fat; for how many rounds one seen is remembered.
const MENACE_MARCHES: u32 = 2;
/// How many marches off its stacks are called home from (`recall`); for
/// how many rounds after its city is no longer menaced a stack called home
/// keeps to it (a stack between two cities was nearest one, then the other,
/// and the army called home went from one to the other).
const RECALL_MARCHES: u32 = 3;
const DEFEND_ROUNDS: u32 = 2;
/// How far out, in half marches, a picket's beat goes from its city. (Two
/// marches, on ondaril under fog, 16 games: blue held 2.0 cities at round
/// 100 in rounds and 5.9 in turns, against 3.5 and 6.9.)
const PICKET_HALF_MARCHES: u32 = 3;
/// How many soldiers it has for each picket, at the least.
const PICKET_SOLDIERS: usize = 10;
/// The fewest a standing reserve holds (`Style::reserve`).
const RESERVE_LEAST: usize = 3;

/// One of its cities another side would go for next, as it guesses: the
/// city, that side's nearest city to it, what would come (a full stack of
/// that side's soldiers), and in how many marches (`Planner::foreseen`).
type Foreseen = (Hex, Hex, f64, u32);

/// How many marches off a city another side would go for is put on alert
/// (`Planner::foreseen`).
const FORESEE_MARCHES: u32 = 3;

/// A picket's beat: the city it watches for, and its patrol's waypoints.
type Beat = (Hex, Vec<Hex>);

/// The map's hexes within `r` of `centre`.
fn hexes_around(map: &crate::state::Map, centre: Hex, r: u32) -> Vec<Hex> {
    let r16 = u16::try_from(r).unwrap_or(u16::MAX);
    let (rows, cols) = (map.rows(), map.cols());
    let rows = centre.row.saturating_sub(r16 + 1)..centre.row.saturating_add(r16 + 2).min(rows);
    let cols = centre.col.saturating_sub(r16)..centre.col.saturating_add(r16 + 1).min(cols);
    rows.flat_map(|row| cols.clone().map(move |col| Hex { row, col })).filter(|h| h.distance(centre) <= r).collect()
}

/// True if the unit `id` is on patrol.
fn on_patrol(game: &Game, id: UnitId) -> bool {
    game.map.units().get(id).is_some_and(|u| u.patrol.is_some())
}
/// How many marches from another side's city its capital is a frontier one
/// (`Style::home`).
const HOME_MARCHES: u32 = 3;
const FAT: usize = 5;
const MENACE_ROUNDS: u32 = 3;

/// What the other sides' fat stacks (`FAT` units or more) within
/// `MENACE_MARCHES` marches of `hex` are worth: those it sees, or those it
/// saw in the last sighting of the last `MENACE_ROUNDS` rounds, whichever is
/// more (one stack seen round after round is one). A threat (`threat`) is
/// what could strike next turn: too late to call an army home (under fog a
/// stack is seen eight hexes off; green's eight were seen six rounds before
/// they took Azrubel, and blue's army was thirty hexes away all that time).
/// Only stacks on the march count: not a garrison in a city of its own, and
/// not one across the water (`walks`: on land it could walk to `hex` from);
/// and only for the city of its (`own`) nearest them, where they are likely
/// going (every city two marches from any stack of five kept all it held,
/// on a small map every city, and no side went out in 150 rounds).
pub(super) fn menace(
    game: &Game,
    (side, sight): (Side, &Sight),
    (hex, own): (Hex, &[Hex]),
    walks: &dyn Fn(Hex) -> bool,
) -> (f64, u32) {
    let map = &game.map;
    let (typical, march) = soldiering(game);
    let reach = MENACE_MARCHES * march;
    let hostile = |s: Side| s != side && s != Side::Grey;
    let nearest_mine = |h: Hex| own.iter().all(|o| o.distance(h) >= hex.distance(h));
    let marching = |h: Hex, of: Side| walks(h) && nearest_mine(h) && map.city_at(h).is_none_or(|c| c.side != of);
    let mut stacks: Vec<(Hex, usize, f64)> = Vec::new();
    for u in map
        .units()
        .iter()
        .filter(|u| hostile(u.side()) && map.contains(u.pos()) && u.pos().distance(hex) <= reach)
        .filter(|u| marching(u.pos(), u.side()))
    {
        let w = worth(u.fighting_power(), game);
        match stacks.iter_mut().find(|(h, ..)| *h == u.pos()) {
            Some(s) => {
                s.1 += 1;
                s.2 += w;
            }
            None => stacks.push((u.pos(), 1, w)),
        }
    }
    let fat: Vec<&(Hex, usize, f64)> = stacks.iter().filter(|(_, n, _)| *n >= FAT).collect();
    let seen: f64 = fat.iter().map(|(.., w)| w).sum();
    let ghosts: Vec<_> = sight
        .ghosts()
        .iter()
        .filter(|g| hostile(g.side) && !sight.sees(g.at) && g.count >= FAT && marching(g.at, g.side))
        .filter(|g| g.round + MENACE_ROUNDS >= game.turn() && g.at.distance(hex) <= reach)
        .collect();
    let last = ghosts.iter().map(|g| g.round).max();
    // (Its units as strong as what its cities build, about: the map's
    // typical soldier made green's elves a third weaker than they were.)
    let remembered: f64 = ghosts
        .iter()
        .filter(|g| Some(g.round) == last)
        .map(|g| g.count as f64 * worth(soldier_of(game, g.side).unwrap_or(typical), game))
        .sum();
    // (And how near the nearest of them is.)
    let nearest = fat
        .iter()
        .map(|(h, ..)| h.distance(hex))
        .chain(ghosts.iter().filter(|g| Some(g.round) == last).map(|g| g.at.distance(hex)))
        .min()
        .unwrap_or(u32::MAX);
    (seen.max(remembered), nearest)
}

/// How much stronger than the strongest garrison of nobody's it has seen a
/// stack must be to go for a city of nobody's out of its sight
/// (`likely_takes`).
const LIKELY_MARGIN: f64 = 1.5;

/// Under (normal) fog, whether the stack `ids` would likely take the city on
/// `t`, out of its sight and nobody's as far as it knows: last seen as
/// nobody's, or never seen while most of the others' cities it has seen
/// are nobody's (early in the game). Likely, if it is worth `LIKELY_MARGIN`
/// times the strongest garrison of nobody's it has seen (`neutrals`,
/// behind `t`'s walls as it saw them, or as they began). None seen, it
/// does not guess. Such a city it goes straight for, not to look first.
/// (Under fog a city it could not see might hold anyone: a stack stopped
/// two hexes short to look, a round, then took it; a small one waited for
/// the army. White, whose island has eight cities of nobody's, took them
/// in thirty-five rounds, in eighteen without fog.)
pub(super) fn likely_takes(
    game: &Game,
    (side, sight): (Side, &Sight),
    (ids, neutrals): (&[UnitId], Option<f64>),
    t: Hex,
) -> bool {
    if game.setup().fog != crate::setup::Fog::On || sight.sees(t) {
        return false;
    }
    let Some(strongest) = neutrals else { return false };
    let map = &game.map;
    let Some(city) = map.city_at(t) else { return false };
    let never = |c: &crate::state::City| !sight.sees(c.pos) && sight.held(c.pos).is_none();
    let nobodys = if never(city) {
        let others: Vec<Side> =
            map.cities().iter().filter(|c| c.side != side && !never(c)).map(|c| sight.holder(c)).collect();
        // (It has seen a city of nobody's: `neutrals`.)
        let grey = others.iter().filter(|s| **s == Side::Grey).count();
        2 * grey >= others.len()
    } else {
        sight.holder(city) == Side::Grey
    };
    if !nobodys {
        return false;
    }
    // (Behind its walls: a garrison's worth, as much again for each point
    // the walls add, as `walls_bonus` adds to each unit's strength.)
    let walls = sight.walls_seen(t).unwrap_or(city.walls);
    let (typical, _) = soldiering(game);
    let behind = strongest * worth(typical + walls_bonus(walls), game) / worth(typical, game).max(f64::MIN_POSITIVE);
    let own: f64 = ids.iter().filter_map(|id| map.units().get(*id)).map(|u| worth(u.fighting_power(), game)).sum();
    own >= LIKELY_MARGIN * behind
}

/// The strength of a typical soldier of `side`, as far as its side sees: of
/// its soldiers on the map (that walk), on the average; `None` if it sees
/// none. (Not what its cities build: the view hides that of other sides'
/// cities.)
fn soldier_of(game: &Game, side: Side) -> Option<u32> {
    let map = &game.map;
    let seen: Vec<u32> = map
        .units()
        .of_side(side)
        .filter(|u| map.contains(u.pos()) && !map.is_commander(u.id()) && map.travel(u.id()) == Travel::Land)
        .map(|u| u.power())
        .collect();
    (!seen.is_empty()).then(|| seen.iter().sum::<u32>() / seen.len() as u32)
}

pub(super) fn threat(game: &Game, side: Side, hex: Hex, sight: &Sight) -> f64 {
    threats(game, side, &[hex], sight)[0]
}

/// [`threat`] of each of `hexes`: each of the others' units' reach worked
/// out once, for all of them (once for each, it was a sixth of a game's
/// time on ondaril).
pub(super) fn threats(game: &Game, side: Side, hexes: &[Hex], sight: &Sight) -> Vec<f64> {
    let map = &game.map;
    let near: Vec<&Unit> = map
        .units()
        .iter()
        .filter(|u| u.side() != side && u.side() != Side::Grey && map.contains(u.pos()))
        .filter(|u| hexes.iter().any(|h| u.pos().distance(*h) <= u.base_move_points))
        .collect();
    let mut reach: Vec<Option<crate::state::MoveRange>> = vec![None; near.len()];
    hexes
        .iter()
        .map(|hex| {
            // (From -0.0, as `Iterator::sum` begins.)
            let mut seen = -0.0;
            for (i, u) in near.iter().enumerate() {
                if u.pos().distance(*hex) > u.base_move_points {
                    continue;
                }
                let range = reach[i].get_or_insert_with(|| {
                    let mut fresh = (*u).clone();
                    fresh.movement = fresh.base_move_points;
                    compute_range(map, &fresh)
                });
                if range.cost(*hex).is_some() {
                    seen += worth(u.fighting_power(), game);
                }
            }
            // (Added up as they always were: the same sum to the last bit.)
            remembered(game, side, *hex, sight) + seen + carried(game, side, *hex)
        })
        .collect()
}

/// Of [`threat`], the stacks it remembers near `hex`, out of its sight.
fn remembered(game: &Game, side: Side, hex: Hex, sight: &Sight) -> f64 {
    let (typical, march) = soldiering(game);
    sight
        .ghosts()
        .iter()
        .filter(|g| !sight.sees(g.at) && g.side != Side::Grey && g.side != side)
        .filter(|g| g.round + REMEMBERED_ROUNDS >= game.turn() && g.at.distance(hex) <= march.max(2))
        .map(|g| g.count as f64 * worth(typical, game))
        .sum()
}

/// What the riders of the other sides' ships are worth that could be put
/// ashore beside `hex` (or attack it from the water) next turn: a ship's
/// riders, if a turn's movement gets the ship beside it (`overseas`: the
/// planner carries armies by sea).
fn carried(game: &Game, side: Side, hex: Hex) -> f64 {
    let map = &game.map;
    let beside: Vec<Hex> = map.neighbours(hex).filter(|h| map.open_water(*h)).collect();
    if beside.is_empty() {
        return 0.0;
    }
    map.units()
        .iter()
        .filter(|u| u.side() != side && u.side() != Side::Grey && map.contains(u.pos()) && map.carries(u.id()) > 0)
        .filter(|ship| ship.pos().distance(hex) <= ship.base_move_points + 1)
        .filter(|ship| {
            let mut fresh = (*ship).clone();
            fresh.movement = fresh.base_move_points;
            let range = compute_range(map, &fresh);
            beside.iter().any(|h| *h == ship.pos() || range.cost(*h).is_some())
        })
        .map(|ship| {
            map.units_at(ship.pos())
                .iter()
                .filter(|id| map.travel(**id) == Travel::Land)
                .filter_map(|id| map.units().get(*id))
                .map(|u| worth(u.fighting_power(), game))
                .sum::<f64>()
        })
        .sum()
}

/// This turn's step of the stack `ids` toward `to`, as its side knows the
/// map: as far as the slowest (`lead`) gets on its cheapest way, where there
/// is room for them, and never into another side's units (an attack is
/// decided on its own odds): a move of those of them that can get there.
/// Worked out on what it sees, not left to the game (a way through the fog
/// that is shut shows itself as it goes).
pub(crate) fn advance(
    game: &Game,
    (side, sight): (Side, &Sight),
    (ids, lead): (&[UnitId], &Unit),
    to: Hex,
    blocked: &dyn Fn(Hex) -> bool,
) -> Option<Order> {
    let map = &game.map;
    // Room for all of them there: a stack's worth, and one commander.
    let room = |hex: Hex| {
        let there = map.units_at(hex);
        let leaders = there.iter().chain(ids).filter(|id| map.is_commander(**id)).count();
        let fits = there.len() + ids.len() - leaders <= MAX_STACK && leaders <= 1;
        !blocked(hex) && (there.iter().all(|id| ids.contains(id)) || fits)
    };
    let (step, _) = game.known_step_toward(lead, to, &room, sight)?;
    if step == lead.pos() || hostile(map, side, step) {
        return None;
    }
    let coming: Vec<UnitId> = ids
        .iter()
        .copied()
        .filter(|id| map.units().get(*id).is_some_and(|u| game.known_range(u, sight).cost(step).is_some()))
        .collect();
    (!coming.is_empty()).then_some(Order::Move { units: coming, to: step })
}

/// The side's capital (`Game::capital_city`).
fn capital(game: &Game, side: Side) -> Option<CityId> {
    game.capital_city(side)
}

impl Agent for Planner {
    fn refused(&mut self, order: &Order, _why: &str) {
        // It leaves the place be for a while; the units may do something
        // else this turn.
        let Some(round) = self.turn.map(|(round, _)| round) else { return };
        // (A swap's first half refused: no second half, given after it into
        // a full stack, refused too, and its hex, its own army's, left be.)
        self.swap = None;
        if let Order::Move { units, to } | Order::Toward { units, to } = order {
            self.blocked.push((*to, round + BLOCKED_ROUNDS));
            // A few times a turn: then they stay where they are till the next.
            self.refusals += 1;
            if self.refusals <= MAX_REFUSALS {
                self.done.retain(|id| !units.contains(id));
            }
        }
    }

    fn next_order(&mut self, game: &Game, side: Side) -> Order {
        self.note_losses(game, side);
        // (Each try marks those it gave up on done: a few at most.)
        for _ in 0..MAX_REFUSALS * 4 {
            let order = self.decide(game, side);
            let swapping = self.swap.is_some();
            let checked = self.checked(game, side, order.clone());
            // (A swap's first half the game would not take as it was: no
            // second half.)
            if swapping && checked.as_ref() != Some(&order) {
                self.swap = None;
            }
            if let Some(order) = checked {
                return order;
            }
        }
        Order::EndTurn
    }
}

impl Planner {
    /// A move it means to give, made one the game takes, or `None` (it gave
    /// up those units for the turn, and chooses again): a stack that steps
    /// off the water takes the commanders there with it (a captain who
    /// rose in a battle over the sea was left in the water, and the move
    /// refused round after round); and a stack on one hex whose units go
    /// at different prices (riders with foot, flyers with walkers), each of
    /// which could get there but not all together (`Game::go_together`),
    /// sends the most of it that can, the others choosing again. Refused,
    /// they were orders wasted, and units stuck.
    fn checked(&mut self, game: &Game, side: Side, order: Order) -> Option<Order> {
        let Order::Move { mut units, to } = order else { return Some(order) };
        let map = &game.map;
        let Some(from) = units.first().and_then(|id| map.units().get(*id)).map(|u| u.pos()) else {
            return Some(Order::Move { units, to });
        };
        let here = |id: &UnitId| map.units().get(*id).is_some_and(|u| u.pos() == from);
        if !units.iter().all(here) {
            // (From several hexes too, nobody left in the water: white's
            // stacks joining one at sea were refused, about one in three
            // games in turns.)
            if !game.stays_afloat(side, &units, to) {
                self.done.extend(units.iter().copied());
                return None;
            }
            return Some(Order::Move { units, to });
        }
        if map.open_water(from) {
            let left: Vec<UnitId> = map
                .units_at(from)
                .iter()
                .copied()
                .filter(|id| id.side == side && map.is_commander(*id) && !units.contains(id))
                .collect();
            if !left.is_empty() && !units.iter().any(|id| map.is_commander(*id)) {
                units.extend(left.into_iter().take(1));
            }
        }
        // (Nobody left in the water, and room aboard where they go: else the
        // game refuses it; they choose again.)
        if !game.stays_afloat(side, &units, to) {
            self.done.extend(units.iter().copied());
            return None;
        }
        if game.go_together(&units, to) {
            return Some(Order::Move { units, to });
        }
        // The units by the prices they go at, the most first.
        let mut by_table: Vec<(crate::state::MoveCostId, Vec<UnitId>)> = Vec::new();
        for id in &units {
            let Some(unit) = map.units().get(*id) else { continue };
            match by_table.iter_mut().find(|(t, _)| *t == unit.move_cost) {
                Some((_, ids)) => ids.push(*id),
                None => by_table.push((unit.move_cost, vec![*id])),
            }
        }
        by_table.sort_by_key(|(_, ids)| std::cmp::Reverse(ids.len()));
        let part = by_table.into_iter().map(|(_, ids)| ids).find(|ids| game.go_together(ids, to));
        // (An attack only if the part alone is enough.)
        let enough = |ids: &[UnitId]| {
            !crate::state::hostile(map, side, to)
                || game.battle_forecast(ids, to).is_some_and(|f| f.odds >= daring(&self.style, game).0)
        };
        match part.filter(|ids| enough(ids)) {
            Some(part) => {
                self.done.retain(|id| !units.contains(id) || part.contains(id));
                Some(Order::Move { units: part, to })
            }
            None => {
                self.done.extend(units.iter().copied());
                None
            }
        }
    }
}

impl Planner {
    fn decide(&mut self, game: &Game, side: Side) -> Order {
        self.memo.borrow_mut().refresh(game, side);
        if self.turn != Some((game.turn(), side)) {
            self.turn = Some((game.turn(), side));
            self.done.clear();
            self.aimed.clear();
            self.goals.clear();
            self.swap = None;
            self.refusals = 0;
            self.pilgrims.clear();
            self.recalled.clear();
            self.scouted.clear();
            self.explored.clear();
            self.disbanded = 0;
            (self.built, self.thrifty) = (Vec::new(), false);
            self.blocked.retain(|(_, until)| game.turn() <= *until);
            self.left.retain(|(_, until)| game.turn() <= *until);
            let map = &game.map;
            // (Ships lost while loading or held at sea: forgotten, the
            // review, 2026-11-29; they stayed for good.)
            self.loading.retain(|(id, _)| map.units().get(*id).is_some());
            self.held.retain(|(id, _)| map.units().get(*id).is_some());
            // Its pickets on patrol go on: no other order for them (it
            // would end the patrol).
            let mine_alive = |id: &UnitId| map.units().get(*id).is_some_and(|u| u.side() == side);
            self.pickets.retain(|(id, _)| mine_alive(id));
            self.reserve.retain(mine_alive);
            let patrolling = self.pickets.iter().map(|(id, _)| *id).filter(|id| on_patrol(game, *id));
            self.done.extend(patrolling);
            // The garrisons of nobody's it sees: the strongest, kept.
            let sight = game.sight(side);
            let seen = map.cities().iter().filter(|c| c.side == Side::Grey && sight.sees(c.pos)).map(|c| {
                map.units_at(c.pos)
                    .iter()
                    .filter_map(|id| map.units().get(*id))
                    .map(|u| worth(u.fighting_power(), game))
                    .sum::<f64>()
            });
            self.neutrals = seen.chain(self.neutrals).max_by(f64::total_cmp);
            // Where the armies gather: its commander, else its biggest stack
            // out of its cities (not its reserve, which stays home, nor a
            // picket).
            let kept = |u: &Unit| self.reserve.contains(&u.id()) || self.pickets.iter().any(|(p, _)| *p == u.id());
            let mine = || map.units().of_side(side).filter(|u| map.contains(u.pos()));
            self.hub = mine().find(|u| map.is_commander(u.id())).map(|u| u.pos()).or_else(|| {
                mine()
                    .filter(|u| map.city_at(u.pos()).is_none() && !kept(u))
                    .max_by_key(|u| (map.units_at(u.pos()).len(), u.pos().row, u.pos().col))
                    .map(|u| u.pos())
            });
        }
        // Its capital, kept (`seat`).
        self.seat(game, side);
        // (The second half of a swap, first.)
        if let Some(order) = self.swap.take() {
            return order;
        }
        if let Some(order) = crate::agents::blessing(game, side, &mut self.pilgrims) {
            return order;
        }
        let sight = game.sight(side);
        // (A city set more than `MAX_BUILDS` times in a turn: its rules go
        // round in a circle; the economy waits for the next turn.)
        let economy = if self.thrifty { None } else { self.economy(game, side, &sight) };
        if let Some(order) = economy {
            match order {
                Order::Build { city, .. } if self.built.iter().filter(|c| **c == city).count() >= MAX_BUILDS => {
                    self.thrifty = true;
                }
                Order::Build { city, .. } => {
                    self.built.push(city);
                    return order;
                }
                order => return order,
            }
        }
        let map = &game.map;
        let style = self.style;
        let (staying, short) = match self.homes(game, side, &sight) {
            Ok(homes) => homes,
            Err(order) => return order,
        };
        // Its ships, and those aboard them, first (`overseas`): the other
        // orders leave them be.
        if let Some(order) = self.ferry(game, (side, &sight), &staying) {
            return order;
        }
        // Its warships (`navy`).
        if let Some(order) = self.navy(game, (side, &sight)) {
            return order;
        }
        // A game of rounds is another game (`rounds`).
        if self.in_rounds(game) {
            return self.round(game, (side, &sight), (&staying, &short));
        }
        let free: Vec<&Unit> = map
            .units()
            .of_side(side)
            .filter(|u| map.contains(u.pos()) && u.movement > 0)
            // (Not those aboard a ship at sea: theirs is the ship's way,
            // `overseas`; taken for free, they landed and attacked one by one.)
            .filter(|u| !(map.travel(u.id()) == Travel::Land && map.open_water(u.pos())))
            .filter(|u| !self.done.contains(&u.id()) && !staying.contains(&u.id()))
            .collect();
        if free.is_empty() {
            return Order::EndTurn;
        }
        let ranges: Vec<(UnitId, std::rc::Rc<crate::state::MoveRange>)> =
            free.iter().map(|u| (u.id(), self.memo.borrow_mut().range(game, u, &sight))).collect();
        let reaches = |id: UnitId, hex: Hex| ranges.iter().any(|(u, r)| *u == id && r.cost(hex).is_some());

        // A threatened city first: free units that can get in this turn do.
        let cost = |unit: &Unit, hex: Hex| {
            ranges.iter().find(|(u, _)| *u == unit.id()).and_then(|(_, r)| r.cost(hex)).map(u64::from)
        };
        if let Some(order) = self.rescue(game, side, &free, &short, &cost) {
            return order;
        }
        // A fat stack coming: its army home (`recall`).
        if let Some(order) = self.recall(game, (side, &sight), &free) {
            return order;
        }
        // Under fog, pickets out on the ways the enemy would come, and a
        // reserve beside its capital.
        if let Some(order) = self.patrols(game, (side, &sight), &free) {
            return order;
        }
        if let Some(order) = self.standing_reserve(game, (side, &sight), (&free, &staying)) {
            return order;
        }

        // Strikes: the other sides' stacks near its cities, then the cities
        // most worth taking, then stacks in the field near its units.
        let mut targets: Vec<(Hex, u32)> = Vec::new();
        for unit in map.units().iter().filter(|u| u.side() != side && map.contains(u.pos())) {
            let near_home = map
                .cities()
                .iter()
                .any(|c| c.side == side && c.pos.distance(unit.pos()) <= unit.base_move_points / 2 + 1);
            // Near its free units, or where they can strike this turn (a
            // stack they went for, in the only way to a city, waited them
            // out five hexes off).
            let near_free = free.iter().any(|u| u.pos().distance(unit.pos()) <= 4 || reaches(u.id(), unit.pos()));
            if (near_home || near_free) && map.city_at(unit.pos()).is_none() {
                targets.push((unit.pos(), if near_home { 300 } else { 50 }));
            }
        }
        for city in map.cities().iter().filter(|c| c.side != side && sight.knows(c.pos)) {
            let value = (100 + i64::from(city.income) * 4) * self.spite(city) / 100;
            targets.push((city.pos, u32::try_from(value).unwrap_or(u32::MAX)));
        }
        targets.sort_by_key(|(h, value)| (std::cmp::Reverse(*value), h.row, h.col));
        targets.dedup_by_key(|(h, _)| *h);
        // (A city it cannot see may hold anyone: it goes to look first.)
        targets.retain(|(h, _)| sight.sees(*h) && !self.is_blocked(*h, game));
        for (target, _) in &targets {
            let able: Vec<UnitId> = free.iter().filter(|u| reaches(u.id(), *target)).map(|u| u.id()).collect();
            let more = able.len();
            let able = strongest_stack(game, able, *target);
            if able.is_empty() {
                continue;
            }
            let forecast = game.battle_forecast(&able, *target);
            let odds = forecast.map_or(100, |f| f.odds);
            let (dare, wear, _) = daring(&style, game);
            // (A wave: at a city's walls, and with half a stack or more
            // still to follow, not one more unit.)
            let waves = map.city_at(*target).is_some() && 2 * more.saturating_sub(able.len()) >= able.len();
            let siege = crate::agents::siege(game, side, *target, forecast);
            if odds >= dare || (waves && odds >= wear) || siege {
                // (A siege, to finish a side it outnumbers, goes as it is.)
                let need = if odds >= dare { dare } else { wear.min(odds) };
                let able = if siege && odds < dare { Some(able) } else { spare_leader(game, able, *target, need) };
                let Some(able) = able else { continue };
                self.done.extend(able.iter().copied());
                return Order::Move { units: able, to: *target };
            }
        }

        // What is left goes somewhere, and not where it would be beaten
        // (`wary`).
        let foes = self.spot(game, side);
        let heed = |p: &Planner, order: Order| p.wary(game, (side, &sight), &foes, order);
        // Its ships that load are sent units; its flyers go as a wing where
        // there is a city across the water (`overseas`).
        if let Some(order) = self.recruit(game, (side, &sight), &free, &staying) {
            return order;
        }
        if let Some(order) = self.fly(game, (side, &sight), &free, &heed) {
            return order;
        }
        // The rest: a stack at a time.
        let temples: Vec<Hex> = (0..map.rows())
            .flat_map(|row| (0..map.cols()).map(move |col| Hex::new(row, col)))
            .filter(|h| map.tile(*h).is_some_and(|t| t.kind == TileType::Temple))
            .collect();
        let hub = self.hub.filter(|h| !self.is_blocked(*h, game));
        // With total fog: the edge of the land it knows; and whether it knows
        // of any city to go for (if not, every stack goes to see more).
        let frontier = sight.frontier(map);
        let open = |c: &crate::state::City| !self.is_blocked(c.pos, game) && !self.is_left(c.pos, game);
        let lost =
            !frontier.is_empty() && !map.cities().iter().any(|c| c.side != side && sight.knows(c.pos) && open(c));
        // While there is land it has not seen, one unit goes on looking: its
        // fastest that is free and no commander (another when it is lost).
        if !frontier.is_empty() && !lost {
            // (Another if it is gone, or stays in a city now, or is a picket
            // or in the reserve: under total fog the picket chosen was its
            // scout, the fastest, and nobody went on looking.)
            if self.scout.is_none_or(|id| map.units().get(id).is_none() || staying.contains(&id) || self.kept(id)) {
                let fastest = free.iter().filter(|u| !map.is_commander(u.id())).max_by_key(|u| u.base_move_points);
                self.scout = fastest.map(|u| u.id());
            }
            if let Some(scout) = self.scout.and_then(|id| free.iter().copied().find(|u| u.id() == id)) {
                self.done.push(scout.id());
                if let Some(order) = self.explore(game, (side, &sight), (&[scout.id()], scout), &frontier) {
                    return order;
                }
                // (Nowhere it can get to see more: it goes back to the
                // army, not to idle there all game.)
                self.done.retain(|id| *id != scout.id());
                self.scout = None;
            }
        }
        let mut seen_hexes: Vec<Hex> = Vec::new();
        // The smallest stacks first: they join the bigger, which wait for
        // them the turn they come (`join_mates`).
        let mut by_size: Vec<&Unit> = free.clone();
        let size = |h: Hex| free.iter().filter(|u| u.pos() == h && !self.done.contains(&u.id())).count();
        by_size.sort_by_key(|u| size(u.pos()));
        for unit in by_size {
            let here = unit.pos();
            if seen_hexes.contains(&here) {
                continue;
            }
            seen_hexes.push(here);
            // (Not those of its wing or its ships, done with above.)
            let stack: Vec<&Unit> =
                free.iter().copied().filter(|u| u.pos() == here && !self.done.contains(&u.id())).collect();
            if stack.is_empty() {
                continue;
            }
            let ids: Vec<UnitId> = stack.iter().map(|u| u.id()).collect();
            // (Those of its side that came to it this turn, to go on with it:
            // it waits for them, and they go on as one the next.)
            // (Those that came: that moved this turn. A ship in its port,
            // done with by the ships' orders, made white's army wait for it
            // in Alqarin all game.)
            let came = |id: &UnitId| map.units().get(*id).is_some_and(|u| u.movement < u.base_move_points);
            let joined = map.units_at(here).iter().any(|id| {
                id.side == side
                    && self.done.contains(id)
                    && !staying.contains(id)
                    && !self.pilgrims.contains(id)
                    && came(id)
            });
            self.done.extend(ids.iter().copied());
            let all_reach = |hex: Hex| ids.iter().all(|id| reaches(*id, hex));
            // A temple this turn that has not blessed some of them: they go,
            // and seek its blessing.
            let room = |t: Hex| {
                let there = map.units_at(t);
                there.iter().filter_map(|id| map.units().get(*id)).all(|u| u.side() == side)
                    && there.len() + ids.len() <= MAX_STACK
            };
            if let Some(temple) = temples.iter().copied().find(|t| {
                let unblessed = stack.iter().filter(|u| !u.blessed_at(*t)).count();
                *t != here
                    && unblessed > 0
                    && 2 * unblessed >= stack.len()
                    && all_reach(*t)
                    && room(*t)
                    && !self.is_blocked(*t, game)
            }) {
                match heed(self, Order::Move { units: ids.clone(), to: temple }) {
                    Some(Order::Move { units, to }) if to == temple => {
                        self.pilgrims.extend(units.iter().copied());
                        return Order::Move { units, to };
                    }
                    Some(order) => return order,
                    None => continue,
                }
            }
            let lead = stack.iter().copied().min_by_key(|u| u.movement).unwrap_or(unit);
            // Few, across the water: they hold (`overseas`).
            match self.hold_across(game, (side, &sight), &ids, lead) {
                Some(Some(order)) => return order,
                Some(None) => continue,
                None => {}
            }
            if lost {
                match self.explore(game, (side, &sight), (&ids, lead), &frontier) {
                    Some(order) => return order,
                    None => continue,
                }
            }
            // A small stack joins the army first, if the army is near; the
            // army's own, while small, waits for them. (Not for a city of
            // nobody's it sees and is likely to take as it is, empty or held
            // by a few: that, it goes and takes; every neutral city has a
            // garrison, and the armies waited while others took them.)
            // (Its target, worked out when it is needed: for a small stack,
            // to know whether it waits; else once it marches. Worked out for
            // every stack, it was a third and more of the planner's time,
            // for stacks that then joined another, or waited.)
            let early = if ids.len() < style.muster {
                let target = self.objective(game, (side, &sight), here, lead, ids.len());
                Some(self.shared_target(game, &sight, (here, lead), target))
            } else {
                None
            };
            let target = early.flatten();
            let takes = |t: Hex| {
                map.city_at(t).is_some_and(|c| c.side == Side::Grey)
                    && (map.units_at(t).is_empty()
                        || game.battle_forecast(&ids, t).is_some_and(|f| f.odds >= daring(&style, game).0))
            };
            let neutrals = self.neutrals;
            let likely = |t: Hex| likely_takes(game, (side, &sight), (&ids, neutrals), t);
            let small = ids.len() < style.muster && !target.is_some_and(|t| (sight.sees(t) && takes(t)) || likely(t));
            if let Some(order) = self.shelter(game, (side, &sight), &foes, (&ids, lead)) {
                return order;
            }
            if small && hub == Some(here) {
                continue;
            }
            if let Some(hub) = hub.filter(|h| *h != here && small && h.distance(here) <= 12) {
                let room = wary::room(game, side, &ids, hub);
                let blocked = |h: Hex| self.is_blocked(h, game);
                if let Some(order) = room
                    .then(|| advance(game, (side, &sight), (&ids, lead), hub, &blocked))
                    .flatten()
                    .and_then(|o| heed(self, o))
                {
                    return order;
                }
            }
            // Not full: it joins a bigger stack it can get to; one that was
            // joined waits for them.
            if let Some(order) = self.join_mates(game, (side, &sight), &foes, (&ids, here), (&all_reach, &staying)) {
                if let Order::Move { units, .. } = &order {
                    self.done.retain(|id| !ids.contains(id) || units.contains(id));
                }
                return order;
            }
            if let Some(order) = self.swap_with(game, (&ids, here), (&all_reach, &staying), &reaches) {
                self.done.retain(|id| !ids.contains(id));
                return order;
            }
            if joined {
                continue;
            }
            // Too few to go alone: in one of its cities, they wait for more.
            if small && map.city_at(here).is_some_and(|c| c.side == side) {
                continue;
            }
            let target = match early {
                Some(target) => target,
                None => {
                    let target = self.objective(game, (side, &sight), here, lead, ids.len());
                    self.shared_target(game, &sight, (here, lead), target)
                }
            };
            let Some(target) = target else {
                // Nothing it knows of to go for: it goes to see more.
                match self.explore(game, (side, &sight), (&ids, lead), &frontier) {
                    Some(order) => return order,
                    None => continue,
                }
            };
            // A city it cannot see: near enough, it goes where it can see
            // it (no nearer), to know what holds it; one of nobody's it would
            // likely take, it goes for (`likely_takes`).
            if !sight.sees(target) && likely(target) {
                if all_reach(target) {
                    match heed(self, Order::Move { units: ids, to: target }) {
                        Some(order) => return order,
                        None => continue,
                    }
                }
            } else if !sight.sees(target) {
                let look = (0..map.rows())
                    .flat_map(|row| (0..map.cols()).map(move |col| Hex::new(row, col)))
                    .filter(|h| *h != target && h.distance(target) <= game.sight_of(&ids))
                    .filter(|h| {
                        all_reach(*h)
                            && map
                                .units_at(*h)
                                .iter()
                                .all(|id| ids.contains(id) || map.units().get(*id).is_some_and(|u| u.side() == side))
                    })
                    .filter(|h| map.units_at(*h).len() + ids.len() <= MAX_STACK && !self.is_blocked(*h, game))
                    .min_by_key(|h| (h.distance(here), h.row, h.col));
                if let Some(look) = look {
                    match heed(self, Order::Move { units: ids, to: look }) {
                        Some(order) => return order,
                        None => continue,
                    }
                }
                if all_reach(target) {
                    continue;
                }
                match advance(game, (side, &sight), (&ids, lead), target, &|h| self.is_blocked(h, game))
                    .and_then(|o| heed(self, o))
                {
                    Some(order) => return order,
                    None => continue,
                }
            }
            // Near enough to strike, but not strong enough: it waits there for
            // more, out of the way. (Not for ever: `stalled`.)
            if all_reach(target) {
                self.stalled(game, target);
                continue;
            }
            if let Some(order) = advance(game, (side, &sight), (&ids, lead), target, &|h| self.is_blocked(h, game))
                .and_then(|o| heed(self, o))
            {
                return order;
            }
            // (Kept from it by what it fears on the way.)
            self.stalled(game, target);
        }
        Order::EndTurn
    }

    /// A stack that is not full joins a bigger one of its side it can get
    /// to this turn (of two as big, the one on the hex first in the map's
    /// order), where there is room for them together and they could stand:
    /// stacks went each for its own target, and a person who massed beat
    /// them one at a time. The smaller stacks are ordered first, and the one
    /// they come to waits for them that turn (in rounds, those sent to it
    /// this round); the next they go on as one. `staying`: who keeps the
    /// cities, and does not count.
    fn join_mates(
        &self,
        game: &Game,
        (side, sight): (Side, &Sight),
        foes: &[wary::Foe],
        (ids, here): (&[UnitId], Hex),
        (reach, staying): (&dyn Fn(Hex) -> bool, &[UnitId]),
    ) -> Option<Order> {
        let map = &game.map;
        let soldiers = |units: &[UnitId]| units.iter().filter(|id| !map.is_commander(**id)).count();
        let size = soldiers(ids);
        // (Not at sea, nor with ships: those are the ferries' (`overseas`).)
        let afloat = map.open_water(here) || ids.iter().any(|id| map.travel(*id) == Travel::Sea);
        if !self.style.masses || size == 0 || size >= MAX_STACK || afloat {
            return None;
        }
        let rounds = self.in_rounds(game);
        let mut hexes: Vec<Hex> =
            map.units().of_side(side).filter(|u| map.contains(u.pos()) && u.pos() != here).map(|u| u.pos()).collect();
        hexes.sort_by_key(|h| (h.row, h.col));
        hexes.dedup();
        let mate = hexes
            .into_iter()
            .filter_map(|h| {
                let there: Vec<UnitId> = map.units_at(h).to_vec();
                // (Not its picket, out to see, nor its reserve, which stays
                // home: no army to join.)
                let kept = |id: &UnitId| self.reserve.contains(id) || self.pickets.iter().any(|(p, _)| p == id);
                if there.iter().any(kept) {
                    return None;
                }
                let mates: Vec<UnitId> = there.iter().copied().filter(|id| !staying.contains(id)).collect();
                let count = soldiers(&mates);
                // (In rounds: not a stack that has gone somewhere else this
                // round; those already sent to it count.)
                let leaves = there
                    .iter()
                    .filter_map(|id| map.units().get(*id))
                    .any(|u| u.planned && u.route.last().is_some_and(|end| *end != h));
                let bigger = count > size || (count == size && (h.row, h.col) < (here.row, here.col));
                // (The cheap tests first: the search together, and who is on
                // the way there, for every hex it had units on, were a tenth
                // of its time.)
                if !(count > 0 && bigger && !leaves && !map.open_water(h) && !self.is_blocked(h, game)) {
                    return None;
                }
                let coming = if rounds { game.joining(side, h) } else { Vec::new() };
                // (All of them, or the strongest of them that fit: a stack
                // made whole with its best.)
                let room = MAX_STACK.saturating_sub(soldiers(&mates) + soldiers(&coming));
                let led = there.iter().chain(&coming).any(|id| map.is_commander(*id));
                let mut going: Vec<&Unit> = ids.iter().filter_map(|id| map.units().get(*id)).collect();
                going.sort_by_key(|u| std::cmp::Reverse(u.fighting_power()));
                let mut sent: Vec<UnitId> =
                    going.iter().filter(|u| !map.is_commander(u.id())).take(room).map(|u| u.id()).collect();
                if !led {
                    sent.extend(going.iter().filter(|u| map.is_commander(u.id())).take(1).map(|u| u.id()));
                }
                let mut all = sent.clone();
                all.extend(coming.iter().copied());
                let fits = room > 0
                    && soldiers(&sent) > 0
                    && reach(h)
                    && wary::room(game, side, &all, h)
                    && game.go_together(&sent, h);
                fits.then_some((count, h, sent))
            })
            .max_by_key(|(count, h, _)| {
                (*count, std::cmp::Reverse(h.distance(here)), std::cmp::Reverse((h.row, h.col)))
            });
        let (_, to, sent) = mate?;
        let order = Order::Move { units: sent, to };
        self.wary(game, (side, sight), foes, order.clone()).filter(|o| *o == order)
    }

    /// In turns, a stack that cannot join a full one of its side it can get
    /// to swaps with it: its strongest goes into the full stack, and that
    /// stack's weakest comes out to it, when the one is `SWAP_GAP` the
    /// stronger (the owner, 2026-11-27: "adding the 4 vs those 4 to a stack
    /// will be much better"). The weakest goes first; the other is its
    /// next order.
    fn swap_with(
        &mut self,
        game: &Game,
        (ids, here): (&[UnitId], Hex),
        (reach, staying): (&dyn Fn(Hex) -> bool, &[UnitId]),
        ranges: &dyn Fn(UnitId, Hex) -> bool,
    ) -> Option<Order> {
        let map = &game.map;
        let room_here = map.units_at(here).iter().filter(|id| !map.is_commander(**id)).count() < MAX_STACK;
        if self.in_rounds(game) || !self.style.masses || map.open_water(here) || !room_here {
            return None;
        }
        let soldier = |id: &UnitId| !map.is_commander(*id) && map.travel(*id) == Travel::Land;
        let power = |id: &UnitId| map.units().get(*id).map_or(0, |u| u.fighting_power());
        let best = ids.iter().copied().filter(soldier).max_by_key(|id| (power(id), std::cmp::Reverse(id.index)))?;
        let mut hexes: Vec<Hex> = map.units().of_side(map.units().get(best)?.side()).map(|u| u.pos()).collect();
        hexes.sort_by_key(|h| (h.distance(here), h.row, h.col));
        hexes.dedup();
        for h in hexes.into_iter().filter(|h| *h != here && reach(*h) && !map.open_water(*h)) {
            let there: Vec<UnitId> = map.units_at(h).iter().copied().filter(|id| !staying.contains(id)).collect();
            if there.iter().filter(|id| !map.is_commander(**id)).count() < MAX_STACK {
                continue;
            }
            let Some(weakest) = there.iter().copied().filter(soldier).min_by_key(|id| (power(id), id.index)) else {
                continue;
            };
            if power(&weakest) + SWAP_GAP > power(&best) || !ranges(weakest, here) {
                continue;
            }
            self.done.push(weakest);
            self.swap = Some(Order::Move { units: vec![best], to: h });
            return Some(Order::Move { units: vec![weakest], to: here });
        }
        None
    }

    /// The city a stack on `here` goes for, of `target` (its own choice) and
    /// those its other stacks went for this turn: one of theirs, if it is
    /// no more than `SHARED_GOAL` hexes further and it has a way there, so
    /// that they come to it together (each went for its own, and was beaten
    /// alone); or one a stack of its stands by, too weak to attack it, no
    /// more than `SECOND_MARCHES` marches further. Noted for those after it.
    fn shared_target(
        &mut self,
        game: &Game,
        sight: &Sight,
        (here, lead): (Hex, &Unit),
        target: Option<Hex>,
    ) -> Option<Hex> {
        let own = target?;
        if !self.style.masses {
            return Some(own);
        }
        let map = &game.map;
        let room = |hex: Hex| map.has_room(hex, lead.id());
        // (And a city one of its stacks stands by, too weak to attack it, if
        // it is no more than `SECOND_MARCHES` marches further: a second stack
        // to follow the first in, the owner's "waiting for a second stack".
        // Not one it cannot see: under total fog, stacks drawn to cities
        // they could not weigh took an eighth fewer.)
        let (_, march) = soldiering(game);
        let shared = self
            .goals
            .iter()
            .map(|g| (*g, SHARED_GOAL))
            .chain(self.standing_by().filter(|h| sight.sees(*h)).map(|h| (h, SECOND_MARCHES * march)))
            .filter(|(g, further)| *g != own && g.distance(here) <= own.distance(here) + further)
            .map(|(g, _)| g)
            .filter(|g| map.city_at(*g).is_some_and(|c| c.side != lead.side()))
            .filter(|g| !self.is_blocked(*g, game) && !self.is_left(*g, game))
            .min_by_key(|g| (g.distance(here), g.row, g.col))
            .filter(|g| game.known_step_toward(lead, *g, &room, sight).is_some());
        let goal = shared.unwrap_or(own);
        if !self.goals.contains(&goal) {
            self.goals.push(goal);
        }
        Some(goal)
    }

    /// A stack of commanders alone in the field, where another side's stack
    /// that could come to it would beat it: it goes to the nearest of its
    /// cities it can get to this turn with room for it, or toward the
    /// nearest. (Its army gathers on it; it waited there for them, alone,
    /// and fell: on ondaril eight a game.)
    fn shelter(
        &self,
        game: &Game,
        (side, sight): (Side, &Sight),
        foes: &[wary::Foe],
        (ids, lead): (&[UnitId], &Unit),
    ) -> Option<Order> {
        let map = &game.map;
        let here = lead.pos();
        if !ids.iter().all(|id| map.is_commander(*id))
            || map.city_at(here).is_some_and(|c| c.side == side)
            || self.safe_at(game, foes, ids, here)
        {
            return None;
        }
        let range = game.known_range(lead, sight);
        let mut cities: Vec<Hex> = map
            .cities()
            .iter()
            .filter(|c| c.side == side && wary::room(game, side, ids, c.pos) && !self.is_blocked(c.pos, game))
            .map(|c| c.pos)
            .collect();
        cities.sort_by_key(|h| (range.cost(*h).is_none(), h.distance(here), h.row, h.col));
        let to = *cities.first()?;
        if range.cost(to).is_some() {
            return Some(Order::Move { units: ids.to_vec(), to });
        }
        let blocked = |h: Hex| self.is_blocked(h, game);
        advance(game, (side, sight), (ids, lead), to, &blocked)
    }

    /// In the opening (`Style::opening`), its capital at work on the
    /// quickest of its units to build (the cheapest of those, that it can
    /// keep), until it holds `Style::founding` of its own besides its
    /// commanders, counting the one it is building. Not when it builds one
    /// already, nor a commander; one begun on something else is changed only
    /// if nothing of it is done yet.
    fn opening_garrison(&self, game: &Game, side: Side, spare: i64) -> Option<Order> {
        if game.turn() > self.style.opening {
            return None;
        }
        let map = &game.map;
        let units = map.units();
        let city = map.cities().get(self.seat?)?;
        let held = map.units_at(city.pos).iter().filter(|id| id.side == side && !map.is_commander(**id)).count();
        let leads =
            |p: &UnitProd| units.kind_named(&p.basename).and_then(|k| units.kind(k)).is_some_and(|k| k.commander > 0);
        let land = |p: &UnitProd| {
            units.kind_named(&p.basename).and_then(|k| units.kind(k)).is_some_and(|k| k.travel == Travel::Land)
        };
        let quick = city
            .units
            .iter()
            .enumerate()
            .filter(|(_, p)| !leads(p) && land(p) && i64::from(p.upkeep) <= spare.max(0))
            .min_by_key(|(_, p)| (p.time, p.cost, p.upkeep))?;
        let building = city.production();
        let counted = held + usize::from(building.is_some_and(|p| !leads(p) && land(p)));
        if counted >= self.style.founding && building.is_some() {
            return None;
        }
        if held >= self.style.founding {
            return None;
        }
        match building {
            Some(p) if p.time <= quick.1.time || leads(p) => None,
            Some(_) if city.progress > 0 => None,
            _ => Some(Order::Build { city: city.id, what: Some(quick.0) }),
        }
    }

    /// A threatened city (`short`, with what it lacks) is sent the free
    /// units that can get in this turn (`arrive`: when, or `None`), the
    /// first there first, as many as it lacks and room is left for (those
    /// sent before in a round count as there), at least one: not every
    /// unit in reach, which left the field to the enemy and, in rounds,
    /// came in one after the other to a city the enemy was in first.
    fn rescue(
        &mut self,
        game: &Game,
        side: Side,
        free: &[&Unit],
        short: &[Short],
        arrive: &dyn Fn(&Unit, Hex) -> Option<u64>,
    ) -> Option<Order> {
        let map = &game.map;
        for (city, missing, threatened) in short.iter().filter(|(c, ..)| !self.is_blocked(*c, game)) {
            let walls = map.city_at(*city).map_or(0, |c| c.walls);
            let soldiers = |hex: Hex| {
                let there = map.units_at(hex).iter().filter(|id| !map.is_commander(**id)).count();
                there + game.joining(side, hex).len()
            };
            let room = MAX_STACK.saturating_sub(soldiers(*city));
            let mut able: Vec<(u64, &Unit)> = free
                .iter()
                .filter(|u| u.pos() != *city && !map.is_commander(u.id()))
                .filter_map(|u| arrive(u, *city).map(|at| (at, *u)))
                .collect();
            // (Not into a city it could not hold with all it could send: a
            // fat stack would only kill them there, one stack after another.
            // Its garrison and walls make it bleed; the rest stay to fight
            // another day.)
            let mut best: Vec<f64> =
                able.iter().map(|(_, u)| worth(u.fighting_power() + walls_bonus(walls), game)).collect();
            best.sort_by(|a, b| b.total_cmp(a));
            let could: f64 = best.iter().take(room).sum();
            // (Its capital, and its last few cities, it holds to the end.)
            let held = map.cities().iter().filter(|c| c.side == side).count();
            let home = map.city_at(*city).is_some_and(|c| Some(c.id) == self.seat) || held <= LAST_CITIES;
            if *threatened > 0.0 && could < *threatened * FUTILE && !home {
                continue;
            }
            able.sort_by_key(|(at, u)| (*at, std::cmp::Reverse(u.fighting_power()), u.id().index));
            let mut coming = Vec::new();
            let mut sent = 0.0;
            for (_, unit) in able {
                if coming.len() >= room || (!coming.is_empty() && sent >= *missing) {
                    break;
                }
                sent += worth(unit.fighting_power() + walls_bonus(walls), game);
                coming.push(unit.id());
            }
            if coming.is_empty() {
                continue;
            }
            // (A commander they would leave alone comes too, if it can.)
            let from: Vec<Hex> = coming.iter().filter_map(|id| map.units().get(*id)).map(|u| u.pos()).collect();
            let left = free.iter().find(|u| {
                map.is_commander(u.id())
                    && from.contains(&u.pos())
                    && map.units_at(u.pos()).iter().all(|id| *id == u.id() || coming.contains(id) || id.side != side)
                    && arrive(u, *city).is_some()
            });
            if let Some(leader) = left {
                let mut with = coming.clone();
                with.push(leader.id());
                if wary::room(game, side, &with, *city) {
                    coming = with;
                }
            }
            self.done.extend(coming.iter().copied());
            return Some(Order::Move { units: coming, to: *city });
        }
        None
    }

    /// Its field army home to a city a fat stack menaces (`menace`, the
    /// owner, 2026-11-28: "we need the AI to put up a reasonable defence"):
    /// of what the city lacks, what of its own is near it (a march) counts,
    /// and what it sent before; for the rest its nearest free stacks within
    /// `RECALL_MARCHES` marches come, whole, into the city while it has
    /// room, else to stand by it. Those sent keep to the city while it is
    /// menaced (sent to one city, then another, they went to none). A city
    /// all of them would not save is left to its walls (`FUTILE`), but for
    /// its capital and its last few. The capital first, then the city the
    /// nearest stack menaces. One order, or none. (Blue's six full stacks
    /// were thirty hexes off for the six rounds green's eight came on, and
    /// Azrubel fell to them with four in it.)
    pub(super) fn recall(&mut self, game: &Game, (side, sight): (Side, &Sight), free: &[&Unit]) -> Option<Order> {
        if !self.style.recall {
            return None;
        }
        let map = &game.map;
        let menaced: Vec<Hex> = self.menaced.iter().map(|(h, ..)| *h).collect();
        let turn = game.turn();
        for (_, city, last) in &mut self.defending {
            if menaced.contains(city) {
                *last = turn;
            }
        }
        self.defending.retain(|(id, city, last)| {
            map.units().get(*id).is_some()
                && map.city_at(*city).is_some_and(|c| c.side == side)
                && *last + DEFEND_ROUNDS >= turn
        });
        if self.menaced.is_empty() && self.defending.is_empty() {
            return None;
        }
        let (_, march) = soldiering(game);
        let reach = RECALL_MARCHES * march;
        let capital = self.seat.and_then(|id| map.cities().get(id)).map(|c| c.pos);
        let held = map.cities().iter().filter(|c| c.side == side).count();
        let soldier = |u: &Unit| map.travel(u.id()) == Travel::Land && !map.is_commander(u.id());
        let value = |u: &Unit| worth(u.fighting_power(), game);
        let (left_be, turn) = (self.blocked.clone(), game.turn());
        let blocked = move |h: Hex| left_be.iter().any(|(b, until)| *b == h && turn <= *until);
        // Where a stack goes for `city`: in, while it has room; else beside
        // it, the nearest (none: it is there).
        let post = |ids: &[UnitId], here: Hex, city: Hex| -> Option<Hex> {
            if wary::room(game, side, ids, city) {
                return Some(city);
            }
            map.neighbours(city)
                .filter(|h| *h == here || wary::room(game, side, ids, *h))
                .min_by_key(|h| (h.distance(here), h.row, h.col))
                .filter(|by| *by != here)
        };
        // Those sent before go on (at the pace of the slowest of them).
        for (id, city, _) in self.defending.clone() {
            let Some(unit) = free.iter().copied().find(|u| u.id() == id && !self.done.contains(&id)) else {
                continue;
            };
            let here = unit.pos();
            let stack: Vec<&Unit> = free
                .iter()
                .copied()
                .filter(|u| u.pos() == here && !self.done.contains(&u.id()))
                .filter(|u| self.defending.iter().any(|(other, c, _)| *other == u.id() && *c == city))
                .collect();
            let ids: Vec<UnitId> = stack.iter().map(|u| u.id()).collect();
            self.done.extend(ids.iter().copied());
            if here == city {
                continue;
            }
            let lead = stack.iter().copied().min_by_key(|u| u.movement).unwrap_or(unit);
            let Some(to) = post(&ids, here, city) else { continue };
            if let Some(order) = advance(game, (side, sight), (&ids, lead), to, &blocked) {
                return Some(order);
            }
        }
        let mut order: Vec<(Hex, f64, u32)> = self.menaced.clone();
        order.sort_by_key(|(h, _, nearest)| (Some(*h) != capital, *nearest, h.row, h.col));
        for (city, lacks, _) in order {
            if self.is_blocked(city, game) {
                continue;
            }
            // (Those near it too, sent like the others: counted as there
            // and left free, they went on for their city, and the one
            // menaced fell.)
            let sent: f64 = self
                .defending
                .iter()
                .filter(|(_, c, _)| *c == city)
                .filter_map(|(id, ..)| map.units().get(*id))
                .filter(|u| u.pos() != city)
                .map(value)
                .sum();
            // Its free stacks within reach, nearest first.
            let mut hexes: Vec<Hex> = free
                .iter()
                .filter(|u| soldier(u) && !self.done.contains(&u.id()))
                .filter(|u| u.pos() != city && u.pos().distance(city) <= reach)
                .map(|u| u.pos())
                .collect();
            hexes.sort_by_key(|h| (h.distance(city), h.row, h.col));
            hexes.dedup();
            let could: f64 = free
                .iter()
                .filter(|u| soldier(u) && !self.done.contains(&u.id()))
                .filter(|u| u.pos() != city && u.pos().distance(city) <= reach)
                .map(|u| value(u))
                .sum();
            let home = Some(city) == capital || held <= LAST_CITIES;
            if sent + could < lacks * FUTILE && !home {
                continue;
            }
            let mut wanted = lacks - sent;
            for here in hexes {
                if wanted <= 0.0 {
                    break;
                }
                let stack: Vec<&Unit> =
                    free.iter().copied().filter(|u| u.pos() == here && !self.done.contains(&u.id())).collect();
                let ids: Vec<UnitId> = stack.iter().map(|u| u.id()).collect();
                let Some(lead) = stack.iter().copied().filter(|u| soldier(u)).min_by_key(|u| u.movement) else {
                    continue;
                };
                wanted -= stack.iter().filter(|u| soldier(u)).map(|u| value(u)).sum::<f64>();
                self.done.extend(ids.iter().copied());
                self.defending.extend(ids.iter().map(|id| (*id, city, turn)));
                let Some(to) = post(&ids, here, city) else { continue };
                if let Some(order) = advance(game, (side, sight), (&ids, lead), to, &blocked) {
                    return Some(order);
                }
            }
        }
        None
    }

    /// Under fog (not total), its cities the other sides would go for next, as it
    /// guesses (the owner, 2026-11-28: "it does know where cities are and
    /// it does have a heuristic to determine what is attractive to another
    /// player holding those cities"): for each side whose cities it knows
    /// on its land, the city not that side's it would most want, as this
    /// planner weighs a city across (what it is worth, for the way to it
    /// from that side's nearest city: `overseas`; past the opening, the
    /// cities it has never seen counted as one side's), within `FORESEE_MARCHES`
    /// marches of one; if that one is its own, and any of its own as good
    /// as nine tenths of it, with a full stack of that side's soldiers
    /// coming, as far as it has seen them, and how many marches off.
    /// Worked out once a turn.
    pub(super) fn foreseen(&mut self, game: &Game, side: Side, sight: &Sight) -> Vec<Foreseen> {
        if let Some((when, f)) = &self.foreseen {
            if *when == (game.turn(), side) {
                return f.clone();
            }
        }
        let land = self.across(game, side, sight);
        let map = &game.map;
        let (typical, march) = soldiering(game);
        let reach = FORESEE_MARCHES * march;
        // (Past the opening, the cities it has never seen count as one
        // side's: anyone's, for all it knows; the owner: "assume it was
        // hostile without seeing it". Seen ones only, blue had seen few of
        // green's. Later, to give the cities of nobody's time to fall, did
        // worse: on ondaril, 16 games, blue held 6.8 cities at round 100 in
        // rounds and 5.7 in turns counting them from the opening's end, 4.3
        // and 5.1 ten rounds after, 4.2 and 2.9 thirty after, 4.8 and 3.4
        // not at all.)
        let late = game.turn() > self.style.opening;
        let never = |c: &crate::state::City| !sight.sees(c.pos) && sight.held(c.pos).is_none();
        let whose = |c: &crate::state::City| if late && never(c) { None } else { Some(sight.holder(c)) };
        let mut sides: Vec<Option<Side>> =
            map.cities().iter().map(whose).filter(|s| s.is_none_or(|s| s != side && s != Side::Grey)).collect();
        sides.sort_by_key(|s| s.map(|s| s.index()));
        sides.dedup();
        let mut found: Vec<Foreseen> = Vec::new();
        for other in sides {
            let theirs: Vec<Hex> = map
                .cities()
                .iter()
                .filter(|c| sight.knows(c.pos) && whose(c) == other && land.piece(c.pos) != 0)
                .map(|c| c.pos)
                .collect();
            // What each city not its is worth to it, and from where.
            let wanted: Vec<(f64, Hex, Hex, u32)> = map
                .cities()
                .iter()
                .filter(|c| whose(c) != other && land.piece(c.pos) != 0)
                .filter_map(|c| {
                    let from = theirs
                        .iter()
                        .copied()
                        .filter(|t| land.piece(*t) == land.piece(c.pos))
                        .min_by_key(|t| (t.distance(c.pos), t.row, t.col))?;
                    let d = from.distance(c.pos);
                    (d <= reach).then(|| (f64::from(100 + c.income * 4) / (1.0 + f64::from(d) / 8.0), c.pos, from, d))
                })
                .collect();
            let Some(best) = wanted.iter().map(|(v, ..)| *v).max_by(f64::total_cmp) else { continue };
            let top = wanted.iter().filter(|(v, ..)| *v >= best).min_by_key(|(_, h, ..)| (h.row, h.col));
            if top.is_none_or(|(_, h, ..)| map.city_at(*h).is_none_or(|c| c.side != side)) {
                continue;
            }
            let soldier = other.and_then(|other| soldier_of(game, other)).unwrap_or(typical);
            let stack = MAX_STACK as f64 * worth(soldier, game);
            for (v, city, from, d) in wanted {
                if v >= best * 0.9 && map.city_at(city).is_some_and(|c| c.side == side) {
                    found.push((city, from, stack, d.div_ceil(march)));
                }
            }
        }
        found.sort_by_key(|(h, _, _, m)| (*m, h.row, h.col));
        self.foreseen = Some(((game.turn(), side), found.clone()));
        found
    }

    /// Under fog, its cities facing another side: each with the nearest
    /// city of another side on its land, as far as it knows, within
    /// `HOME_MARCHES` marches and a march of it. Its capital first, then
    /// the nearest the enemy.
    fn fronts(&mut self, game: &Game, side: Side, sight: &Sight) -> Vec<(Hex, Hex)> {
        let map = &game.map;
        let (_, march) = soldiering(game);
        let land = self.across(game, side, sight);
        let capital = self.seat.and_then(|id| map.cities().get(id)).map(|c| c.pos);
        let foes: Vec<Hex> = map
            .cities()
            .iter()
            .filter(|c| {
                let holder = sight.holder(c);
                holder != side && holder != Side::Grey && sight.knows(c.pos) && land.piece(c.pos) != 0
            })
            .map(|c| c.pos)
            .collect();
        let mut fronts: Vec<(Hex, Hex)> = map
            .cities()
            .iter()
            .filter(|c| c.side == side && land.piece(c.pos) != 0)
            .filter_map(|c| {
                foes.iter()
                    .copied()
                    .filter(|f| land.piece(*f) == land.piece(c.pos))
                    .min_by_key(|f| (f.distance(c.pos), f.row, f.col))
                    .filter(|f| f.distance(c.pos) <= (HOME_MARCHES + 1) * march)
                    .map(|f| (c.pos, f))
            })
            .collect();
        fronts.sort_by_key(|(c, f)| (Some(*c) != capital, c.distance(*f), c.row, c.col));
        fronts
    }

    /// Under fog, its cities facing another side (`fronts`, its capital
    /// first, as many as `Style::pickets`) keep a picket each on patrol
    /// (`Order::Patrol`, never attacking; the owner, 2026-11-28: "utilize
    /// the patrol feature to get better coverage"): its fastest soldier
    /// near the city, back and forth across the way the enemy would come,
    /// a march and a half out (not past halfway to the enemy's city), half
    /// a march either side of the way (the owner: "further out than the
    /// roads allow"), off the road
    /// as well as on it, where it sees what comes before it strikes. (A fat
    /// stack was seen a march off, the round before it took Azrubel: too
    /// late for `recall`.) A city whose beat another's covers (within a
    /// march of it) needs none. Its pickets are left to their patrol; one
    /// whose city faces nobody now is free again. One order, or none.
    pub(super) fn patrols(&mut self, game: &Game, (side, sight): (Side, &Sight), free: &[&Unit]) -> Option<Order> {
        let on = self.style.pickets > 0 && game.setup().fog.on() && game.turn() > self.style.opening;
        let fronts = if on { self.fronts(game, side, sight) } else { Vec::new() };
        let map = &game.map;
        let (_, march) = soldiering(game);
        let soldier = |u: &Unit| map.travel(u.id()) == Travel::Land && !map.is_commander(u.id());
        // (One for each `PICKET_SOLDIERS` of its soldiers, at the most: late
        // in a game, three of an army of seven went on patrol, and no side
        // could finish another. Counted of those that keep no city, blue,
        // all in its garrisons, had none, and lost more.)
        let soldiers = map.units().of_side(side).filter(|u| map.contains(u.pos()) && soldier(u)).count();
        let most = self.style.pickets.min(soldiers / PICKET_SOLDIERS);
        // (Those whose city faces nobody now, and those past `most`, the
        // cities first in `fronts` keeping theirs: free, and off patrol
        // once given another order. Counted only as they were sent, the
        // pickets of an army that had since dwindled stayed out.)
        let kept: Vec<Hex> = fronts
            .iter()
            .map(|(c, _)| *c)
            .filter(|c| self.pickets.iter().any(|(_, (city, _))| city == c))
            .take(most)
            .collect();
        let released: Vec<UnitId> =
            self.pickets.iter().filter(|(_, (city, _))| !kept.contains(city)).map(|(id, _)| *id).collect();
        if !released.is_empty() {
            self.pickets.retain(|(id, _)| !released.contains(id));
            self.done.retain(|id| !released.contains(id));
        }
        if self.covered.0 != game.turn() {
            self.covered = (game.turn(), Vec::new());
        }
        let land = self.across(game, side, sight);
        let mut count = 0;
        for (city, foe) in fronts {
            if count >= most {
                break;
            }
            if let Some((id, (_, stops))) = self.pickets.iter().find(|(_, (c, _))| *c == city).cloned() {
                count += 1;
                // (On patrol: it goes on. Else another order ended it: again.)
                if on_patrol(game, id) || self.done.contains(&id) || !free.iter().any(|u| u.id() == id) {
                    continue;
                }
                self.done.push(id);
                if game.check_waypoints(side, &[id], &stops).is_ok() {
                    return Some(Order::Patrol { units: vec![id], waypoints: stops, attack: None });
                }
                self.pickets.retain(|(p, _)| *p != id);
                continue;
            }
            if self.covered.1.contains(&city) {
                continue;
            }
            // (Nor one on its way to a ship that loads, `recruit`, which
            // counts it as coming.)
            let taken = |u: &&Unit| {
                self.done.contains(&u.id())
                    || self.reserve.contains(&u.id())
                    || self.defending.iter().any(|(d, ..)| *d == u.id())
                    || self.bound.iter().any(|(b, _)| *b == u.id())
            };
            let Some(unit) = free
                .iter()
                // (On the city's land: chosen across the water, it had no
                // way to the beat, and the city none.)
                .filter(|u| soldier(u) && !taken(u) && u.pos().distance(city) <= 2 * march)
                .filter(|u| land.piece(u.pos()) == land.piece(city))
                .max_by_key(|u| (u.base_move_points, std::cmp::Reverse(u.fighting_power()), u.id().index))
                .copied()
            else {
                continue;
            };
            // Its beat: across the way the enemy would come, off the road
            // too (a stack comes over open ground as well): where its way
            // to the enemy city is `PICKET_HALF_MARCHES` half marches from
            // the city (no further than halfway), the two hexes as far out,
            // half a march either side of it, on its land and in no city
            // of another's. Back and forth between them it sees a march
            // and more of the front.
            let mut far = unit.clone();
            far.movement = u32::MAX / 4;
            let Some(way) = game.known_way(&far, foe, sight) else {
                self.covered.1.push(city);
                continue;
            };
            let out = (PICKET_HALF_MARCHES * march / 2).min(city.distance(foe) / 2).max(1);
            let open = |h: &Hex| map.city_at(*h).is_none_or(|c| c.side == side) && !hostile(map, side, *h);
            let along: Vec<Hex> = way.iter().map(|(h, _)| *h).take_while(|h| *h != foe).collect();
            let Some(mid) = along.iter().copied().find(|h| h.distance(city) >= out).or(along.last().copied()) else {
                self.covered.1.push(city);
                continue;
            };
            let side_way = (march / 2).max(1);
            let reachable = game.known_reach(&far, sight);
            let cols = usize::from(map.cols());
            let walks = |h: &Hex| {
                land.piece(*h) == land.piece(city)
                    && reachable.get(usize::from(h.row) * cols + usize::from(h.col)).copied().unwrap_or(false)
            };
            // (On the ring as far out as `mid`, either side of it: across
            // the way, not along it.)
            let ring = mid.distance(city);
            let flank: Vec<Hex> = hexes_around(map, mid, side_way)
                .into_iter()
                .filter(|h| h.distance(mid) == side_way && h.distance(city) == ring)
                .filter(|h| open(h) && walks(h))
                .collect();
            let pair = flank
                .iter()
                .flat_map(|a| flank.iter().map(move |b| (*a, *b)))
                .filter(|(a, b)| (a.row, a.col) < (b.row, b.col))
                .max_by_key(|(a, b)| (a.distance(*b), std::cmp::Reverse((a.row, a.col, b.row, b.col))));
            let (first, second) = match pair {
                Some((a, b)) => (Some(a), Some(b)),
                None => (flank.first().copied(), Some(mid)),
            };
            let stops = match (first, second) {
                (Some(a), Some(b)) if a != b => vec![a, b],
                _ => vec![if mid == city { unit.pos() } else { city }, mid],
            };
            // (Another's beat is near: it sees this way too.)
            let watched = self
                .pickets
                .iter()
                .any(|(_, (_, beat))| beat.iter().any(|b| stops.iter().any(|s| s.distance(*b) <= march)));
            if watched || stops[0] == stops[1] || game.check_waypoints(side, &[unit.id()], &stops).is_err() {
                self.covered.1.push(city);
                continue;
            }
            self.done.push(unit.id());
            self.pickets.push((unit.id(), (city, stops.clone())));
            return Some(Order::Patrol { units: vec![unit.id()], waypoints: stops, attack: None });
        }
        None
    }

    /// Under fog, its capital facing another side (`fronts`) keeps a
    /// standing reserve beside it: a quarter of its field army (its
    /// soldiers that keep no city), half facing a side that holds more
    /// cities than it as far as it knows, `Style::reserve` at the most and
    /// none under `RESERVE_LEAST`. Its free soldiers nearest the capital,
    /// within `RECALL_MARCHES` marches, are taken into it; it stands on the
    /// hex beside the capital nearest the enemy's city, and strikes the
    /// other sides' stacks it sees within a march of the capital at its
    /// odds. Threatened, the capital takes it in first (`rescue`, `recall`).
    /// (Blue's army was thirty hexes off when green's eights came, and the
    /// home guard behind walls fell to them.) One order, or none.
    pub(super) fn standing_reserve(
        &mut self,
        game: &Game,
        (side, sight): (Side, &Sight),
        (free, staying): (&[&Unit], &[UnitId]),
    ) -> Option<Order> {
        let on = self.style.reserve > 0 && game.setup().fog.on() && game.turn() > self.style.opening;
        let capital = self.seat.and_then(|id| game.map.cities().get(id)).map(|c| c.pos);
        // (Beside the city it guesses another side goes for first, if any;
        // else its capital, facing another side.)
        let normal = game.setup().fog == crate::setup::Fog::On;
        let foreseen =
            if on && normal { self.foreseen(game, side, sight).first().map(|(h, from, ..)| (*h, *from)) } else { None };
        let front = match (on, foreseen, capital) {
            (true, Some(front), _) => Some(front),
            (true, None, Some(home)) => self.fronts(game, side, sight).into_iter().find(|(c, _)| *c == home),
            _ => None,
        };
        let Some((home, foe)) = front else {
            self.reserve.clear();
            return None;
        };
        let land = self.across(game, side, sight);
        let map = &game.map;
        let (_, march) = soldiering(game);
        let soldier = |u: &Unit| map.travel(u.id()) == Travel::Land && !map.is_commander(u.id());
        let picket = |id: UnitId| self.pickets.iter().any(|(p, _)| *p == id);
        let field = map
            .units()
            .of_side(side)
            .filter(|u| map.contains(u.pos()) && !map.open_water(u.pos()) && soldier(u))
            .filter(|u| !staying.contains(&u.id()) && !picket(u.id()))
            .count();
        let held = |s: Side| map.cities().iter().filter(|c| sight.knows(c.pos) && sight.holder(c) == s).count();
        let mine = map.cities().iter().filter(|c| c.side == side).count();
        // (Nobody's is no side: a city never seen, which `foreseen` counts
        // as one side's, shows as nobody's, and the cities of nobody's, and
        // those never seen, were counted as that side's.)
        let stronger = map.city_at(foe).map(|c| sight.holder(c)).is_some_and(|s| s != Side::Grey && held(s) > mine);
        let wanted = (if stronger { field / 2 } else { field / 4 }).min(self.style.reserve);
        if wanted < RESERVE_LEAST {
            self.reserve.clear();
            return None;
        }
        // (Not one a city keeps now, nor one sent to defend: it came to
        // none, and kept its place in the reserve.)
        let defending: Vec<UnitId> = self.defending.iter().map(|(d, ..)| *d).collect();
        self.reserve.retain(|id| !staying.contains(id) && !defending.contains(id) && !picket(*id));
        self.reserve.truncate(wanted);
        // Its post: beside the capital, on its land, the nearest the enemy
        // with room for it.
        let members = self.reserve.clone();
        let post = map
            .neighbours(home)
            .filter(|h| land.piece(*h) != 0 && land.piece(*h) == land.piece(home) && map.city_at(*h).is_none())
            .filter(|h| !hostile(map, side, *h))
            .filter(|h| map.units_at(*h).iter().filter(|id| !members.contains(id)).count() + wanted <= MAX_STACK)
            .min_by_key(|h| (h.distance(foe), h.row, h.col))?;
        // Taken in: its free soldiers nearest the capital.
        let reach = RECALL_MARCHES * march;
        let mut near: Vec<&Unit> = free
            .iter()
            .copied()
            .filter(|u| soldier(u) && !self.done.contains(&u.id()) && !self.reserve.contains(&u.id()))
            .filter(|u| !picket(u.id()) && !self.defending.iter().any(|(d, ..)| *d == u.id()))
            // (Nor one on its way to a ship that loads, `recruit`: the ship
            // counted it as coming, and waited for it for good.)
            .filter(|u| !self.bound.iter().any(|(b, _)| *b == u.id()))
            // (On its land: one across the water stood where it was, kept
            // from all else, a place short at the post.)
            .filter(|u| u.pos().distance(home) <= reach && land.piece(u.pos()) == land.piece(home))
            .collect();
        near.sort_by_key(|u| (u.pos().distance(post), u.id().index));
        let room = wanted - self.reserve.len();
        self.reserve.extend(near.iter().take(room).map(|u| u.id()));
        let ready: Vec<&Unit> =
            free.iter().copied().filter(|u| self.reserve.contains(&u.id()) && !self.done.contains(&u.id())).collect();
        // It strikes what it sees near the capital, at its odds.
        let there: Vec<UnitId> = ready.iter().filter(|u| u.pos() == post).map(|u| u.id()).collect();
        if !there.is_empty() {
            let dare = daring(&self.style, game).0;
            let mut prey: Vec<Hex> = map
                .units()
                .iter()
                .filter(|u| u.side() != side && u.side() != Side::Grey && map.contains(u.pos()))
                .map(|u| u.pos())
                .filter(|h| sight.sees(*h) && h.distance(home) <= march && map.city_at(*h).is_none())
                // (Not where the game refused to send it: the same strike
                // was asked again order after order.)
                .filter(|h| !self.is_blocked(*h, game))
                .collect();
            prey.sort_by_key(|h| (h.distance(home), h.row, h.col));
            prey.dedup();
            for target in prey {
                let able: Vec<UnitId> = there
                    .iter()
                    .copied()
                    .filter(|id| {
                        map.units().get(*id).is_some_and(|u| game.known_range(u, sight).cost(target).is_some())
                    })
                    .collect();
                if !able.is_empty() && game.battle_forecast(&able, target).is_some_and(|f| f.odds >= dare) {
                    self.done.extend(there.iter().copied());
                    return Some(Order::Move { units: able, to: target });
                }
            }
        }
        // To its post, a stack at a time.
        let (left_be, turn) = (self.blocked.clone(), game.turn());
        let blocked = move |h: Hex| left_be.iter().any(|(b, until)| *b == h && turn <= *until);
        for unit in &ready {
            if self.done.contains(&unit.id()) {
                continue;
            }
            let here = unit.pos();
            let stack: Vec<&Unit> = ready.iter().copied().filter(|u| u.pos() == here).collect();
            let ids: Vec<UnitId> = stack.iter().map(|u| u.id()).collect();
            self.done.extend(ids.iter().copied());
            // (In rounds, one already on its way there goes on.)
            if here == post || stack.iter().all(|u| u.route.last() == Some(&post)) {
                continue;
            }
            let lead = stack.iter().copied().min_by_key(|u| u.movement).unwrap_or(unit);
            if let Some(order) = advance(game, (side, sight), (&ids, lead), post, &blocked) {
                return Some(order);
            }
        }
        None
    }

    /// Its capital (`capital`): the city the map marks, while it holds it;
    /// else the one it took for its capital, while it holds it; else
    /// `capital`'s choice. (Chosen anew each order, blue's capital became
    /// yellow's, once blue took it: the first city in the file that builds
    /// commanders.)
    fn seat(&mut self, game: &Game, side: Side) -> Option<CityId> {
        let map = &game.map;
        let held = |id: &CityId| map.cities().get(*id).is_some_and(|c| c.side == side);
        let marked = map.cities().iter().find(|c| c.side == side && c.capital == Some(side)).map(|c| c.id);
        let seat = marked.or(self.seat.filter(held)).or_else(|| capital(game, side));
        self.seat = seat;
        seat
    }

    /// Its cities, before anything else: who stays home (in each city, its
    /// strongest, as many as its threat calls for and at least `keep`, one
    /// more in its capital), and the cities that are short of defenders. Or
    /// an order first: a threatened city, held by too few, behind low
    /// walls, raises them.
    fn homes(&mut self, game: &Game, side: Side, sight: &Sight) -> Result<(Vec<UnitId>, Vec<Short>), Order> {
        let map = &game.map;
        let style = self.style;
        // Its walkers' land, in pieces (`overseas`).
        let land = self.across(game, side, sight);
        // Who stays home: in each city, its strongest, as many as its threat
        // calls for and at least `keep` (one more in its capital). Threat and
        // defence are weighed by what they are worth under the rules: with
        // much chance in battle, numbers more than strength.
        if self.threats.as_ref().is_none_or(|(turn, _)| *turn != (game.turn(), side)) {
            let own: Vec<&crate::state::City> = map.cities().iter().filter(|c| c.side == side).collect();
            let hexes: Vec<Hex> = own.iter().map(|c| c.pos).collect();
            let threats = own.iter().map(|c| c.id).zip(threats(game, side, &hexes, sight)).collect();
            self.threats = Some(((game.turn(), side), threats));
            let own: Vec<Hex> = map.cities().iter().filter(|c| c.side == side).map(|c| c.pos).collect();
            let menaces = map
                .cities()
                .iter()
                .filter(|c| c.side == side)
                .map(|c| {
                    let walks = |h: Hex| land.piece(h) != 0 && land.piece(h) == land.piece(c.pos);
                    (c.id, menace(game, (side, sight), (c.pos, &own), &walks))
                })
                .collect();
            self.menaces = Some(((game.turn(), side), menaces));
        }
        let menaces = self.menaces.as_ref().map(|(_, m)| m.clone()).unwrap_or_default();
        self.menaced.clear();
        let threats = self.threats.as_ref().map(|(_, t)| t.clone()).unwrap_or_default();
        // A threatened city, held by too few, behind low walls: it raises
        // them, if the treasury is well off (walls are dear).
        for (id, danger) in &threats {
            let Some(city) = map.cities().get(*id).filter(|c| c.walls < WALLS_GOAL) else { continue };
            let held: f64 = map
                .units_at(city.pos)
                .iter()
                .filter_map(|u| map.units().get(*u))
                .map(|u| worth(u.fighting_power() + walls_bonus(city.walls), game))
                .sum();
            let danger = danger * f64::from(daring(&style, game).2) / 100.0;
            // (Not an empty one: walls fight for nobody.)
            if danger > 0.0 && held > 0.0 && held < danger {
                if let Ok(price) = game.walls_price(side, city.id) {
                    if game.gold(side) >= 2 * price {
                        return Err(Order::Walls { city: city.id });
                    }
                }
            }
        }
        // Rich (a treasury of `RICH_WALLS` times the price), it raises the
        // walls of the city most in danger that it holds, before it has to:
        // gold it cannot spend on units is worth walls (ondaril's sides sat
        // on thousands, and lost cities behind walls of 1).
        let rich = |price: u32| game.gold(side) >= RICH_WALLS * price;
        let mut endangered: Vec<(CityId, f64)> = threats
            .iter()
            .filter(|(id, danger)| {
                *danger > 0.0
                    && map.cities().get(*id).is_some_and(|c| c.walls < WALLS_GOAL && !map.units_at(c.pos).is_empty())
            })
            .map(|(id, danger)| (*id, *danger))
            .collect();
        endangered.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.0.cmp(&b.0.0)));
        if let Some((city, _)) = endangered.first() {
            if game.walls_price(side, *city).is_ok_and(rich) {
                return Err(Order::Walls { city: *city });
            }
        }
        let capital = self.seat;
        let fog = game.setup().fog.on();
        // A typical soldier's strength (`threat`'s).
        let typical = {
            let kinds: Vec<_> = map.units().kinds().iter().filter(|k| k.commander == 0).collect();
            kinds.iter().map(|k| k.strength).sum::<u32>() / (kinds.len() as u32).max(1)
        };
        // (Under fog, what it guesses the others go for next: `foreseen`.)
        // (Not under total fog, for now: what it knows of the map there is
        // what it has explored, and the guess kept home guards that took
        // the cities a side found; the owner, 2026-11-28: "We are not
        // focused on total FOW yet ... lets try to get normal FOW working".)
        let normal = game.setup().fog == crate::setup::Fog::On;
        let foreseen = if normal && game.turn() > style.opening && style.recall {
            self.foreseen(game, side, sight)
        } else {
            Vec::new()
        };
        let map = &game.map;
        let mut staying: Vec<UnitId> = Vec::new();
        let mut short: Vec<Short> = Vec::new();
        for city in map.cities().iter().filter(|c| c.side == side) {
            let guard = daring(&style, game).2;
            let danger =
                threats.iter().find(|(id, _)| *id == city.id).map_or(0.0, |(_, t)| *t) * f64::from(guard) / 100.0;
            // (A fat stack two marches off: what the city holds stays, and
            // its army comes home for the rest, `recall`.)
            let (coming, nearest) = menaces.iter().find(|(id, _)| *id == city.id).map_or((0.0, u32::MAX), |(_, m)| *m);
            let coming = coming * f64::from(guard) / 100.0;
            // The opening (the owner's way, 2026-11-27: "send the entire
            // opening game stack to the field and then build a garrison"):
            // nothing near, a city keeps nobody, and in the first round its
            // capital too: the whole starting army takes the field. Its
            // capital builds its garrison at once (`opening_garrison`).
            let is_capital = Some(city.id) == capital;
            let opening = danger <= 0.0 && game.turn() <= style.opening;
            // (Its capital only the first round: after it, its own rules, the
            // garrison it builds, and its threat, so that it is never open.
            // Not under total fog, where it knows nothing of what is out
            // there: fewer games ended, eleven in sixteen to fifteen.)
            let blind = game.setup().fog == crate::setup::Fog::Total;
            let early = opening;
            let opening = opening && (!is_capital || (game.turn() <= 1 && !blind));
            let keep = if opening { 0 } else { style.keep + usize::from(is_capital) };
            // (Under fog, near another side's city, at least `border`.)
            // (Another side's city as far as it knows, one it has never seen,
            // or another side's stack it saw: on its land, where it could walk
            // to it. Across the water, what comes comes by ship, and what its
            // ships could put ashore is its threat: white's island cities, a
            // strait from the mainland, kept four each, and twenty of its
            // army stayed home.)
            let walks = |h: Hex| land.piece(h) != 0 && land.piece(h) == land.piece(city.pos);
            let border = fog
                && (map.cities().iter().any(|c| {
                    let holder = sight.holder(c);
                    let unseen = !sight.sees(c.pos) && sight.held(c.pos).is_none();
                    c.pos.distance(city.pos) <= FRONTIER
                        && walks(c.pos)
                        && sight.knows(c.pos)
                        && ((holder != side && holder != Side::Grey) || unseen)
                }) || sight.ghosts().iter().any(|g| {
                    g.side != side && g.side != Side::Grey && g.at.distance(city.pos) <= FRONTIER && walks(g.at)
                }));
            // (Not in the opening, its capital neither, which builds its
            // garrison then: under fog every city it had never seen was near
            // enough, and the whole starting army went home in the second
            // round to keep its capital four.)
            // (Its capital, under fog, is always one: the enemy's cities
            // were thirty hexes off, its army out of sight till it was eight,
            // and blue's capital kept two till green was at its gates.)
            let border = (border || (fog && is_capital)) && !early;
            let keep = if border { keep.max(style.border) } else { keep };
            // (Its capital facing another side, under fog: its home guard.)
            let facing = || {
                let reach = HOME_MARCHES * soldiering(game).1;
                map.cities().iter().any(|c| {
                    let holder = sight.holder(c);
                    let unseen = !sight.sees(c.pos) && sight.held(c.pos).is_none();
                    ((holder != side && holder != Side::Grey) || unseen)
                        && sight.knows(c.pos)
                        && c.pos.distance(city.pos) <= reach
                        && walks(c.pos)
                })
            };
            let keep = if border && is_capital && facing() { keep.max(style.home) } else { keep };
            // (A city it guesses another side goes for next: its home guard
            // too. Under fog blue did not see green coming, and green took
            // its frontier cities, four in each.)
            let alert = !early && foreseen.iter().any(|(h, ..)| *h == city.pos);
            let keep = if alert { keep.max(style.home) } else { keep };
            let mut here: Vec<&Unit> = map
                .units_at(city.pos)
                .iter()
                .filter_map(|id| map.units().get(*id))
                // (Not a picket passing on its patrol.)
                .filter(|u| !map.is_commander(u.id()) && u.patrol.is_none())
                .collect();
            // (Threatened, its strongest stay, the fewest that hold it;
            // else its weakest, and the strong go to the army: a person
            // keeps the levy home and marches the knights. Not a ship or a
            // siege engine, wanted elsewhere, while there is another.)
            let wanted =
                |u: &Unit| map.travel(u.id()) != Travel::Land || map.units().kind_of(u).is_some_and(|k| k.siege > 0);
            if danger > 0.0 || coming > 0.0 || is_capital {
                here.sort_by_key(|u| std::cmp::Reverse(u.fighting_power()));
            } else {
                here.sort_by_key(|u| (wanted(u), u.fighting_power()));
            }
            let (mut held, mut count) = (0.0, 0);
            for unit in here {
                if count >= keep && held >= danger.max(coming) {
                    break;
                }
                held += worth(unit.fighting_power() + walls_bonus(city.walls), game);
                count += 1;
                staying.push(unit.id());
            }
            // (In rounds, those already sent in this round are as good as
            // there: else every order sent it more, past what it needs and
            // what fits, and they came in one by one after the enemy.)
            for unit in game.joining(side, city.pos).iter().filter_map(|id| map.units().get(*id)) {
                held += worth(unit.fighting_power() + walls_bonus(city.walls), game);
                count += 1;
            }
            // (A border city under fog with fewer than it keeps is short too:
            // of as many as it lacks, a typical unit each behind its walls.
            // Short of nothing it could weigh, it was sent one an order, by
            // those that could get in this turn, and blue's capital kept two
            // as green came.)
            let thin = border && count < keep;
            let lacks = if thin { (keep - count) as f64 * worth(typical + walls_bonus(city.walls), game) } else { 0.0 };
            if held < danger || (count == 0 && !opening) || thin {
                let threatened = (danger - held).max(0.0);
                short.push((city.pos, threatened.max(lacks), threatened));
            }
            if held < coming {
                self.menaced.push((city.pos, coming - held, nearest));
            }
        }
        Ok((staying, short))
    }

    /// A stack goes to see more of the map (total fog): toward the nearest
    /// edge of the land its side knows that it can stand on, away from where
    /// its other stacks went to this turn.
    fn explore(
        &mut self,
        game: &Game,
        (side, sight): (Side, &Sight),
        (ids, lead): (&[UnitId], &Unit),
        frontier: &[Hex],
    ) -> Option<Order> {
        if frontier.is_empty() {
            return None;
        }
        // The nearest it can get to, by the way over the land it knows.
        let mut edge: Vec<Hex> = game
            .frontier_for(lead, sight)
            .into_iter()
            .map(|(h, _)| h)
            .filter(|h| !self.scouted.iter().any(|s| s.distance(*h) <= SCOUT_SPREAD) && !self.is_blocked(*h, game))
            .collect();
        // All of it: those of the stack that go at other prices (riders
        // with foot, who do not climb where foot does) can get there too.
        // (A commander goes as those it leads.) A stack of riders and foot
        // was sent, round after round, where only the foot could go: the
        // game refused, and what it had claimed to look at nobody else
        // went to see.
        let map = &game.map;
        let mut tables = vec![lead.move_cost];
        for unit in ids.iter().filter_map(|id| map.units().get(*id)).filter(|u| !map.is_commander(u.id())) {
            if !tables.contains(&unit.move_cost) {
                tables.push(unit.move_cost);
                let theirs: Vec<Hex> = game.frontier_for(unit, sight).into_iter().map(|(h, _)| h).collect();
                edge.retain(|h| theirs.contains(h));
            }
        }
        let blocked = |h: Hex| self.is_blocked(h, game);
        let (to, order) = edge
            .into_iter()
            .take(SCOUT_TRIES)
            .find_map(|to| advance(game, (side, sight), (ids, lead), to, &blocked).map(|order| (to, order)))?;
        self.scouted.push(to);
        // In rounds: on past the edge, as far as it gets this round (one
        // plan a round).
        if game.rounds() {
            let far = outward(game, sight, lead, to);
            let out = if self.is_blocked(far, game) { to } else { far };
            return Some(Order::Toward { units: ids.to_vec(), to: out });
        }
        // Those that go may go on, seeing more, a few steps a turn.
        let steps = match self.explored.iter_mut().find(|(id, _)| *id == lead.id()) {
            Some((_, n)) => {
                *n += 1;
                *n
            }
            None => {
                self.explored.push((lead.id(), 1));
                1
            }
        };
        if let (Order::Move { units, .. }, true) = (&order, steps < SCOUT_STEPS) {
            self.done.retain(|id| !units.contains(id));
        }
        Some(order)
    }
}

impl Planner {
    /// The treasury and the cities' work: one order, or none to give.
    fn economy(&mut self, game: &Game, side: Side, sight: &Sight) -> Option<Order> {
        let map = &game.map;
        let own = || map.cities().iter().filter(|c| c.side == side);
        // What its taxes leave after its units' upkeep and that of one more of
        // each kind its cities are building: what it can keep more.
        let planned: u32 = own().filter_map(|c| c.production()).map(|p| p.upkeep).sum();
        let spare =
            i64::from(game.income(side)) - i64::from(game.upkeep(side)) - i64::from(planned) + self.reserve(game, side);
        // (When it cannot keep what its cities build: late, it sends its
        // weakest home first, below; else it stops the dearest work.)
        let units = map.units();
        let leads =
            |p: &UnitProd| units.kind_named(&p.basename).and_then(|k| units.kind(k)).is_some_and(|k| k.commander > 0);
        // (A ship only where the land across calls for one: `overseas`.)
        let ship = |p: &UnitProd| {
            units.kind_named(&p.basename).and_then(|k| units.kind(k)).is_some_and(|k| k.travel == Travel::Sea)
        };
        // A commander, where it can be built and kept, if it has none (two,
        // for the careful, once it holds four cities).
        let leaders = units.of_side(side).filter(|u| map.is_commander(u.id())).count();
        let wanted = if self.style.name == CAREFUL.name && own().count() >= 4 { 2 } else { 1 };
        let building_one = own().any(|c| c.production().is_some_and(&leads));
        if leaders < wanted && !building_one {
            let at = own().find_map(|city| {
                let i = city.units.iter().position(|p| leads(p) && i64::from(p.upkeep) <= spare)?;
                Some((city.id, i))
            });
            if let Some((city, i)) = at {
                return Some(Order::Build { city, what: Some(i) });
            }
        }
        // Late (see `LATE_SOLDIERS`), it makes room for the strongest an idle
        // city could build, were there upkeep for it (or for what its cities
        // build now, when it cannot keep that): it sends home its weakest,
        // not the last in a city, nor aboard a ship.
        let gold = i64::from(game.gold(side));
        let net = i64::from(game.income(side)) - i64::from(game.upkeep(side));
        let soldiers: Vec<&Unit> =
            units.of_side(side).filter(|u| map.contains(u.pos()) && !map.is_commander(u.id())).collect();
        // Late, and late it stays until it has fallen to three quarters of
        // that: on the mark, sending home its weakest made it early again,
        // its cities built the weakest again, and it sent them home again
        // (ondaril: a thousand and more a game).
        let late = soldiers.len() >= LATE_SOLDIERS || (self.late && soldiers.len() * 4 >= LATE_SOLDIERS * 3);
        self.late = late;
        // (Its scout, or under total fog the one that would be: its fastest.)
        let explorer = (game.setup().fog == crate::setup::Fog::Total)
            .then(|| soldiers.iter().max_by_key(|u| (u.base_move_points, u.id().index)).map(|u| u.id()))
            .flatten();
        let scouts = [self.scout, explorer];
        if late && self.disbanded < MAX_DISBANDS {
            let could = |p: &&UnitProd| {
                !leads(p)
                    && !ship(p)
                    && gold + (net.max(0) + i64::from(p.upkeep)) * i64::from(p.time.max(1)) >= i64::from(p.cost)
            };
            let wish = own()
                .filter(|c| c.building.is_none())
                .flat_map(|c| c.units.iter())
                .filter(could)
                .max_by_key(|p| (p.strength, std::cmp::Reverse(p.upkeep)))
                .filter(|p| i64::from(p.upkeep) > spare)
                .or_else(|| own().filter_map(|c| c.production()).filter(|_| spare < 0).max_by_key(|p| p.strength));
            let alone = |u: &Unit| {
                map.city_at(u.pos()).is_some() && map.units_at(u.pos()).iter().filter(|id| id.side == side).count() <= 1
            };
            let at_sea = |u: &Unit| map.tile(u.pos()).is_some_and(|t| t.kind == TileType::Water);
            let junk = wish.and_then(|p| {
                soldiers
                    .iter()
                    .filter(|u| u.power() + DISBAND_GAP <= p.strength && !alone(u) && !at_sea(u))
                    // (Not a ship, nor a siege engine: weak, but not junk; it
                    // once sent home each it had just built for the walls.
                    // Nor its scout, which it would then replace.)
                    .filter(|u| units.kind_of(u).is_some_and(|k| k.travel != Travel::Sea && k.siege == 0))
                    .filter(|u| !scouts.contains(&Some(u.id())))
                    .min_by_key(|u| (u.power(), std::cmp::Reverse(u.upkeep), u.id().index))
            });
            if let Some(unit) = junk {
                self.disbanded += 1;
                return Some(Order::Disband { units: vec![unit.id()] });
            }
        }
        // Late, a city that builds what it would send home (a kind
        // `DISBAND_GAP` weaker than the strongest its cities build) builds it
        // no more, and chooses again: its order went on, turn after turn,
        // while those it built were sent home (the choice below keeps to
        // what is worth keeping; it waited only when idle).
        let best_of_all =
            own().flat_map(|c| c.units.iter()).filter(|p| !leads(p) && !ship(p)).map(|p| p.strength).max().unwrap_or(0);
        let breaks_walls =
            |p: &UnitProd| units.kind_named(&p.basename).and_then(|k| units.kind(k)).is_some_and(|k| k.siege > 0);
        // (Only while its upkeep binds: with taxes to keep more, a city that
        // builds the weaker still builds. Ondaril's sides sat on a thousand
        // gold and more by round 15, half their cities idle, late with
        // their first two stacks.)
        let strongest_upkeep = own()
            .flat_map(|c| c.units.iter())
            .filter(|p| !leads(p) && !ship(p))
            .max_by_key(|p| (p.strength, std::cmp::Reverse(p.upkeep)))
            .map_or(0, |p| i64::from(p.upkeep));
        let tight = spare < 2 * strongest_upkeep;
        if late && tight {
            let junk_work = own().find(|c| {
                c.production().is_some_and(|p| {
                    !leads(p) && !ship(p) && !breaks_walls(p) && p.strength + DISBAND_GAP <= best_of_all
                })
            });
            if let Some(city) = junk_work {
                return Some(Order::Build { city: city.id, what: None });
            }
        }
        if spare < 0 {
            // (Not a ship: it was stopped as the dearest, and started again
            // as wanted the turn after, and never got done; an island's side
            // never crossed.)
            let dearest = own()
                .filter(|c| c.production().is_some_and(|p| !ship(p)))
                .max_by_key(|c| c.production().map(|p| p.upkeep));
            if let Some(city) = dearest {
                return Some(Order::Build { city: city.id, what: None });
            }
        }
        // The opening: its capital builds its garrison first, of its
        // quickest units, while the starting army takes the field
        // (`Style::founding`); then what is worth most, as any city.
        if let Some(order) = self.opening_garrison(game, side, spare) {
            return Some(order);
        }
        // An idle city builds what is worth most, of what it can keep and pay
        // for by the time it is done (late, the strongest of it); one that
        // builds a commander it no longer needs builds something else.
        let side_best =
            own().flat_map(|c| c.units.iter()).filter(|p| !leads(p) && !ship(p)).map(|p| p.strength).max().unwrap_or(0);
        // Flyers count for more while there is a city across the water and
        // it has fewer than a stack of them (`overseas`).
        let flies = |p: &UnitProd| {
            units.kind_named(&p.basename).and_then(|k| units.kind(k)).is_some_and(|k| k.travel == Travel::Air)
        };
        let flyers = units.of_side(side).filter(|u| map.contains(u.pos()) && map.travel(u.id()) == Travel::Air).count();
        let air = flyers < MAX_STACK && !self.targets_across(game, side, sight).is_empty();
        let style = self.style;
        let choose = |city: &crate::state::City| -> Option<usize> {
            // (What its other cities' work, done before this would be, will
            // cost then is promised already: each idle city once counted the
            // whole treasury as its own, and their units waited, done, for
            // the gold.)
            let promised = |turns: u32| -> i64 {
                own()
                    .filter_map(|c| c.production().map(|p| (p, p.time.saturating_sub(c.progress))))
                    .filter(|(_, left)| *left <= turns)
                    .map(|(p, _)| i64::from(p.cost))
                    .sum()
            };
            let affordable = |p: &UnitProd| {
                let turns = p.time.max(1);
                i64::from(p.upkeep) <= spare && gold - promised(turns) + net * i64::from(turns) >= i64::from(p.cost)
            };
            let score = |p: &UnitProd| production_score(p, game, &style) * if air && flies(p) { AIR_NEED } else { 1.0 };
            // Late, nothing it would send home for the best its cities build:
            // a city that builds only that waits (one built militia while
            // another sent militia home for knights, again and again; built
            // when there was room, they were sent home a few hundred times a
            // game, for few more wins).
            // (Tight with it: its upkeep counted, as `junk_work` counts that
            // of what a city builds. Counted without, the city stopped freed
            // the upkeep, was not tight, started it again, and was stopped
            // again: four thousand orders a game, for one city.)
            let worth_keeping = |p: &UnitProd| {
                !late || spare - i64::from(p.upkeep) >= 2 * strongest_upkeep || p.strength + DISBAND_GAP > side_best
            };
            city.units
                .iter()
                .enumerate()
                .filter(|(_, p)| !leads(p) && !ship(p) && affordable(p) && worth_keeping(p))
                .max_by(|(_, a), (_, b)| {
                    let first = if late { a.strength.cmp(&b.strength) } else { std::cmp::Ordering::Equal };
                    first.then(score(a).total_cmp(&score(b)))
                })
                .map(|(i, _)| i)
        };
        // Late, a siege engine for the walls, where one can be built and
        // kept, if it has none and is building none.
        if late {
            let breaks =
                |p: &UnitProd| units.kind_named(&p.basename).and_then(|k| units.kind(k)).is_some_and(|k| k.siege > 0);
            let has = units.of_side(side).any(|u| units.kind_of(u).is_some_and(|k| k.siege > 0))
                || own().any(|c| c.production().is_some_and(&breaks));
            let at = own().filter(|c| c.building.is_none()).find_map(|c| {
                let i = c.units.iter().position(|p| {
                    breaks(p)
                        && i64::from(p.upkeep) <= spare
                        && gold + net * i64::from(p.time.max(1)) >= i64::from(p.cost)
                })?;
                Some((c.id, i))
            });
            if let (false, Some((city, i))) = (has, at) {
                return Some(Order::Build { city, what: Some(i) });
            }
        }
        // A ship that carries, where the land across calls for one; and no
        // more of them than it wants.
        let can =
            |p: &UnitProd| i64::from(p.upkeep) <= spare && gold + net * i64::from(p.time.max(1)) >= i64::from(p.cost);
        // A ship done in a full port waits for room there for ever (what a
        // city keeps steps out only when it sends it somewhere): the weakest
        // there steps out, or goes home (an island's side's ship waited so
        // all game, and it never crossed).
        if let Some(order) = self.room_for_ship(game, side) {
            return Some(order);
        }
        // A warship, where it has ferries or has seen another side's ships.
        if let Some((city, i)) = self.wants_warship(game, (side, sight), &can) {
            return Some(Order::Build { city, what: Some(i) });
        }
        match self.wants_ship(game, (side, sight), &can) {
            Some(Ok((city, i))) => return Some(Order::Build { city, what: Some(i) }),
            // (No port can keep one, or the one done waits for the gold: it
            // stops its other work, and builds nothing else until it has
            // the ship; with no work left to stop, its weakest goes home, a
            // few a turn. An island's side spent its taxes on soldiers it
            // sent home for better ones, and never built the ship to leave;
            // sending them home while its cities built more freed nothing.)
            Some(Err(())) => {
                let work = own()
                    .filter(|c| c.production().is_some_and(|p| !leads(p) && !ship(p)))
                    .max_by_key(|c| (c.production().map_or(0, |p| p.upkeep), c.pos.row, c.pos.col));
                if let Some(city) = work {
                    return Some(Order::Build { city: city.id, what: None });
                }
                let alone = |u: &Unit| {
                    map.city_at(u.pos()).is_some()
                        && map.units_at(u.pos()).iter().filter(|id| id.side == side).count() <= 1
                };
                // (Not one at sea: the game refuses what would leave others
                // there afloat with nothing to carry them, and it asked again
                // and again.)
                let junk = soldiers
                    .iter()
                    .filter(|u| !alone(u) && !map.open_water(u.pos()))
                    .filter(|u| units.kind_of(u).is_some_and(|k| k.travel == Travel::Land && k.siege == 0))
                    .filter(|u| !scouts.contains(&Some(u.id())))
                    .min_by_key(|u| (u.power(), std::cmp::Reverse(u.upkeep), u.id().index));
                // (Only for upkeep: when what it lacks is gold, the taxes
                // bring it, and a soldier sent home was lost for nothing.)
                let ship_upkeep =
                    own().flat_map(|c| c.units.iter()).filter(|p| ship(p)).map(|p| i64::from(p.upkeep)).min();
                let short_of_upkeep = ship_upkeep.is_some_and(|u| spare < u);
                if let (Some(unit), true, true) = (junk, self.disbanded < MAX_DISBANDS, short_of_upkeep) {
                    self.disbanded += 1;
                    return Some(Order::Disband { units: vec![unit.id()] });
                }
                return None;
            }
            _ => {}
        }
        if let Some(city) = self.ship_surplus(game, (side, sight)) {
            return Some(Order::Build { city, what: None });
        }
        let idle = own().filter(|c| c.building.is_none()).find_map(|c| choose(c).map(|i| (c.id, i)));
        if let Some((city, i)) = idle {
            return Some(Order::Build { city, what: Some(i) });
        }
        let surplus: Option<CityId> = (leaders >= wanted)
            .then(|| own().find(|c| c.production().is_some_and(&leads) && c.progress == 0).map(|c| c.id))
            .flatten();
        if let Some(city) = surplus {
            return Some(Order::Build { city, what: None });
        }
        None
    }

    /// The city most worth going for from `here`, for a stack of `size`
    /// led by `lead` (the slowest): its value (taxes, and more for the other
    /// sides' than for nobody's) against the way there and what defends it.
    fn objective(
        &self,
        game: &Game,
        (side, sight): (Side, &Sight),
        here: Hex,
        lead: &Unit,
        size: usize,
    ) -> Option<Hex> {
        self.objective_of(game, (side, sight), (here, lead, size), &|_| true)
    }

    /// [`Planner::objective`], of the cities `among` lets it go for.
    fn objective_of(
        &self,
        game: &Game,
        (side, sight): (Side, &Sight),
        (here, lead, size): (Hex, &Unit, usize),
        among: &dyn Fn(&crate::state::City) -> bool,
    ) -> Option<Hex> {
        let map = &game.map;
        // Each city's worth and the trouble of the fight, and at the least
        // what the way there costs (so many hexes, the cheapest step each):
        // the most its score can be. The way itself is searched for as far
        // as it must be (`Ways`), the most promising first, and no further
        // once no other could do better.
        let room = |hex: Hex| map.has_room(hex, lead.id());
        let (mut ways, cheapest) = game.known_ways(lead, sight)?;
        let step = map.units().move_cost(lead.move_cost).map_or(2, |c| u32::from(c.grass.max(1)));
        let score = |value: i64, fight: i64, cost: u32| value * 100 / (10 + i64::from(cost / step) + fight.max(0));
        let mut bounds: Vec<(i64, usize, Hex, i64, i64)> = Vec::new();
        let known = |c: &&crate::state::City| {
            c.side != side
                && sight.knows(c.pos)
                && !self.is_blocked(c.pos, game)
                && !self.is_left(c.pos, game)
                && among(c)
        };
        for (i, city) in map.cities().iter().filter(known).enumerate() {
            // In the fog: as many as it saw there last, or a guess.
            let defenders = if sight.sees(city.pos) {
                map.units_at(city.pos).len() as i64
            } else {
                sight.ghost_at(city.pos).map_or(2, |g| g.count as i64)
            };
            let value = 20 + i64::from(city.income) * 3 + if city.side == Side::Grey { 0 } else { 10 };
            let value = value * self.spite(city) / 100;
            let walls = i64::from(2 * walls_bonus(city.walls));
            // (The way there counts whatever the stack: a full stack once
            // went past a city beside it to one as good far off.)
            let fight =
                3 * (defenders + walls) - 2 * size as i64 + if self.style.name == BOLD.name { -walls * 2 } else { 0 };
            // (The way there as it walks it, roads, hills and the long way
            // round a mountain range, in hexes of open ground: by the crow,
            // a barrier between it and a city made it no further, and it
            // went the long way round for it.)
            let least = here.distance(city.pos) * cheapest;
            bounds.push((score(value, fight, least), i, city.pos, value, fight));
        }
        bounds.sort_by_key(|(bound, i, ..)| (std::cmp::Reverse(*bound), *i));
        // The best it has a way to (of two as good, the first), checked in
        // turn: a city is scored when no other could still beat its score.
        let mut scored: std::collections::BinaryHeap<(i64, std::cmp::Reverse<usize>, (u16, u16))> =
            std::collections::BinaryHeap::new();
        let mut next = bounds.into_iter().peekable();
        let best = loop {
            let ready = scored.peek().is_some_and(|(s, ..)| next.peek().is_none_or(|(bound, ..)| s >= bound));
            if ready {
                let Some((s, i, (row, col))) = scored.pop() else { break None };
                let to = Hex::new(row, col);
                if game.known_step_toward(lead, to, &room, sight).is_some() {
                    break Some((s, i, to));
                }
                continue;
            }
            let Some((_, i, at, value, fight)) = next.next() else { break None };
            if let Some(cost) = ways.cost(at) {
                scored.push((score(value, fight, cost), std::cmp::Reverse(i), (at.row, at.col)));
            }
        };
        if best.is_none() {
            // No way to any city it knows of: another side's stack stands in
            // the only way (on a bridge, in a pass), and a way never goes
            // through a stack. It goes for the nearest such stack it sees,
            // to strike it when it can (a side once waited for ever, with
            // gold piling up, while one held the bridge to the last city).
            let mut stacks: Vec<Hex> = map
                .units()
                .iter()
                .filter(|u| u.side() != side && u.side() != Side::Grey && map.contains(u.pos()))
                .map(|u| u.pos())
                .filter(|h| map.city_at(*h).is_none() && sight.sees(*h) && !self.is_blocked(*h, game))
                .collect();
            stacks.sort_by_key(|h| (h.distance(here), h.row, h.col));
            stacks.dedup();
            return stacks
                .into_iter()
                .find(|h| ways.cost(*h).is_some() && game.known_step_toward(lead, *h, &room, sight).is_some());
        }
        best.map(|(_, _, h)| h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::scenario::{self, Scenario};

    /// A move from several hexes that would leave someone in the water is
    /// not given (white's stacks at sea joining another were refused, about
    /// one game in three in turns): the units choose again.
    #[test]
    fn a_move_from_several_hexes_leaves_nobody_in_the_water() {
        let mut rows = vec!["g".repeat(20); 20];
        for row in rows.iter_mut().skip(5).take(5) {
            *row = format!("{}{}", "g".repeat(5), "w".repeat(15));
        }
        rows[2].replace_range(2..3, "c");
        let terrain = format!("20\n20\n{}\n", rows.join("\n"));
        let units = "unit soldiers\nname Soldiers\nstrength 3\nmoves 12\nenter grass 2, city 1\n\
                     unit ship\nname Ship\nstrength 1\nmoves 12\ntravels sea\ncarries 4\nenter water 2, city 2\n";
        let cities = "city 2 2\nname Redhold\nside red\n";
        let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
        let mut game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let put = |game: &mut Game, kind: &str, at: Hex| {
            let kind = game.map.units().kind_named(kind).unwrap();
            let id = game.map.new_unit_of(Side::Red, kind).unwrap();
            game.map.place_unit(id, at).unwrap();
            id
        };
        // Two ships from two hexes to a third, the one leaving its rider.
        let carrier = put(&mut game, "ship", Hex::new(6, 7));
        put(&mut game, "soldiers", Hex::new(6, 7));
        let other = put(&mut game, "ship", Hex::new(6, 10));
        let order = Order::Move { units: vec![carrier, other], to: Hex::new(7, 9) };
        assert!(game.clone().apply(order.clone()).is_err(), "the game refuses it");
        let mut planner = Planner::new(STEADY);
        assert_eq!(planner.checked(&game, Side::Red, order), None);
        // Both ships with the rider: given.
        let all: Vec<UnitId> = game.map.units().of_side(Side::Red).map(|u| u.id()).collect();
        let order = Order::Move { units: all, to: Hex::new(7, 9) };
        assert_eq!(planner.checked(&game, Side::Red, order.clone()), Some(order));
    }

    /// A side's capital once chosen stays its capital while it holds it:
    /// blue's became yellow's, once blue took it (listed first, and it
    /// builds commanders); and a side's soldiers are reckoned by those seen,
    /// not by what its cities build (the view hides that).
    #[test]
    fn a_capital_stays_where_it_was_and_soldiers_are_reckoned_by_those_seen() {
        let mut rows = vec!["g".repeat(20); 20];
        for (r, c) in [(2, 2), (10, 10)] {
            rows[r].replace_range(c..c + 1, "c");
        }
        let terrain = format!("20\n20\n{}\n", rows.join("\n"));
        let units = "unit soldiers\nname Soldiers\nstrength 3\nmoves 12\nenter grass 2\n\
                     unit giants\nname Giants\nstrength 9\nmoves 12\nenter grass 2\n\
                     unit captain\nname Captain\nstrength 2\nmoves 12\ncommander 1\nenter grass 2\n";
        let cities = "city 2 2\nname Yellowcap\nside yellow\nproduce captain 3\n\
                      city 10 10\nname Bluecap\nside blue\nproduce captain 3\nproduce soldiers 1\n";
        let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
        let mut game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let mut planner = Planner::new(STEADY);
        let bluecap = game.map.city_at(Hex::new(10, 10)).unwrap().id;
        assert_eq!(planner.seat(&game, Side::Blue), Some(bluecap));
        let yellowcap = game.map.city_at(Hex::new(2, 2)).unwrap().id;
        game.map.city_mut(yellowcap).unwrap().side = Side::Blue;
        assert_eq!(planner.seat(&game, Side::Blue), Some(bluecap), "still Bluecap");
        // Yellow's giants seen: a yellow soldier is a giant, whatever its
        // cities build.
        let giants = game.map.units().kind_named("giants").unwrap();
        let id = game.map.new_unit_of(Side::Yellow, giants).unwrap();
        game.map.place_unit(id, Hex::new(5, 5)).unwrap();
        assert_eq!(soldier_of(&game, Side::Yellow), Some(9));
    }

    /// A side's capital: the city the map says is, while it holds it; else
    /// the one that builds its commanders; else its richest, the first of
    /// those as rich (its first in the file was, and black's became a city
    /// it took that was listed before its own).
    #[test]
    fn a_sides_capital_is_the_one_the_map_says_else_where_it_builds_commanders_else_its_richest() {
        let mut rows = vec!["g".repeat(20); 20];
        for (r, c) in [(2, 2), (2, 10), (10, 2), (10, 10)] {
            rows[r].replace_range(c..c + 1, "c");
        }
        let terrain = format!("20\n20\n{}\n", rows.join("\n"));
        let units = "unit soldiers\nname Soldiers\nstrength 3\nmoves 12\nenter grass 2\n\
                     unit captain\nname Captain\nstrength 2\nmoves 12\ncommander 1\nenter grass 2\n";
        let game = |marked: bool| {
            let mark = if marked { "capital red\n" } else { "" };
            let cities = format!(
                "city 2 2\nname Small\nside red\nincome 10\n\
                 city 2 10\nname Rich\nside red\nincome 40\n\
                 city 10 2\nname Barracks\nside blue\nincome 20\nproduce captain 3\n\
                 city 10 10\nname Seat\nside red\nincome 20\n{mark}"
            );
            let (map, warnings) = scenario::parse(&terrain, Some(units), Some(&cities)).unwrap();
            Game::from_scenario(Scenario { map, assets: None, warnings })
        };
        let named =
            |game: &Game, id: Option<CityId>| id.and_then(|id| game.map.cities().get(id)).map(|c| c.name.clone());
        let g = game(true);
        assert_eq!(named(&g, capital(&g, Side::Red)).as_deref(), Some("Seat"), "the map says");
        let g = game(false);
        assert_eq!(named(&g, capital(&g, Side::Red)).as_deref(), Some("Rich"), "no commanders: its richest");
        assert_eq!(named(&g, capital(&g, Side::Blue)).as_deref(), Some("Barracks"), "where it builds commanders");
        // Its marked capital lost: the others' rules.
        let mut g = game(true);
        let seat = g.map.cities().iter().find(|c| c.name == "Seat").map(|c| c.id).unwrap();
        g.map.city_mut(seat).unwrap().side = Side::Blue;
        assert_eq!(named(&g, capital(&g, Side::Red)).as_deref(), Some("Rich"), "lost: its richest");
    }

    /// The bug hunt (2026-11-21): the planner sent a stack with a captain
    /// onto a hex with another captain, which the game refuses (one
    /// commander to a hex); its most common refusal.
    #[test]
    fn a_stack_with_a_commander_is_not_sent_onto_another_commander() {
        let terrain = format!("20\n20\n{}\n", vec!["g".repeat(20); 20].join("\n"));
        let units = "unit soldiers\nname Soldiers\nstrength 3\nmoves 12\nenter grass 2\n\
                     unit captain\nname Captain\nstrength 2\nmoves 12\ncommander 1\nenter grass 2\n";
        let (map, warnings) = scenario::parse(&terrain, Some(units), None).unwrap();
        let mut game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let put = |game: &mut Game, kind: &str, hex: Hex| {
            let kind = game.map.units().kind_named(kind).unwrap();
            let id = game.map.new_unit_of(Side::Red, kind).unwrap();
            game.map.place_unit(id, hex).unwrap();
            id
        };
        let (from, there) = (Hex::new(5, 5), Hex::new(5, 7));
        let stack = [put(&mut game, "captain", from), put(&mut game, "soldiers", from)];
        put(&mut game, "captain", there);
        let sight = game.sight(Side::Red);
        let lead = game.map.units().get(stack[1]).unwrap().clone();
        let order = advance(&game, (Side::Red, &sight), (&stack, &lead), there, &|_| false);
        assert!(!matches!(order, Some(Order::Move { to, .. }) if to == there), "{order:?}");
    }

    /// Another side's ship with riders, a turn from the water beside a
    /// city on the shore, is a threat to it (`carried`): its riders could
    /// land beside it, or attack it from the ship. An empty one, or one too
    /// far, is none.
    #[test]
    fn a_ship_with_riders_near_a_city_on_the_shore_threatens_it() {
        let mut rows = vec![format!("{}{}", "g".repeat(10), "w".repeat(20)); 20];
        rows[10] = format!("{}c{}", "g".repeat(9), "w".repeat(20));
        let terrain = format!("20\n30\n{}\n", rows.join("\n"));
        let units = "unit soldiers\nname Soldiers\nstrength 3\nmoves 12\nenter grass 2, city 1\n\
                     unit transport\nname Transport\nstrength 1\nmoves 12\ntravels sea\ncarries 4\nenter water 2, city 2\n";
        let cities = "city 10 9\nname Redhold\nside red\n";
        let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
        let mut game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let put = |game: &mut Game, kind: &str, hex: Hex| {
            let kind = game.map.units().kind_named(kind).unwrap();
            let id = game.map.new_unit_of(Side::Blue, kind).unwrap();
            game.map.place_unit(id, hex).unwrap();
            id
        };
        let city = Hex::new(10, 9);
        let near = Hex::new(10, 14);
        put(&mut game, "transport", near);
        assert_eq!(carried(&game, Side::Red, city), 0.0, "an empty ship");
        put(&mut game, "soldiers", near);
        put(&mut game, "soldiers", near);
        let two = carried(&game, Side::Red, city);
        assert!((two - 2.0 * worth(3, &game)).abs() < 1e-9, "{two}");
        assert!(threat(&game, Side::Red, city, &game.sight(Side::Red)) >= two);
        // Too far for a turn's sailing.
        let mut far = Game::from_scenario(Scenario {
            map: scenario::parse(&terrain, Some(units), Some(cities)).unwrap().0,
            assets: None,
            warnings: Vec::new(),
        });
        let at = Hex::new(10, 29);
        for kind in ["transport", "soldiers"] {
            put(&mut far, kind, at);
        }
        assert_eq!(carried(&far, Side::Red, city), 0.0, "too far");
    }

    /// In rounds a scout is sent on past the edge of the land its side
    /// knows, straight out, as far as the land is not seen.
    #[test]
    fn a_scout_is_sent_past_the_edge_into_the_land_not_seen() {
        let mut rows = vec!["g".repeat(30); 30];
        rows[15] = format!("{}c{}", "g".repeat(15), "g".repeat(14));
        let terrain = format!("30\n30\n{}\n", rows.join("\n"));
        let cities = "city 15 15\nname Redhold\nside red\n";
        let (map, warnings) = scenario::parse(&terrain, None, Some(cities)).unwrap();
        let game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let mut setup = crate::setup::Setup::solo(&game.map, Some(Side::Red), "passive");
        setup.fog = crate::setup::Fog::Total;
        let game = game.with_setup(setup);
        let (home, sight) = (Hex::new(15, 15), game.sight(Side::Red));
        let edge = sight.frontier(&game.map);
        assert!(!edge.is_empty(), "there is land not seen");
        for hex in edge {
            let to = beyond(&game, &sight, hex);
            assert!(!sight.knows(to) && hex.distance(to) == SCOUT_REACH, "{hex:?} to {to:?}");
            assert!(to.distance(home) > hex.distance(home), "outward: {hex:?} to {to:?}");
        }
        // With nothing unseen beside it, a hex is where it is sent.
        assert_eq!(beyond(&game, &Sight::all(), home), home);
    }

    /// A stack that goes to see more is sent past an edge only if it gets
    /// to the edge this round and its way past is by the edge (see
    /// [`outward`]): else to the edge itself, along the way it knows.
    #[test]
    fn a_stack_is_sent_past_an_edge_only_when_that_gets_it_to_the_edge() {
        let terrain = format!("30\n30\n{}\n", vec!["g".repeat(30); 30].join("\n"));
        let units = "unit soldiers\nname Soldiers\nstrength 3\nmoves 12\nenter grass 2\n";
        let (map, warnings) = scenario::parse(&terrain, Some(units), None).unwrap();
        let mut game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let here = Hex::new(13, 15);
        let kind = game.map.units().kind_named("soldiers").unwrap();
        let id = game.map.new_unit_of(Side::Red, kind).unwrap();
        game.map.place_unit(id, here).unwrap();
        let lead = game.map.units().get(id).unwrap().clone();
        // The band of land it stands on, and one to the north that it
        // knows too, joined to its own in the west; between them three
        // rows it has not seen, and to the south nothing it has.
        let known = |h: Hex| (12..=14).contains(&h.row) || h.row == 8 || (h.col <= 3 && (9..=11).contains(&h.row));
        let sight = Sight::by_hand(&game.map, &|_| true, Some(&known), Vec::new());
        // The edge to the south, a step off: what lies past it is nearest
        // by the edge, and there it is sent.
        let south = Hex::new(14, 15);
        let far = beyond(&game, &sight, south);
        assert!(!sight.knows(far) && south.distance(far) == SCOUT_REACH);
        assert_eq!(outward(&game, &sight, &lead, south), far);
        // An edge along its band that it does not get to this round (six
        // hexes are its round): the edge itself, by the way it knows.
        let along = Hex::new(14, 25);
        assert!(game.known_range(&lead, &sight).cost(along).is_none());
        assert_eq!(outward(&game, &sight, &lead, along), along);
        // The edge to the north, a step off: what lies past it is nearer
        // to the other band, which it can get to round by the west. Sent
        // past the edge it would go there, and see nothing new: the edge
        // itself.
        let north = Hex::new(12, 15);
        let far = beyond(&game, &sight, north);
        assert!(!sight.knows(far) && north.distance(far) < here.distance(far), "{far:?}");
        assert!((0..30).any(|col| Hex::new(8, col).distance(far) < north.distance(far)));
        assert_eq!(outward(&game, &sight, &lead, north), north);
    }

    /// The review (2026-11-21): the planner weighed a wounded unit as whole
    /// (wounds that last), in its stacks and in the threats it sees.
    #[test]
    fn a_wounded_unit_is_weighed_as_it_fights() {
        let terrain = format!("20\n20\n{}\n", vec!["g".repeat(20); 20].join("\n"));
        let units = "unit soldiers\nname Soldiers\nstrength 4\nmoves 12\nenter grass 2\n\
                     unit knight\nname Knight\nstrength 6\nmoves 12\nenter grass 2\n";
        let (map, warnings) = scenario::parse(&terrain, Some(units), None).unwrap();
        let mut game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let put = |game: &mut Game, side: Side, kind: &str, hex: Hex| {
            let kind = game.map.units().kind_named(kind).unwrap();
            let id = game.map.new_unit_of(side, kind).unwrap();
            game.map.place_unit(id, hex).unwrap();
            id
        };
        let mut units: Vec<UnitId> =
            (0..MAX_STACK).map(|i| put(&mut game, Side::Red, "soldiers", Hex::new(3, i as u16))).collect();
        let knight = put(&mut game, Side::Red, "knight", Hex::new(4, 4));
        units.push(knight);
        let foe = put(&mut game, Side::Blue, "knight", Hex::new(10, 11));
        let target = Hex::new(10, 10);
        let sight = game.sight(Side::Red);
        assert!(strongest_stack(&game, units.clone(), target).contains(&knight), "whole, the strongest");
        let whole = threat(&game, Side::Red, target, &sight);
        game.map.unit_mut(knight).unwrap().wounds = 1;
        game.map.unit_mut(foe).unwrap().wounds = 1;
        assert!(!strongest_stack(&game, units, target).contains(&knight), "wounded, a 3: left out");
        assert!(threat(&game, Side::Red, target, &sight) < whole, "a wounded foe is less of a threat");
    }

    /// The review (2026-11-28): a unit on its way to a ship that loads was
    /// taken for a picket or into the standing reserve, and the ship, which
    /// counted it as coming, waited for it (and for nobody else) for good.
    #[test]
    fn a_unit_bound_for_a_ship_is_neither_a_picket_nor_in_the_reserve() {
        // Under fog, past the opening: Redhold, red's capital, facing blue's
        // Bluegate; twelve militia free in the field west of it, and one on
        // the hex beside it toward Bluegate (the reserve's post), bound for
        // a transport that loads.
        let mut rows = vec!["g".repeat(30); 30];
        rows[5].replace_range(5..6, "c");
        rows[5].replace_range(19..20, "c");
        rows[5].replace_range(0..1, "w");
        let terrain = format!("30\n30\n{}\n", rows.join("\n"));
        let units = "unit militia\nname Militia\nstrength 2\nmoves 10\nenter grass 2, city 1\n\
                     unit transport\nname Transport\nstrength 1\nmoves 16\ntravels sea\ncarries 4\nenter water 2\n";
        let cities = "city 5 5\nname Redhold\nside red\ncapital red\nincome 30\ngarrison militia 8\n\
                      city 5 19\nname Bluegate\nside blue\nwalls 5\ngarrison militia 8\n";
        let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
        let game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let mut setup = crate::setup::Setup::solo(&game.map, None, "steady");
        setup.set_players("red=steady,blue=passive").unwrap();
        setup.fog = crate::setup::Fog::On;
        let mut game = game.with_setup(setup);
        let put = |game: &mut Game, kind: &str, hex: Hex| {
            let kind = game.map.units().kind_named(kind).unwrap();
            let id = game.map.new_unit_of(Side::Red, kind).unwrap();
            game.map.place_unit(id, hex).unwrap();
            id
        };
        put(&mut game, "militia", Hex::new(7, 19));
        for _ in 0..6 {
            put(&mut game, "militia", Hex::new(5, 2));
            put(&mut game, "militia", Hex::new(6, 2));
        }
        let ship = put(&mut game, "transport", Hex::new(5, 0));
        let (redhold, bluegate) = (Hex::new(5, 5), Hex::new(5, 19));
        let post = game.map.neighbours(redhold).min_by_key(|h| (h.distance(bluegate), h.row, h.col)).unwrap();
        // (The last placed, and the nearest the post: the one a picket and
        // the reserve would each take first.)
        let bound = put(&mut game, "militia", post);
        let sight = game.sight(Side::Red);
        for picket in [false, true] {
            let mut planner = Planner::new(Style { opening: 0, ..STEADY });
            planner.turn = Some((game.turn(), Side::Red));
            (planner.loading, planner.bound) = (vec![(ship, game.turn())], vec![(bound, ship)]);
            planner.seat(&game, Side::Red);
            let (staying, _) = planner.homes(&game, Side::Red, &sight).unwrap();
            let free: Vec<&Unit> = game
                .map
                .units()
                .of_side(Side::Red)
                .filter(|u| u.movement > 0 && !staying.contains(&u.id()) && !game.map.open_water(u.pos()))
                .collect();
            if picket {
                assert!(planner.patrols(&game, (Side::Red, &sight), &free).is_some(), "a picket goes out");
                assert!(planner.pickets.iter().all(|(id, _)| *id != bound), "not the one bound for the ship");
            } else {
                planner.standing_reserve(&game, (Side::Red, &sight), (&free, &staying));
                assert!(!planner.reserve.is_empty(), "a reserve stands by");
                assert!(!planner.reserve.contains(&bound), "not the one bound for the ship");
            }
        }
    }

    /// The review (2026-11-28): a soldier across the water from the capital,
    /// but near it, was taken for a picket or into the standing reserve. It
    /// could walk to neither its beat nor the reserve's post: as a picket,
    /// its city kept none (it was chosen again every turn); in the reserve,
    /// it stood where it was, kept from all else, a place short at the post.
    #[test]
    fn a_soldier_across_the_water_is_neither_a_picket_nor_in_the_reserve() {
        // Under fog, past the opening: Redhold, red's capital, facing blue's
        // Bluegate on the north shore; a strait (rows 8 and 9), and a red
        // militia on the land south of it, six hexes from Redhold.
        let mut rows = vec!["g".repeat(30); 30];
        rows[5].replace_range(5..6, "c");
        rows[5].replace_range(19..20, "c");
        rows[8] = "w".repeat(30);
        rows[9] = "w".repeat(30);
        let terrain = format!("30\n30\n{}\n", rows.join("\n"));
        let units = "unit militia\nname Militia\nstrength 2\nmoves 10\nenter grass 2, city 1\n";
        let cities = "city 5 5\nname Redhold\nside red\ncapital red\nincome 30\ngarrison militia 8\n\
                      city 5 19\nname Bluegate\nside blue\nwalls 5\ngarrison militia 8\n";
        let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
        let game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let mut setup = crate::setup::Setup::solo(&game.map, None, "steady");
        setup.set_players("red=steady,blue=passive").unwrap();
        setup.fog = crate::setup::Fog::On;
        let mut game = game.with_setup(setup);
        let put = |game: &mut Game, hex: Hex| {
            let kind = game.map.units().kind_named("militia").unwrap();
            let id = game.map.new_unit_of(Side::Red, kind).unwrap();
            game.map.place_unit(id, hex).unwrap();
            id
        };
        put(&mut game, Hex::new(7, 19));
        // (Far off on the north shore: soldiers enough for a reserve of three.)
        for _ in 0..8 {
            put(&mut game, Hex::new(0, 28));
        }
        // (The last placed: the one a picket would be chosen as.)
        let across = put(&mut game, Hex::new(11, 5));
        let sight = game.sight(Side::Red);
        for picket in [false, true] {
            let mut planner = Planner::new(Style { opening: 0, ..STEADY });
            planner.turn = Some((game.turn(), Side::Red));
            planner.seat(&game, Side::Red);
            let (staying, _) = planner.homes(&game, Side::Red, &sight).unwrap();
            let free: Vec<&Unit> = game.map.units().of_side(Side::Red).filter(|u| !staying.contains(&u.id())).collect();
            if picket {
                assert!(planner.patrols(&game, (Side::Red, &sight), &free).is_some(), "a picket goes out");
                assert!(planner.pickets.iter().all(|(id, _)| *id != across), "not the one across the water");
            } else {
                planner.standing_reserve(&game, (Side::Red, &sight), (&free, &staying));
                assert!(!planner.reserve.is_empty(), "a reserve stands by");
                assert!(!planner.reserve.contains(&across), "not the one across the water");
            }
        }
    }

    /// The review (2026-11-28): under total fog its scout, the fastest, was
    /// the one a picket is chosen as; once on patrol it was still its
    /// scout, and nobody went to see more for as long as it lived.
    #[test]
    fn a_scout_made_a_picket_is_a_scout_no_more() {
        for mode in [crate::setup::Mode::Turns, crate::setup::Mode::Rounds] {
            let mut rows = vec!["g".repeat(30); 30];
            rows[5].replace_range(5..6, "c");
            rows[5].replace_range(19..20, "c");
            let terrain = format!("30\n30\n{}\n", rows.join("\n"));
            let units = "unit militia\nname Militia\nstrength 2\nmoves 10\nenter grass 2, city 1\n\
                         unit riders\nname Riders\nstrength 2\nmoves 20\nenter grass 2, city 1\n";
            let cities = "city 5 5\nname Redhold\nside red\ncapital red\nincome 30\ngarrison militia 8\n\
                          city 5 19\nname Bluegate\nside blue\nwalls 5\ngarrison militia 8\n";
            let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
            let game = Game::from_scenario(Scenario { map, assets: None, warnings });
            let mut setup = crate::setup::Setup::solo(&game.map, None, "steady");
            setup.set_players("red=steady,blue=passive").unwrap();
            (setup.fog, setup.mode) = (crate::setup::Fog::Total, mode);
            let mut game = game.with_setup(setup);
            let put = |game: &mut Game, kind: &str, hex: Hex| {
                let kind = game.map.units().kind_named(kind).unwrap();
                let id = game.map.new_unit_of(Side::Red, kind).unwrap();
                game.map.place_unit(id, hex).unwrap();
                id
            };
            // (One of red's beside Bluegate: it knows where it is.)
            put(&mut game, "militia", Hex::new(7, 19));
            for _ in 0..4 {
                put(&mut game, "militia", Hex::new(5, 3));
            }
            let riders = put(&mut game, "riders", Hex::new(5, 7));
            let redhold = Hex::new(5, 5);
            let beat = vec![Hex::new(3, 7), Hex::new(7, 7)];
            game.apply(Order::Patrol { units: vec![riders], waypoints: beat.clone(), attack: None }).unwrap();
            let mut planner = Planner::new(Style { opening: 0, ..STEADY });
            (planner.scout, planner.pickets) = (Some(riders), vec![(riders, (redhold, beat))]);
            for _ in 0..30 {
                let order = crate::agents::Agent::next_order(&mut planner, &game.view_for(Side::Red), Side::Red);
                if order == Order::EndTurn {
                    break;
                }
                if let Err(why) = game.apply(order.clone()) {
                    crate::agents::Agent::refused(&mut planner, &order, &why);
                }
            }
            assert!(planner.pickets.iter().any(|(id, _)| *id == riders), "{mode:?}: still a picket");
            assert!(planner.scout.is_some_and(|id| id != riders), "{mode:?}: another scouts ({:?})", planner.scout);
        }
    }
}
