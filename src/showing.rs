//! What the screen shows happening (the owner's word, 2026-11-21: "when
//! units move the player should see them moving and visibility opening up
//! ... not super slow"; the other sides' too, those the player can see,
//! with the map on the action; and the battles the player's side is in,
//! played out in their window). The game's state changes at once; this is
//! the screen's: the stacks that went, drawn going along their ways one
//! after the other, the battles in their turn among them, and, as the
//! person's own stacks go, the land they come to see.
//!
//! Pure: it is told the time, and says what is where. Not a port: the C++
//! had one unit and no turns.

use std::collections::VecDeque;

use crate::game::Sight;
use crate::render::Moving;
use crate::state::{CityId, Hex, Map, Side, UnitId};
use crate::view::MapView;

/// How long a stack takes from one hex to the next, in ms; and how long a
/// whole way takes at most (a long one goes faster).
pub const STEP_MS: u64 = 120;
pub const WAY_MS: u64 = 1500;
/// How long a battle the person at the screen has no window for (the
/// others' that they see) flashes on its hex.
pub const CLASH_MS: u64 = 500;

/// A stack that went: its units, its side, its way (the first hex where
/// it was, the last where it went), and whether it is the person's at the
/// screen (as it goes, they see what it sees), and how far it sees
/// (`Game::sight_of`: a flyer as far as a city).
#[derive(Clone, Debug, PartialEq)]
pub struct Going {
    pub units: Vec<UnitId>,
    pub side: Side,
    pub way: Vec<Hex>,
    pub own: bool,
    pub reach: u32,
}

impl Going {
    /// How long each step takes.
    fn step_ms(&self) -> u64 {
        let steps = self.steps().max(1);
        STEP_MS.min(WAY_MS / steps)
    }

    fn steps(&self) -> u64 {
        self.way.len().saturating_sub(1) as u64
    }

    fn length_ms(&self) -> u64 {
        self.steps() * self.step_ms()
    }

    /// Where it is `elapsed` ms after it set off, its whole way taking
    /// `length` ms: the hex it last left (an index into the way) and how
    /// far it is on to the next (0 to 1).
    fn at(&self, elapsed: u64, length: u64) -> (usize, f32) {
        let last = self.way.len().saturating_sub(1);
        if last == 0 || elapsed >= length {
            return (last, 0.0);
        }
        // (In thousandths of a step.)
        let along = elapsed * self.steps() * 1000 / length.max(1);
        ((along / 1000) as usize, (along % 1000) as f32 / 1000.0)
    }
}

/// How long a thing shown takes, in ms: a stack, its way; stacks going
/// together, as long as the one with the longest way, and every one of
/// them takes that long (in rounds, a beat of the round: who goes faster
/// gets farther in it); a battle, as long as its window says.
fn length_ms(shown: &Shown) -> u64 {
    goings(shown).iter().map(Going::length_ms).max().unwrap_or(0)
}

/// What is shown, one after the other.
#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    Going(Going),
    /// Stacks going at the same time (in rounds: a beat of the round that
    /// plays out): they all take as long as the one that goes farthest, so
    /// the faster ones are seen to be faster.
    Together(Vec<Going>),
    /// The battle of the history's record: played out in its window.
    Battle(usize),
    /// The battle of the history's record, of sides the person at the screen
    /// is not (or told in no window): its hex flashes (`CLASH_MS`).
    Clash(usize),
    /// A city taken from `from`, at this point of what is shown: until then
    /// it is shown as `from`'s (the owner, 2026-12-09: a neutral city took
    /// its new holder's color before the stack that took it got there).
    /// Takes no time. `walls`: its walls before, if they fell a level in
    /// the taking.
    Taken {
        city: CityId,
        from: Side,
        walls: Option<u32>,
    },
}

/// A city whose taking is still to be shown: who held it, and its walls
/// before, if they fell ([`Shown::Taken`]).
pub type Taking = (CityId, Side, Option<u32>);

/// What was shown with each attack in its order (turns: the battle, then
/// the winners going all the way into the hex) as it is to be seen: the
/// attackers go up to the hex beside it, the battle is fought there, and
/// then the winners step in (the owner's word, 2026-11-30: "The battle
/// screen often open before units move which is confusing"). `at` says
/// where each battle was fought and who attacked, `None` for one it does
/// not know: only the attackers' stacks are taken for it (another that
/// went into the hex after it, by an order of its own, goes as it went).
/// Attackers sent from several hexes go up together and step in together
/// (the others went in after the battle, the first alone going up to it).
/// `up` says how the attackers went up to the hex, all of them, from where
/// they stood, those who fell in it too (none if they stood beside it):
/// those who won and those who lost alike, or the ones to fall stayed
/// behind, a clue to how it went (the owner, 2026-12-09); an attack that
/// lost has no winners going in. Without it (nothing kept from before the
/// battle), the winners' own ways up.
pub fn approach(
    shown: Vec<Shown>,
    at: &dyn Fn(usize) -> Option<(Hex, Vec<UnitId>)>,
    up: &dyn Fn(usize) -> Vec<Going>,
) -> Vec<Shown> {
    let mut out: Vec<Shown> = Vec::with_capacity(shown.len());
    let mut shown = shown.into_iter().peekable();
    while let Some(next) = shown.next() {
        let (Shown::Battle(record) | Shown::Clash(record)) = next else {
            out.push(next);
            continue;
        };
        let fought = at(record);
        let into = |s: &Shown| match (s, &fought) {
            (Shown::Going(g), Some((hex, attackers))) => {
                g.way.len() > 1 && g.way.last() == Some(hex) && g.units.iter().any(|u| attackers.contains(u))
            }
            _ => false,
        };
        let mut ins: Vec<Going> = Vec::new();
        while let Some(Shown::Going(going)) = shown.next_if(into) {
            ins.push(going);
        }
        let all = up(record);
        let ups: Vec<Going> = if all.is_empty() {
            let up = |g: &Going| Going { way: g.way[..g.way.len() - 1].to_vec(), ..g.clone() };
            ins.iter().filter(|g| g.way.len() > 2).map(up).collect()
        } else {
            all.into_iter().filter(|g| g.way.len() > 1).collect()
        };
        let steps = ins.into_iter().map(|g| Going { way: g.way[g.way.len() - 2..].to_vec(), ..g });
        out.extend(at_once(ups));
        out.push(next);
        out.extend(at_once(steps.collect()));
    }
    out
}

