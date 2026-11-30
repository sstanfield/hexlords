//! How long it takes to do a saved game's steps again: loading it with its
//! timeline (as the simulation opens one), going to rounds in it. Not a
//! test of the rules; ignored, run by hand on saved games of one's own
//! (made with `--headless --save`), the best of `REPLAY_RUNS` (3) runs:
//!
//! ```sh
//! REPLAY_SAVES="a.save b.save" cargo test --release --test suite replay_speed:: -- --ignored --nocapture
//! ```

use std::time::Instant;

use hexlords::replay::{Timeline, round_begins};
use hexlords::save;

/// The best time of `runs` runs of `f`, in ms, and what it gave last.
fn best<T>(runs: usize, mut f: impl FnMut() -> T) -> (f64, T) {
    let mut fastest = f64::MAX;
    let mut last = None;
    for _ in 0..runs.max(1) {
        let clock = Instant::now();
        last = Some(f());
        fastest = fastest.min(clock.elapsed().as_secs_f64() * 1000.0);
    }
    (fastest, last.expect("a run"))
}

/// The saved games loaded with their timelines, once each, nothing timed:
/// for a counter outside (on a busy machine the instructions it takes say
/// more than the time, `/usr/bin/time -l` on macOS).
#[test]
#[ignore]
fn load_with_timelines() {
    let saves = std::env::var("REPLAY_SAVES").unwrap_or_default();
    for path in saves.split_whitespace() {
        let text = std::fs::read_to_string(path).expect("a saved game");
        // (`REPLAY_TWICE`: as it was done before `load_marked`, loaded and
        // then made again for its timeline.)
        let (loaded, timeline) = match std::env::var("REPLAY_TWICE") {
            Ok(_) => {
                let loaded = save::load(&text).expect("it loads");
                let (timeline, _) = Timeline::rebuild(&loaded.start, &loaded.steps, round_begins);
                (loaded, timeline)
            }
            Err(_) => save::load_marked(&text, round_begins).expect("it loads"),
        };
        println!("{path}: {:016x}, {} marks", loaded.game.digest(), timeline.marks().len());
    }
}

#[test]
#[ignore]
fn time_doing_a_saved_game_again() {
    let saves = std::env::var("REPLAY_SAVES").unwrap_or_default();
    let runs = std::env::var("REPLAY_RUNS").ok().and_then(|n| n.parse().ok()).unwrap_or(3);
    for path in saves.split_whitespace() {
        let text = std::fs::read_to_string(path).expect("a saved game");
        // Loaded alone (a game played on), and with its timeline (watched).
        let (load, loaded) = best(runs, || save::load(&text).expect("it loads"));
        let (load_marked, (marked, timeline)) =
            best(runs, || save::load_marked(&text, round_begins).expect("it loads"));
        assert_eq!(marked.game.digest(), loaded.game.digest());
        // (The same timeline as made again from the start.)
        let (rebuild, (again, end)) = best(runs, || Timeline::rebuild(&loaded.start, &loaded.steps, round_begins));
        assert_eq!(end.digest(), loaded.game.digest());
        assert_eq!(again.marks(), timeline.marks());
        let marks = timeline.marks().len();
        let mut seeks = Vec::new();
        for i in [marks / 4, marks / 2, marks * 3 / 4, marks.saturating_sub(1)] {
            // (From afar: not from the mark gone to last.)
            let mut took = f64::MAX;
            let mut state = None;
            for _ in 0..runs.max(1) {
                timeline.state(0).expect("a mark");
                let (t, s) = best(1, || timeline.state(i).expect("a mark"));
                (took, state) = (took.min(t), Some(s));
            }
            let state = state.expect("a run");
            seeks.push(format!("round {} {took:.2} ms", state.turn()));
            assert_eq!(state.digest(), again.state(i).expect("a mark").digest());
        }
        // Every mark, one after the other (the slider dragged across).
        let (all, _) = best(runs, || {
            for i in 0..marks {
                timeline.state(i).expect("a mark");
            }
        });
        let (back, _) = best(runs, || {
            for i in (0..marks).rev() {
                timeline.state(i).expect("a mark");
            }
        });
        println!(
            "{path}: {} steps, {} rounds, digest {:016x}: load {load:.1} ms, load with its timeline \
             {load_marked:.1} ms (rebuilt alone {rebuild:.1} ms); {}; every mark {all:.1} ms ({:.2} ms each), \
             back {back:.1} ms",
            loaded.steps.len(),
            loaded.game.turn(),
            loaded.game.digest(),
            seeks.join(", "),
            all / marks.max(1) as f64,
        );
    }
}
