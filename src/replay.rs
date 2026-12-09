//! What happened, kept so that it can be looked at again (the owner's word,
//! 2026-11-22: "It is also hard to follow all the action ... a 'replay'
//! feature of the previous turn would help. Maybe a slider on the side bar
//! that would allow the user to 'go back' in time and examine movement,
//! battles, etc. You can not give orders when 'in the past'").
//!
//! A [`Replay`] is the game as it was at some moment and what was done to
//! it since, a step at a time: an order carried out (`Game::record`), or,
//! in rounds, a beat of the round playing out (`Game::play_out`). The rules
//! are deterministic (a seed and a set of orders always make the same
//! game), so the steps carried out again on a copy of that game make what
//! happened happen again, exactly: every state in between can be had, and
//! every move and battle shown as it was. The copies are frozen
//! (`Game::freeze`): they can be looked at, not given orders.
//!
//! (The same record, from a game's start, is what a saved game is made of:
//! the map, the setup and the steps, `save`.)
//!
//! Pure: no window. `Session` keeps one for each person at the screen (what
//! happened since their last turn) and shows them.

use std::cell::RefCell;

use crate::game::Game;
use crate::orders::Event;
use crate::state::Side;

pub use crate::orders::Step;

/// The game as it was, and what was done to it since.
#[derive(Clone)]
pub struct Replay {
    start: Game,
    steps: Vec<Step>,
    /// What was done that is no step to look at (`Step::Ease`: it shows
    /// nothing), each with the step it came before: done again with it.
    quiet: Vec<(usize, Step)>,
}

impl Replay {
    /// A record that begins with `game` as it is now. (What `game` keeps
    /// for whoever watches it is not the copy's.)
    pub fn begin(game: &Game) -> Replay {
        let mut start = game.clone();
        start.take_steps();
        start.record(false);
        start.watch(true);
        start.take_happened();
        start.deselect();
        Replay { start, steps: Vec::new(), quiet: Vec::new() }
    }

    /// `step` was done next. (One that shows nothing is no step of the
    /// record's own: it is done again with the step after it.)
    pub fn push(&mut self, step: Step) {
        match step {
            Step::Ease(_) => self.quiet.push((self.steps.len(), step)),
            step => self.steps.push(step),
        }
    }

    /// Do the `at`th step to `game`, and what was done before it that is
    /// no step of its own.
    fn take(&self, game: &mut Game, at: usize) {
        for (_, quiet) in self.quiet.iter().filter(|(before, _)| *before == at) {
            let _ = game.redo(quiet);
        }
        if let Some(step) = self.steps.get(at) {
            // (What was carried out then is carried out now: the game is
            // the same.)
            let _ = game.redo(step);
        }
    }

    /// How many steps it has.
    pub fn len(&self) -> usize {
        self.steps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    /// The `at`th step (from 0).
    pub fn step(&self, at: usize) -> Option<&Step> {
        self.steps.get(at)
    }

    /// The game as it was after its first `at` steps (0: as it began; all
    /// of them: as it is, with what was done after the last that is no
    /// step of its own), frozen.
    pub fn state(&self, at: usize) -> Game {
        let mut game = self.start.clone();
        for i in 0..at.min(self.steps.len()) {
            self.take(&mut game, i);
        }
        // (After the last step, what was done after it that is no step:
        // the game as it is now.)
        if at >= self.steps.len() {
            self.take(&mut game, self.steps.len());
        }
        game.take_happened();
        game.freeze(true);
        game
    }

    /// `game` is the game as it was after `at` steps (`state`): the next
    /// step is done to it, and what happened is what a screen shows
    /// (`Game::take_happened`). Nothing, past the last step.
    pub fn advance(&self, game: &mut Game, at: usize) -> Vec<(Option<usize>, Event)> {
        if at >= self.steps.len() {
            return Vec::new();
        }
        game.freeze(false);
        self.take(game, at);
        if at + 1 == self.steps.len() {
            self.take(game, at + 1);
        }
        game.freeze(true);
        game.take_happened()
    }
}

/// A whole game from its start, to be looked at as it was at the moments
/// marked in it (the owner's word, 2026-11-27: a slider "to 'slide' back
/// and forth through the rounds"): in a game the computer plays alone,
/// each round's beginning (`simulation`); in a person's, the beginning of
/// each of their turns (`Session`). The steps done since the start
/// (`Game::record`), done again on a copy of how it began, make each of
/// those moments again; so that it is quick to go anywhere, a copy of the
/// game is kept every so many marks, and only the steps since the nearest
/// are done again.
#[derive(Clone)]
pub struct Timeline {
    start: Game,
    steps: Vec<Step>,
    marks: Vec<Mark>,
    /// Copies of the game as it was at some marks: the mark's index, and the
    /// copy.
    kept: Vec<(usize, Game)>,
    /// A copy is kept at every `every`th mark (more apart on a bigger map:
    /// a copy is the map's tiles once they change).
    every: usize,
    /// The game at the mark last gone to (`state`): the next, if it is
    /// after it and before the next copy kept, is gone to from there. (A
    /// slider dragged goes from a mark to the next, and each was made from
    /// the copy before: on a big map, as many rounds as there are marks
    /// between copies, done again for each.)
    last: RefCell<Option<(usize, Game)>>,
}

/// A moment of a [`Timeline`]: the round and whose turn it was, and how many
/// of its steps had been done.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Mark {
    pub round: u32,
    pub side: Side,
    pub at: usize,
}