/// A unit that went `way`, joined to the stack shown going with it, if
/// there is one (the units of a stack went together, one event each): the
/// last thing shown, or, with stacks sent from several hexes in turn, one
/// a little before it, back over those going where it went, no farther
/// than one it is in already (a unit that went there, back and there
/// again went three times, the review, 2026-12-09). False: it goes as a
/// stack of its own.
pub fn join(shown: &mut [Shown], unit: UnitId, way: &[Hex], reach: u32) -> bool {
    let mut stacks = shown.iter_mut().rev().map_while(|s| match s {
        Shown::Going(going) if going.way.last() == way.last() && !going.units.contains(&unit) => Some(going),
        _ => None,
    });
    let Some(going) = stacks.find(|g| g.way == way && g.side == unit.side) else { return false };
    going.units.push(unit);
    going.reach = going.reach.max(reach);
    true
}

/// What is shown, less the stacks going that nothing would draw: gone
/// from the game (`alive` says who is not) with no battle after them, on
/// whose map they would be (attackers who won at sea and drowned once in;
/// the screen waited on an empty way, the review, 2026-12-09). Those that
/// went and fell in a battle after it are kept.
pub fn drawable(shown: Vec<Shown>, alive: &dyn Fn(UnitId) -> bool) -> Vec<Shown> {
    let last_battle = shown.iter().rposition(|s| matches!(s, Shown::Battle(_) | Shown::Clash(_)));
    let seen = |g: &Going| g.units.iter().any(|id| alive(*id));
    let mut out = Vec::with_capacity(shown.len());
    for (i, next) in shown.into_iter().enumerate() {
        let kept = match next {
            _ if last_battle.is_some_and(|b| i < b) => Some(next),
            Shown::Going(going) => seen(&going).then_some(Shown::Going(going)),
            Shown::Together(all) => at_once(all.into_iter().filter(|g| seen(g)).collect()),
            other => Some(other),
        };
        out.extend(kept);
    }
    out
}

/// Stacks shown going at the same time: none, one, or several together.
fn at_once(mut goings: Vec<Going>) -> Option<Shown> {
    match goings.len() {
        0 => None,
        1 => goings.pop().map(Shown::Going),
        _ => Some(Shown::Together(goings)),
    }
}

/// A way from `from` to beside `to` on a map of `rows` x `cols`, a hex at a
/// time to the neighbour nearest it (the first of them in a tie): for a
/// stack shown going up to a battle it lost, whose way the game does not
/// keep. `[from]` if it is beside it already.
pub fn way_up(from: Hex, to: Hex, (rows, cols): (u16, u16)) -> Vec<Hex> {
    let mut way = vec![from];
    let mut at = from;
    while at.distance(to) > 1 && way.len() < 64 {
        let Some(next) = at.neighbours(rows, cols).min_by_key(|h| h.distance(to)) else { break };
        if next.distance(to) >= at.distance(to) {
            break;
        }
        way.push(next);
        at = next;
    }
    way
}

/// The ways of stacks going together, a way each.
pub type Ways = Vec<Vec<Hex>>;

/// What the screen shows now (`Showing::tick`).
#[derive(Clone, Debug, PartialEq)]
pub enum Now {
    /// Nothing.
    Idle,
    /// A stack going; the way, if it has just set off (for the screen to
    /// bring it into view).
    Going(Option<Vec<Hex>>),
    /// Stacks going together; their ways, if they have just set off: the
    /// person's own stacks', and the others'.
    Together(Option<(Ways, Ways)>),
    /// A battle, until the screen says it is over (`Showing::battle_over`);
    /// true the first time (to open its window).
    Battle(usize, bool),
    /// Another's battle flashing on its hex; true the first time.
    Clash(usize, bool),
}

/// The stacks a thing shown has going: one, several together, or none (a
/// battle).
fn goings(shown: &Shown) -> &[Going] {
    match shown {
        Shown::Going(going) => std::slice::from_ref(going),
        Shown::Together(all) => all,
        Shown::Battle(_) | Shown::Clash(_) | Shown::Taken { .. } => &[],
    }
}