/// A copy of `game` to do steps to again: what it keeps of what was done or
/// watched is not the copy's; it keeps what is done to it, so that a round
/// plays out a beat at a time, each one a step (`Game::record`).
fn fresh_copy(game: &Game) -> Game {
    let mut copy = game.clone();
    copy.take_steps();
    copy.record(true);
    copy.watch(false);
    copy.deselect();
    copy.freeze(false);
    copy
}

impl Timeline {
    /// A timeline that begins with `game` as it is now, with no marks yet.
    pub fn begin(game: &Game) -> Timeline {
        let tiles = usize::from(game.map.rows()) * usize::from(game.map.cols());
        let every = (tiles / 4000).clamp(1, 25);
        let start = fresh_copy(game);
        Timeline { start, steps: Vec::new(), marks: Vec::new(), kept: Vec::new(), every, last: RefCell::new(None) }
    }

    /// The game `start` (as it began) and `steps`, all that was done to it
    /// since: the timeline they make, with a mark wherever `marks` says,
    /// asked of the start (with `None`) and after each step, with the game
    /// then and the round and side whose turn it was before the step
    /// ([`round_begins`], [`persons_turns`]). And the game at the end of it
    /// all. (A saved game is made into its timeline as it loads,
    /// `save::load_marked`: its steps are done again once, not twice.)
    pub fn rebuild(
        start: &Game,
        steps: &[Step],
        marks: impl FnMut(&Game, Option<(u32, Side)>) -> bool,
    ) -> (Timeline, Game) {
        let mut again = Rebuild::new(start, marks);
        for step in steps {
            let _ = again.redo(step.clone());
        }
        again.finish()
    }

    /// The game as it began.
    pub fn start(&self) -> &Game {
        &self.start
    }

    /// `steps` were done next.
    pub fn push(&mut self, steps: impl IntoIterator<Item = Step>) {
        self.steps.extend(steps);
    }

    /// All that was done since the start.
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// A moment to come back to is now: `game` as it is (after all the
    /// steps pushed so far), its round and whose turn it is.
    pub fn mark(&mut self, game: &Game) {
        let mark = Mark { round: game.turn(), side: game.player(), at: self.steps.len() };
        // (A round and side's beginning once.)
        if self.marks.last().is_some_and(|last| (last.round, last.side) == (mark.round, mark.side)) {
            return;
        }
        self.marks.push(mark);
        if (self.marks.len() - 1).is_multiple_of(self.every) {
            self.kept.push((self.marks.len() - 1, fresh_copy(game)));
        }
    }

    pub fn marks(&self) -> &[Mark] {
        &self.marks
    }