/// What happened in a beat of a round (rounds), stacks going and battles
/// in their order, as it is shown: the stacks that went between two
/// battles go at the same time, each all the steps it took (its way goes
/// on); units that took a step with others and then more by themselves
/// (two stacks that left a hex by the same step, one of them faster) are a
/// stack of their own from the start; and who went on in another stack
/// altogether goes after.
pub fn beats(shown: Vec<Shown>) -> Vec<Shown> {
    let mut beats: Vec<Shown> = Vec::new();
    // (A city taken in a beat changes hands once the beat has been shown.)
    let mut taken: Vec<Shown> = Vec::new();
    for next in shown {
        let going = match next {
            Shown::Going(going) => going,
            Shown::Taken { .. } => {
                taken.push(next);
                continue;
            }
            other => {
                beats.append(&mut taken);
                beats.push(other);
                continue;
            }
        };
        let Some(Shown::Together(all)) = beats.last_mut() else {
            beats.append(&mut taken);
            beats.push(Shown::Together(vec![going]));
            continue;
        };
        let from = going.way.first().copied();
        let within = |g: &Going| g.way.last().copied() == from && going.units.iter().all(|u| g.units.contains(u));
        match all.iter().position(within) {
            Some(i) if all[i].units.len() == going.units.len() => {
                all[i].way.extend(going.way.iter().skip(1).copied());
            }
            Some(i) => {
                all[i].units.retain(|u| !going.units.contains(u));
                let way = all[i].way.iter().copied().chain(going.way.iter().skip(1).copied()).collect();
                all.push(Going { way, ..going });
            }
            None if all.iter().any(|g| g.units.iter().any(|u| going.units.contains(u))) => {
                beats.append(&mut taken);
                beats.push(Shown::Together(vec![going]));
            }
            None => all.push(going),
        }
    }
    beats.append(&mut taken);
    beats
}

/// The stacks and battles to be shown, and the one shown now.
#[derive(Clone, Debug, Default)]
pub struct Showing {
    queue: VecDeque<Shown>,
    /// What is shown now, and when it began.
    current: Option<(Shown, u64)>,
    /// What the person at the screen knew before what is shown happened;
    /// and the hexes their stacks shown so far have been to.
    before: Option<Sight>,
    reached: Vec<(Hex, u32)>,
    /// The stacks that went up to a battle shown next (`approach`): they
    /// stay where they got to while the battle is in its window.
    parked: Vec<Going>,
}

impl Showing {
    /// True with nothing to show.
    pub fn is_idle(&self) -> bool {
        self.current.is_none() && self.queue.is_empty()
    }

    /// Show `shown` after what is to be shown already. `before`: what the
    /// person at the screen knew before it happened (kept from the first of
    /// a run of moves shown).
    pub fn push(&mut self, shown: Shown, before: &Sight) {
        if self.before.is_none() {
            self.before = Some(before.clone());
            self.reached.clear();
        }
        self.queue.push_back(shown);
    }

    /// The moves still to be shown are where they went (the person gave an
    /// order); the battles to be shown are still to be.
    pub fn finish_moves(&mut self) {
        self.queue.retain(|shown| matches!(shown, Shown::Battle(_) | Shown::Clash(_)));
        if matches!(self.current, Some((Shown::Going(_) | Shown::Together(_), _))) {
            self.current = None;
        }
        self.before = None;
        self.reached.clear();
        self.parked.clear();
    }

    /// True if the next thing to show is a battle (nothing shown now).
    pub fn battle_first(&self) -> bool {
        self.current.is_none() && matches!(self.queue.front(), Some(Shown::Battle(_)))
    }

    /// The record of the first battle still to be shown, or shown now.
    pub fn next_battle(&self) -> Option<usize> {
        let current = self.current.iter().map(|(shown, _)| shown);
        current.chain(&self.queue).find_map(|shown| match shown {
            Shown::Battle(record) | Shown::Clash(record) => Some(*record),
            _ => None,
        })
    }

    /// The records of the battles still to be shown (or shown now), in
    /// their order: those of an empty city taken among them.
    pub fn battles_ahead(&self) -> Vec<usize> {
        let current = self.current.iter().map(|(shown, _)| shown);
        let records = current.chain(&self.queue).filter_map(|shown| match shown {
            Shown::Battle(record) | Shown::Clash(record) => Some(*record),
            _ => None,
        });
        records.collect()
    }

    /// The cities taken whose taking is still to be shown, each as it was
    /// until then (the first time, taken more than once).
    pub fn taking(&self) -> Vec<Taking> {
        let current = self.current.iter().map(|(shown, _)| shown);
        let mut taking: Vec<Taking> = Vec::new();
        for shown in current.chain(&self.queue) {
            if let Shown::Taken { city, from, walls } = shown
                && !taking.iter().any(|(c, ..)| c == city)
            {
                taking.push((*city, *from, *walls));
            }
        }
        taking
    }

    /// True if `unit` is shown going, or is still to be.
    pub fn goes(&self, unit: UnitId) -> bool {
        let current = self.current.iter().map(|(shown, _)| shown);
        current.chain(&self.queue).flat_map(goings).any(|going| going.units.contains(&unit))
    }

    /// True while what the person is shown to know is not what they know
    /// (`sight`).
    pub fn has_sight(&self) -> bool {
        self.before.is_some()
    }