    /// The game as it was at the `i`th mark, frozen (`Game::freeze`): it can
    /// be looked at, not given orders. `None` past the last.
    pub fn state(&self, i: usize) -> Option<Game> {
        let mark = *self.marks.get(i)?;
        // (From the nearest copy before it, or the start; or from the mark
        // last gone to, if that is nearer.)
        let kept = self.kept.iter().rev().find(|(at, _)| *at <= i);
        let mut last = self.last.borrow_mut();
        let (from, mut game) = match (kept, last.take()) {
            (kept, Some((at, game))) if at <= i && kept.is_none_or(|(k, _)| *k <= at) => (self.marks[at].at, game),
            (Some((at, copy)), _) => (self.marks[*at].at, copy.clone()),
            (None, _) => (0, self.start.clone()),
        };
        for step in &self.steps[from..mark.at] {
            let _ = game.redo(step);
        }
        game.take_steps();
        let mut state = game.clone();
        *last = Some((i, game));
        state.record(false);
        state.freeze(true);
        Some(state)
    }
}

/// The marks of a game the computer plays alone (`simulation`): the start,
/// and each round's beginning.
pub fn round_begins(game: &Game, before: Option<(u32, Side)>) -> bool {
    before.is_none_or(|(round, _)| game.turn() != round)
}

/// The marks of a game a person plays (`Session`): the beginning of each
/// of a person's turns.
pub fn persons_turns(game: &Game, before: Option<(u32, Side)>) -> bool {
    let person = game.controller(game.player()) == Some(&crate::setup::Controller::Person);
    person && !game.playing_out() && before != Some((game.turn(), game.player()))
}

/// A timeline made as a game's steps are done again from its start, one at
/// a time (`Timeline::rebuild`; `save::load_marked`, which reads each step
/// in the game as it is when it comes): the game as it is so far, and the
/// marks `marks` asks for so far.
pub(crate) struct Rebuild<M> {
    timeline: Timeline,
    game: Game,
    marks: M,
}

impl<M: FnMut(&Game, Option<(u32, Side)>) -> bool> Rebuild<M> {
    /// From `start`, the game as it began: a mark there if `marks` says.
    pub(crate) fn new(start: &Game, mut marks: M) -> Rebuild<M> {
        let mut timeline = Timeline::begin(start);
        let game = fresh_copy(start);
        if marks(&game, None) {
            timeline.mark(&game);
        }
        Rebuild { timeline, game, marks }
    }

    /// The game as it is now, after the steps done so far.
    pub(crate) fn game(&self) -> &Game {
        &self.game
    }

    /// `step` was done next: it is done again (what came of it, or why it
    /// could not be), and a mark made after it if `marks` says.
    pub(crate) fn redo(&mut self, step: Step) -> Result<Vec<Event>, String> {
        let before = (self.game.turn(), self.game.player());
        let done = self.game.redo(&step);
        self.game.take_steps();
        self.timeline.steps.push(step);
        if (self.marks)(&self.game, Some(before)) {
            self.timeline.mark(&self.game);
        }
        done
    }