    /// Show nothing more: everything is where it is.
    pub fn clear(&mut self) {
        self.queue.clear();
        self.current = None;
        self.before = None;
        self.reached.clear();
        self.parked.clear();
    }

    /// What is shown at `now_ms`: a stack that has got where it went makes
    /// way for the next thing; a battle waits for `battle_over`.
    pub fn tick(&mut self, now_ms: u64) -> Now {
        let mut started = false;
        loop {
            match &self.current {
                None => match self.queue.pop_front() {
                    None => {
                        self.clear();
                        return Now::Idle;
                    }
                    Some(shown) => {
                        self.current = Some((shown, now_ms));
                        started = true;
                    }
                },
                Some((Shown::Going(going), since)) => {
                    if now_ms.saturating_sub(*since) < going.length_ms() {
                        return Now::Going(started.then(|| going.way.clone()));
                    }
                    if going.own {
                        self.reached.extend(going.way.iter().map(|h| (*h, going.reach)));
                    }
                    // (Up to a battle: it stays there while that is shown.)
                    if matches!(self.queue.front(), Some(Shown::Battle(_) | Shown::Clash(_))) {
                        self.parked = vec![going.clone()];
                    }
                    self.current = None;
                }
                Some((Shown::Together(all), since)) => {
                    let length = all.iter().map(Going::length_ms).max().unwrap_or(0);
                    if now_ms.saturating_sub(*since) < length {
                        let ways = |own: bool| all.iter().filter(|g| g.own == own).map(|g| g.way.clone()).collect();
                        return Now::Together(started.then(|| (ways(true), ways(false))));
                    }
                    let own = all.iter().filter(|g| g.own).flat_map(|g| g.way.iter().map(|h| (*h, g.reach)));
                    self.reached.extend(own);
                    if matches!(self.queue.front(), Some(Shown::Battle(_) | Shown::Clash(_))) {
                        self.parked = all.clone();
                    }
                    self.current = None;
                }
                Some((Shown::Battle(record), _)) => return Now::Battle(*record, started),
                Some((Shown::Taken { .. }, _)) => self.current = None,
                Some((Shown::Clash(record), since)) => {
                    if now_ms.saturating_sub(*since) < CLASH_MS {
                        return Now::Clash(*record, started);
                    }
                    self.current = None;
                    self.parked.clear();
                }
            }
        }
    }

    /// The battle shown now has been played out: on to the next thing.
    pub fn battle_over(&mut self) {
        if matches!(self.current, Some((Shown::Battle(_), _))) {
            self.current = None;
            self.parked.clear();
        }
    }

    /// The stacks shown going, at `now_ms`, as `view` shows them: the one
    /// going, where it is on its way; and those still to go, where they set
    /// off from. (A unit goes with the first of them it is in.)
    pub fn moving(&self, map: &Map, view: &MapView, now_ms: u64) -> Vec<Moving> {
        let mut drawn: Vec<UnitId> = Vec::new();
        let mut out = Vec::new();
        // The stacks that went up to the battle shown now, where they got to.
        for going in &self.parked {
            let units: Vec<UnitId> = going.units.iter().copied().filter(|id| map.units().get(*id).is_some()).collect();
            if let (Some(hex), false) = (going.way.last().copied(), units.is_empty()) {
                drawn.extend(units.iter().copied());
                out.push(Moving { units, at: view.hex_center(hex), hex });
            }
        }
        let current = self.current.iter().map(|(shown, since)| (shown, Some(*since)));
        let all = current.chain(self.queue.iter().map(|shown| (shown, None)));
        let each = all.flat_map(|(shown, since)| goings(shown).iter().map(move |g| (g, since, length_ms(shown))));
        for (going, since, length) in each {
            let units: Vec<UnitId> = going
                .units
                .iter()
                .copied()
                .filter(|id| !drawn.contains(id) && map.units().get(*id).is_some())
                .collect();
            if units.is_empty() || going.way.is_empty() {
                continue;
            }
            drawn.extend(units.iter().copied());
            let (i, along) = since.map_or((0, 0.0), |since| going.at(now_ms.saturating_sub(since), length));
            let from = view.hex_center(going.way[i]);
            let next = going.way.get(i + 1).copied().unwrap_or(going.way[i]);
            let to = view.hex_center(next);
            let at = [from[0] + (to[0] - from[0]) * along, from[1] + (to[1] - from[1]) * along];
            let hex = if along < 0.5 { going.way[i] } else { next };
            out.push(Moving { units, at, hex });
        }
        out
    }

    /// The hexes the person's own stacks have been to so far, at `now_ms`.
    fn opened(&self, now_ms: u64) -> Vec<(Hex, u32)> {
        let mut opened = self.reached.clone();
        if let Some((shown, since)) = &self.current {
            for going in goings(shown).iter().filter(|g| g.own) {
                let (i, _) = going.at(now_ms.saturating_sub(*since), length_ms(shown));
                opened.extend(going.way.iter().take(i + 1).map(|h| (*h, going.reach)));
            }
        }
        opened
    }

    /// How many hexes the person's stacks have been to (what is seen changes
    /// with it).
    pub fn opened_count(&self, now_ms: u64) -> usize {
        self.opened(now_ms).len()
    }

    /// Where the person's own stacks shown going are at `now_ms`: the one
    /// going, the hex it is on; those still to go, where they set off from.
    fn stands(&self, now_ms: u64) -> Vec<(Hex, u32)> {
        let mut stands = Vec::new();
        let current = self.current.iter().map(|(shown, since)| (shown, Some(*since)));
        let all = current.chain(self.queue.iter().map(|shown| (shown, None)));
        let each = all.flat_map(|(shown, since)| goings(shown).iter().map(move |g| (g, since, length_ms(shown))));
        for (going, since, length) in each {
            if !going.own || going.way.is_empty() {
                continue;
            }
            let (i, along) = since.map_or((0, 0.0), |since| going.at(now_ms.saturating_sub(since), length));
            stands.push((going.way[i], going.reach));
            // (Between two hexes it sees from both.)
            if along > 0.0 {
                stands.extend(going.way.get(i + 1).map(|h| (*h, going.reach)));
            }
        }
        stands
    }

    /// What the person at the screen is shown to know at `now_ms`, `after`
    /// being what they know now: the land their stacks have come to see so
    /// far opens, and what a stack sees goes with it (the owner's word,
    /// 2026-11-22: "only see what the unit can see at the time and leave
    /// ghosts"): what it has passed is seen no longer. (`None`: as `after`,
    /// nothing being shown.)
    pub fn sight(&self, after: &Sight, now_ms: u64) -> Option<Sight> {
        let before = self.before.as_ref()?;
        let (opened, stands) = (self.opened(now_ms), self.stands(now_ms));
        let within = |hexes: &[(Hex, u32)], hex: Hex| hexes.iter().any(|(o, reach)| o.distance(hex) <= *reach);
        Some(before.opening(after, &|hex| within(&opened, hex), &|hex| within(&stands, hex)))
    }
}