    /// The timeline, and the game at its end.
    pub(crate) fn finish(self) -> (Timeline, Game) {
        (self.timeline, self.game)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orders::Order;
    use crate::setup::{Mode, Setup};
    use crate::state::scenario::{self, Scenario};
    use crate::state::{Hex, Side, UnitId};

    /// 20 x 20 grass, red's and blue's cities, a stack each; both the
    /// computer's (passive: the test gives the orders).
    fn game(mode: Mode) -> (Game, UnitId, UnitId) {
        let mut rows = vec!["g".repeat(20); 20];
        rows[5] = format!("{}c{}c{}", "g".repeat(2), "g".repeat(14), "g".repeat(2));
        let terrain = format!("20\n20\n{}\n", rows.join("\n"));
        let units = "unit soldiers\nname Soldiers\nstrength 5\nmoves 12\nenter grass 2, city 1\n\
                     unit levy\nname Levy\nstrength 1\nmoves 12\nenter grass 2, city 1\n";
        let cities = "city 5 2\nname Redhold\nside red\ncity 5 17\nname Bluemoor\nside blue\n";
        let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
        let mut game = Game::from_scenario(Scenario { map, assets: None, warnings });
        let mut put = |side: Side, kind: &str, hex: Hex| {
            let kind = game.map.units().kind_named(kind).unwrap();
            let id = game.map.new_unit_of(side, kind).unwrap();
            game.map.place_unit(id, hex).unwrap();
            id
        };
        let (a, b) = (put(Side::Red, "soldiers", Hex::new(10, 5)), put(Side::Blue, "levy", Hex::new(10, 9)));
        let mut setup = Setup::solo(&game.map, None, "passive");
        setup.set_players("red=passive,blue=passive").unwrap();
        (setup.mode, setup.combat.chance) = (mode, 0);
        let mut game = game.with_setup(setup);
        game.watch(true);
        game.record(true);
        (game, a, b)
    }

    fn places(game: &Game) -> Vec<(UnitId, Hex, u32)> {
        game.map.units().iter().map(|u| (u.id(), u.pos(), u.movement)).collect()
    }

    /// Turns: the orders carried out, taken from the game, make the same
    /// game again on a copy of how it was: every state on the way, the
    /// battle and all.
    #[test]
    fn the_orders_of_a_turn_make_it_happen_again() {
        let (mut game, a, b) = game(Mode::Turns);
        let mut replay = Replay::begin(&game);
        let mut states = vec![places(&game)];
        let orders = [
            Order::Move { units: vec![a], to: Hex::new(10, 7) },
            Order::EndTurn,
            Order::Move { units: vec![b], to: Hex::new(10, 8) },
            Order::EndTurn,
            Order::Move { units: vec![a], to: Hex::new(10, 8) },
        ];
        for order in orders {
            game.apply(order).unwrap();
            states.push(places(&game));
        }
        // (An order refused is not one that was carried out.)
        assert!(game.apply(Order::Move { units: vec![b], to: Hex::new(10, 7) }).is_err());
        let taken = game.take_steps();
        assert_eq!(taken.len(), 5);
        assert!(game.take_steps().is_empty(), "taken once");
        for step in taken {
            assert!(matches!(step, Step::Order(_)));
            replay.push(step);
        }
        assert_eq!((replay.len(), replay.is_empty()), (5, false));
        // (What shows nothing is no step to stop at: it goes with the next.)
        replay.push(Step::Ease(Side::Red));
        assert_eq!(replay.len(), 5);
        for (at, state) in states.iter().enumerate() {
            assert_eq!(&places(&replay.state(at)), state, "after {at} orders");
        }
        assert_eq!(replay.state(5).history(), game.history(), "the battle, as it went");
        assert!(game.map.units().get(b).is_none(), "red's soldiers beat blue's levy");
        // A step at a time, with what a screen shows of each.
        let mut past = replay.state(2);
        let happened = replay.advance(&mut past, 2);
        assert!(happened.iter().any(|(_, e)| matches!(e, Event::Moved { unit, .. } if *unit == b)), "{happened:?}");
        assert_eq!(places(&past), states[3]);
        assert!(replay.advance(&mut past, 9).is_empty(), "past the last step: nothing");
        // The past takes no orders; it can still be looked at.
        assert!(past.frozen());
        let refused = past.apply(Order::EndTurn);
        assert!(refused.is_err_and(|why| why.contains("orders are given in the game as it is now")));
        assert_eq!(places(&past), states[3]);
        // The game itself was never touched by any of it.
        assert_eq!(places(&game), states[5]);
        assert!(!game.frozen());
    }

    /// What was done after the last step that shows nothing (the computer
    /// letting a side's marauders go on, `Step::Ease`) is done again too:
    /// the replay's last state is the game as it is (it was not: what
    /// shows nothing was done only with a step after it).
    #[test]
    fn what_shows_nothing_after_the_last_step_is_done_again_too() {
        let (mut game, a, _) = game(Mode::Turns);
        let mut replay = Replay::begin(&game);
        game.apply(Order::Move { units: vec![a], to: Hex::new(10, 7) }).unwrap();
        game.stand_easy(Side::Red);
        let steps = game.take_steps();
        assert_eq!(steps.last(), Some(&Step::Ease(Side::Red)));
        for step in steps {
            replay.push(step);
        }
        assert_eq!(replay.len(), 1);
        assert_eq!(replay.state(1).digest(), game.digest(), "the last state");
        assert_eq!(replay.state(9).digest(), game.digest(), "past the last");
        let mut past = replay.state(0);
        replay.advance(&mut past, 0);
        assert_eq!(past.digest(), game.digest(), "stepped to the end");
    }

    /// Rounds: from the moment the round begins to play out, each beat of
    /// it again.
    #[test]
    fn the_beats_of_a_round_make_it_play_out_again() {
        let (mut game, a, b) = game(Mode::Rounds);
        game.apply(Order::Move { units: vec![a], to: Hex::new(10, 9) }).unwrap();
        game.apply(Order::EndTurn).unwrap();
        game.apply(Order::Move { units: vec![b], to: Hex::new(12, 9) }).unwrap();
        game.apply(Order::EndTurn).unwrap();
        assert!(game.playing_out());
        let mut replay = Replay::begin(&game);
        let mut states = vec![places(&game)];
        while game.playing_out() {
            game.play_out();
            replay.push(Step::Beat);
            states.push(places(&game));
        }
        assert!(replay.len() >= 3, "{}", replay.len());
        for (at, state) in states.iter().enumerate() {
            assert_eq!(&places(&replay.state(at)), state, "after {at} beats");
        }
        assert_eq!(replay.state(replay.len()).digest(), game.digest(), "the round, as it played out");
        let last = replay.state(replay.len());
        assert_eq!((last.turn(), last.playing_out()), (2, false), "the round played out, and the next began");
        // A frozen copy still plays its round on, a beat at a time.
        let mut past = replay.state(0);
        assert!(past.playing_out() && past.frozen());
        let happened = replay.advance(&mut past, 0);
        assert!(happened.iter().any(|(_, e)| matches!(e, Event::Moved { .. })), "{happened:?}");
        assert_eq!(places(&past), states[1]);
    }

    /// A game kept from its start, marked as each round begins: each mark is
    /// the game as it was then, in turns and in rounds, from a kept copy or
    /// from the start; and built again from its steps, the same marks.
    #[test]
    fn a_timeline_is_the_game_at_each_mark() {
        for mode in [Mode::Turns, Mode::Rounds] {
            let (mut game, a, b) = game(mode);
            let mut timeline = Timeline::begin(&game);
            timeline.every = 2;
            timeline.mark(&game);
            let mut states = vec![(places(&game), game.digest())];
            let mut round = game.turn();
            let moves = [(a, Hex::new(10, 7)), (b, Hex::new(12, 9)), (a, Hex::new(8, 5)), (b, Hex::new(14, 11))];
            for (unit, to) in moves.into_iter().cycle().take(12) {
                if game.map.units().get(unit).is_some_and(|u| u.side() == game.player()) {
                    let _ = game.apply(Order::Move { units: vec![unit], to });
                }
                game.apply(Order::EndTurn).unwrap();
                while game.playing_out() {
                    game.play_out();
                }
                timeline.push(game.take_steps());
                if game.turn() != round {
                    round = game.turn();
                    timeline.mark(&game);
                    states.push((places(&game), game.digest()));
                }
            }
            assert!(timeline.marks().len() >= 5, "{mode:?}: {:?}", timeline.marks());
            assert_eq!(timeline.marks().len(), states.len());
            for (i, state) in states.iter().enumerate() {
                let then = timeline.state(i).unwrap();
                assert!(then.frozen());
                assert_eq!(&(places(&then), then.digest()), state, "{mode:?}: mark {i}");
                assert_eq!(then.turn(), timeline.marks()[i].round);
            }
            // The same however it is gone through: back, and here and there
            // (from the mark last gone to, a copy, or the start).
            let order: Vec<usize> = (0..states.len()).rev().chain([2, 4, 3, 3, 0, 5, 1]).collect();
            for i in order.into_iter().filter(|i| *i < states.len()) {
                let then = timeline.state(i).unwrap();
                assert_eq!((places(&then), then.digest()), states[i], "{mode:?}: mark {i}, again");
            }
            assert!(timeline.state(states.len()).is_none());
            // (A mark twice at the same moment is one.)
            timeline.mark(&game);
            assert_eq!(timeline.marks().len(), states.len());
            // Built again from the start and the steps.
            let (again, end) = Timeline::rebuild(timeline.start(), timeline.steps(), |game, before| {
                before.is_none_or(|(round, _)| game.turn() != round)
            });
            assert_eq!(end.digest(), game.digest(), "{mode:?}");
            assert_eq!(again.marks(), timeline.marks(), "{mode:?}");
            assert_eq!(again.state(3).map(|g| g.digest()), Some(states[3].1));
        }
    }
}