/// Where the view goes to show a stack going along `way`, as `sight` sees
/// it: the middle of the hexes of it that are seen; nowhere if none is (a
/// view that went to the middle of a way in the fog showed where the stack
/// went, the review, 2026-11-29).
pub fn view_on(way: &[Hex], sight: &Sight) -> Option<Hex> {
    let seen: Vec<Hex> = way.iter().copied().filter(|h| sight.sees(*h)).collect();
    seen.get(seen.len() / 2).copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::UNIT_SIGHT;

    fn going(way: &[(u16, u16)]) -> Going {
        let units = vec![UnitId { side: Side::Red, index: 0, generation: 0 }];
        let way = way.iter().map(|(r, c)| Hex::new(*r, *c)).collect();
        Going { units, side: Side::Red, way, own: true, reach: UNIT_SIGHT }
    }

    /// An attack that lost: its attackers go up to the hex from where they
    /// stood (a way `lost` gives), then the battle, and nothing after; a
    /// battle of others' (a clash) the same.
    #[test]
    fn a_lost_attack_goes_up_from_where_they_stood() {
        let at = |_: usize| Some((Hex::new(5, 9), going(&[]).units));
        let up = going(&[(5, 5), (5, 6), (5, 7), (5, 8)]);
        let lost = |_: usize| vec![up.clone()];
        assert_eq!(approach(vec![Shown::Battle(3)], &at, &lost), [Shown::Going(up.clone()), Shown::Battle(3)]);
        assert_eq!(approach(vec![Shown::Clash(3)], &at, &lost), [Shown::Going(up.clone()), Shown::Clash(3)]);
        // From beside it: nothing before.
        let beside = |_: usize| vec![going(&[(5, 8)])];
        assert_eq!(approach(vec![Shown::Clash(3)], &at, &beside), [Shown::Clash(3)]);
        // A clash flashes a while, the stack waiting by it, then goes.
        let mut showing = Showing::default();
        for s in approach(vec![Shown::Clash(3)], &at, &lost) {
            showing.push(s, &Sight::all());
        }
        assert!(matches!(showing.tick(0), Now::Going(_)));
        assert!(matches!(showing.tick(5_000), Now::Clash(3, true)));
        assert!(matches!(showing.tick(5_000 + CLASH_MS / 2), Now::Clash(3, false)));
        assert_eq!(showing.next_battle(), Some(3));
        assert!(matches!(showing.tick(5_000 + CLASH_MS + 1), Now::Idle));
    }

    /// The units of a stack join it, one event each; those sent from
    /// several hexes in turn each join those that went their way; a unit
    /// that went there, back and there again goes three times.
    #[test]
    fn a_unit_joins_the_stack_it_went_with() {
        let unit = |index| UnitId { side: Side::Red, index, generation: 0 };
        let (there, back) = (going(&[(5, 5), (5, 6)]), going(&[(5, 6), (5, 5)]));
        let from_north = going(&[(3, 6), (4, 6), (5, 6)]);
        let mut shown = vec![Shown::Going(there.clone()), Shown::Going(from_north.clone())];
        assert!(join(&mut shown, unit(1), &there.way, 0), "the first stack, a little before");
        assert!(join(&mut shown, unit(2), &from_north.way, 0));
        let units: Vec<Vec<UnitId>> = shown.iter().flat_map(goings).map(|g| g.units.clone()).collect();
        assert_eq!(units, [vec![unit(0), unit(1)], vec![unit(0), unit(2)]]);
        let mut shown = vec![Shown::Going(there.clone()), Shown::Going(back.clone())];
        assert!(!join(&mut shown, unit(0), &there.way, 0), "there again: a third time");
        let mut shown = vec![Shown::Going(there.clone()), Shown::Battle(1)];
        assert!(!join(&mut shown, unit(1), &there.way, 0), "not over a battle");
        let mut shown = vec![Shown::Going(there.clone())];
        assert!(!join(&mut shown, UnitId { side: Side::Blue, index: 1, generation: 0 }, &there.way, 0), "another side");
    }

    /// A stack gone from the game is shown going only before a battle (on
    /// whose map it is drawn); after the last, nothing would draw it.
    #[test]
    fn a_stack_gone_is_shown_only_before_a_battle() {
        let (gone, here) = (going(&[(5, 5), (5, 6)]), going(&[(1, 1), (1, 2)]));
        let here = Going { units: vec![UnitId { side: Side::Red, index: 4, generation: 0 }], ..here };
        let alive = |id: UnitId| id.index == 4;
        let shown = vec![Shown::Going(gone.clone()), Shown::Battle(1), Shown::Going(gone.clone())];
        assert_eq!(drawable(shown, &alive), [Shown::Going(gone.clone()), Shown::Battle(1)]);
        let shown = vec![Shown::Together(vec![gone.clone(), here.clone()]), Shown::Going(gone)];
        assert_eq!(drawable(shown, &alive), [Shown::Going(here)]);
    }

    /// The way up to a battle the game kept no way of: a hex at a time,
    /// nearer each step, to beside it.
    #[test]
    fn the_way_up_goes_to_beside_the_hex() {
        let way = way_up(Hex::new(2, 2), Hex::new(10, 9), (20, 20));
        assert_eq!(way[0], Hex::new(2, 2));
        assert_eq!(way.last().unwrap().distance(Hex::new(10, 9)), 1);
        assert!(way.windows(2).all(|w| w[0].distance(w[1]) == 1));
        assert_eq!(way.len() as u32, Hex::new(2, 2).distance(Hex::new(10, 9)));
        assert_eq!(way_up(Hex::new(5, 8), Hex::new(5, 9), (20, 20)), [Hex::new(5, 8)]);
    }

    /// An attack's battle, then its winners all the way into the hex: up
    /// to the hex beside it, the battle, the last step. A battle with no
    /// winners going in, or whose stack went from beside it, as it was.
    #[test]
    fn an_attack_goes_up_to_its_battle_and_then_in() {
        let at = |_: usize| Some((Hex::new(5, 9), going(&[]).units));
        let into = going(&[(5, 5), (5, 6), (5, 7), (5, 8), (5, 9)]);
        let shown = approach(vec![Shown::Battle(3), Shown::Going(into.clone())], &at, &|_| Vec::new());
        let up = Going { way: into.way[..4].to_vec(), ..into.clone() };
        let step = Going { way: into.way[3..].to_vec(), ..into.clone() };
        assert_eq!(shown, [Shown::Going(up.clone()), Shown::Battle(3), Shown::Going(step)]);
        // From beside it: nothing before the battle.
        let beside = going(&[(5, 8), (5, 9)]);
        let shown = approach(vec![Shown::Battle(3), Shown::Going(beside.clone())], &at, &|_| Vec::new());
        assert_eq!(shown, [Shown::Battle(3), Shown::Going(beside)]);
        // Lost (nobody goes in), or the next stack goes elsewhere.
        let elsewhere = going(&[(1, 1), (1, 2), (1, 3)]);
        let shown = approach(vec![Shown::Battle(3), Shown::Going(elsewhere.clone())], &at, &|_| Vec::new());
        assert_eq!(shown, [Shown::Battle(3), Shown::Going(elsewhere)]);
        // Another stack that went into the hex after it, by an order of its
        // own (none of the attackers): as it went, after the battle; the
        // attack, lost, going up from where it stood (the review,
        // 2026-12-09: it was taken for the winners).
        let other = Going { units: vec![UnitId { side: Side::Red, index: 7, generation: 0 }], ..into.clone() };
        let lost = |_: usize| vec![up.clone()];
        let shown = approach(vec![Shown::Battle(3), Shown::Going(other.clone())], &at, &lost);
        assert_eq!(shown, [Shown::Going(up.clone()), Shown::Battle(3), Shown::Going(other)]);
        // Won, with attackers who fell: all of them go up (as `up` says),
        // the winners alone step in.
        let fell = UnitId { side: Side::Red, index: 9, generation: 0 };
        let all = Going { units: vec![into.units[0], fell], ..up.clone() };
        let ups = |_: usize| vec![all.clone()];
        let shown = approach(vec![Shown::Battle(3), Shown::Going(into.clone())], &at, &ups);
        let step = Going { way: into.way[3..].to_vec(), ..into.clone() };
        assert_eq!(shown, [Shown::Going(all.clone()), Shown::Battle(3), Shown::Going(step)]);
        // While the battle is shown, the stack waits where it went up to;
        // once it is over, it steps in.
        let mut showing = Showing::default();
        for s in approach(vec![Shown::Battle(3), Shown::Going(into.clone())], &at, &|_| Vec::new()) {
            showing.push(s, &Sight::all());
        }
        assert_eq!(showing.next_battle(), Some(3));
        assert!(matches!(showing.tick(0), Now::Going(_)));
        assert!(matches!(showing.tick(10_000), Now::Battle(3, true)));
        let mut map = Map::new(20, 20, crate::state::TileType::Grass).unwrap();
        let cost = map.acquire_move_cost(crate::state::MoveCost { grass: 1, ..Default::default() });
        let unit = map.new_unit(Side::Red, "Soldiers", 0, 1, 5, cost);
        map.place_unit(unit, Hex::new(5, 9)).unwrap();
        let view = MapView::new(20, 20, Hex::new(5, 7));
        let units = vec![unit];
        let showing_with = |s: &Showing| -> Vec<Hex> { s.moving(&map, &view, 10_000).iter().map(|m| m.hex).collect() };
        let mut showing2 = Showing::default();
        let into2 = Going { units: units.clone(), ..into.clone() };
        let at2 = |_: usize| Some((Hex::new(5, 9), units.clone()));
        for s in approach(vec![Shown::Battle(3), Shown::Going(into2)], &at2, &|_| Vec::new()) {
            showing2.push(s, &Sight::all());
        }
        showing2.tick(0);
        showing2.tick(10_000);
        assert_eq!(showing_with(&showing2), [Hex::new(5, 8)], "waiting beside it");
        showing2.battle_over();
        assert_eq!(showing2.next_battle(), None);
        assert!(matches!(showing2.tick(10_000), Now::Going(_)));
        assert_eq!(showing_with(&showing2), [Hex::new(5, 8)], "stepping in");
    }

    #[test]
    fn a_stack_goes_a_hex_at_a_time_then_the_next_thing_and_a_battle_waits() {
        let mut showing = Showing::default();
        let way = [(5, 5), (5, 6), (5, 7)];
        showing.push(Shown::Going(going(&way)), &Sight::all());
        showing.push(Shown::Battle(3), &Sight::all());
        let set_off = showing.tick(1000);
        assert_eq!(set_off, Now::Going(Some(going(&way).way)));
        assert_eq!(showing.tick(1000 + STEP_MS), Now::Going(None));
        assert_eq!(showing.opened_count(1000 + STEP_MS), 2, "two hexes reached");
        assert_eq!(showing.tick(1000 + 2 * STEP_MS), Now::Battle(3, true));
        assert_eq!(showing.tick(9000), Now::Battle(3, false), "until it is over");
        showing.battle_over();
        assert_eq!(showing.tick(9000), Now::Idle);
        assert!(showing.is_idle());
    }

    #[test]
    fn a_unit_goes_until_it_is_shown_there() {
        let mut showing = Showing::default();
        let g = going(&[(5, 5), (5, 6)]);
        let (unit, other) = (g.units[0], UnitId { side: Side::Red, index: 1, generation: 0 });
        assert!(!showing.goes(unit));
        showing.push(Shown::Going(g), &Sight::all());
        assert!(showing.goes(unit), "still to go");
        assert!(!showing.goes(other));
        showing.tick(1000);
        assert!(showing.goes(unit), "on its way");
        showing.tick(1000 + STEP_MS);
        assert!(!showing.goes(unit), "there");
    }

    /// In rounds, a tick: its stacks go at the same moment, the person's
    /// own and the others', and the land opens as the person's go.
    #[test]
    fn stacks_shown_together_go_at_the_same_moment() {
        let mut showing = Showing::default();
        let own = going(&[(5, 5), (5, 6)]);
        let other = Going {
            units: vec![UnitId { side: Side::Blue, index: 0, generation: 0 }],
            side: Side::Blue,
            way: vec![Hex::new(9, 9), Hex::new(9, 10)],
            own: false,
            reach: UNIT_SIGHT,
        };
        let (mine, theirs) = (own.units[0], other.units[0]);
        showing.push(Shown::Together(vec![other.clone(), own.clone()]), &Sight::all());
        showing.push(Shown::Battle(3), &Sight::all());
        assert!(showing.goes(mine) && showing.goes(theirs));
        // It sets off: the ways, the person's own apart.
        let ways = Some((vec![own.way.clone()], vec![other.way.clone()]));
        assert_eq!(showing.tick(1000), Now::Together(ways));
        assert_eq!(showing.tick(1000 + STEP_MS / 2), Now::Together(None), "both on their way");
        assert_eq!(showing.opened_count(1000 + STEP_MS / 2), 1);
        // Both there at once: the next thing.
        assert_eq!(showing.tick(1000 + STEP_MS), Now::Battle(3, true));
        assert!(!showing.goes(mine) && !showing.goes(theirs));
        assert_eq!(showing.opened_count(1000 + STEP_MS), 2, "the person's own way, opened");
        // An order of the person's cuts a tick short, as a move.
        showing.push(Shown::Together(vec![own]), &Sight::all());
        showing.finish_moves();
        assert!(!showing.goes(mine));
    }

    /// In rounds, a beat: the stacks that went in it all take as long as
    /// the one that went farthest, so the one that went three hexes is
    /// seen to go three times as fast as the one that went one.
    #[test]
    fn stacks_shown_together_take_the_same_time_over_their_ways() {
        let mut showing = Showing::default();
        let fast = going(&[(5, 5), (5, 6), (5, 7), (5, 8)]);
        let slow =
            Going { units: vec![UnitId { side: Side::Red, index: 1, generation: 0 }], ..going(&[(9, 5), (9, 6)]) };
        showing.push(Shown::Together(vec![fast.clone(), slow.clone()]), &Sight::all());
        showing.tick(1000);
        let length = 3 * STEP_MS;
        // A third of the way through: the fast one a hex on, the slow one a
        // third of its only step.
        assert_eq!(fast.at(length / 3, length), (1, 0.0));
        let (i, along) = slow.at(length / 3, length);
        assert!(i == 0 && (along - 1.0 / 3.0).abs() < 0.01, "{i} {along}");
        assert_eq!(showing.tick(1000 + length - 1), Now::Together(None), "both on their way to the end");
        assert_eq!(showing.opened_count(1000 + length - 1), 3 + 1, "the hexes they have left behind them");
        assert_eq!(showing.tick(1000 + length), Now::Idle);
    }

    /// Two stacks left a hex by the same step in a beat, and the faster
    /// took another: shown as one stack for the first step, the faster
    /// one's second step came after the beat, by itself (seen on the
    /// continent, 2026-11-22: riders and the garrison leaving a city by its
    /// road).
    #[test]
    fn a_beat_shows_each_stack_all_its_steps_at_the_same_time() {
        let unit = |index: u32| UnitId { side: Side::Red, index, generation: 0 };
        let hex = |(row, col): (u16, u16)| Hex::new(row, col);
        let going = |units: &[u32], way: &[(u16, u16)]| {
            Shown::Going(Going {
                units: units.iter().map(|i| unit(*i)).collect(),
                side: Side::Red,
                way: way.iter().copied().map(hex).collect(),
                own: true,
                reach: UNIT_SIGHT,
            })
        };
        // The rider (3) and the garrison (0, 1) take the same step, shown
        // as one; then the rider another; then a battle; then the garrison
        // a step, and the rider joins a stack (7) that goes on with it.
        let happened = vec![
            going(&[3, 0, 1], &[(13, 7), (13, 8)]),
            going(&[3], &[(13, 8), (14, 9)]),
            going(&[3], &[(14, 9), (15, 10)]),
            Shown::Battle(4),
            going(&[0, 1], &[(13, 8), (14, 9)]),
            going(&[3], &[(15, 10), (16, 11)]),
            going(&[3, 7], &[(16, 11), (17, 11)]),
        ];
        let shown = beats(happened);
        let together = |goings: Vec<Shown>| Shown::Together(goings.into_iter().flat_map(goings_of).collect());
        assert_eq!(
            shown,
            [
                together(vec![
                    going(&[0, 1], &[(13, 7), (13, 8)]),
                    going(&[3], &[(13, 7), (13, 8), (14, 9), (15, 10)])
                ]),
                Shown::Battle(4),
                together(vec![going(&[0, 1], &[(13, 8), (14, 9)]), going(&[3], &[(15, 10), (16, 11)])]),
                together(vec![going(&[3, 7], &[(16, 11), (17, 11)])]),
            ]
        );
    }

    fn goings_of(shown: Shown) -> Vec<Going> {
        goings(&shown).to_vec()
    }

    /// A city taken is shown taken once what came before it has been shown;
    /// in a beat of a round, once the beat has.
    #[test]
    fn a_city_is_shown_taken_after_the_stack_that_took_it() {
        let (city, other) = (CityId(2), CityId(3));
        let mut showing = Showing::default();
        showing.push(Shown::Going(going(&[(5, 5), (5, 6)])), &Sight::all());
        showing.push(Shown::Taken { city, from: Side::Grey, walls: None }, &Sight::all());
        showing.push(Shown::Taken { city, from: Side::Blue, walls: None }, &Sight::all());
        showing.push(Shown::Taken { city: other, from: Side::Green, walls: None }, &Sight::all());
        assert_eq!(
            showing.taking(),
            [(city, Side::Grey, None), (other, Side::Green, None)],
            "the first holder of each"
        );
        showing.tick(1000);
        assert_eq!(showing.taking().len(), 2, "while the stack goes");
        assert_eq!(showing.tick(1000 + STEP_MS), Now::Idle, "taking takes no time");
        assert!(showing.taking().is_empty() && showing.is_idle());
        // Moves finished by an order: taken.
        showing.push(Shown::Going(going(&[(5, 5), (5, 6)])), &Sight::all());
        showing.push(Shown::Taken { city, from: Side::Grey, walls: None }, &Sight::all());
        showing.finish_moves();
        assert!(showing.taking().is_empty());
        // A beat: after its stacks, all of them.
        let taken = Shown::Taken { city, from: Side::Grey, walls: None };
        let shown = beats(vec![
            Shown::Going(going(&[(5, 5), (5, 6)])),
            taken.clone(),
            Shown::Going(Going {
                units: vec![UnitId { side: Side::Red, index: 1, generation: 0 }],
                ..going(&[(9, 9), (9, 10)])
            }),
        ]);
        assert_eq!(shown.len(), 2);
        assert!(matches!(&shown[0], Shown::Together(all) if all.len() == 2));
        assert_eq!(shown[1], taken);
    }

    #[test]
    fn a_long_way_goes_faster() {
        let way: Vec<(u16, u16)> = (0..40).map(|c| (5, c)).collect();
        let g = going(&way);
        assert!(g.length_ms() <= WAY_MS);
        assert_eq!(going(&[(5, 5), (5, 6)]).length_ms(), STEP_MS);
    }
}
