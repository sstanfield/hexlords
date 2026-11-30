//! A game the computer plays alone, watched (`simulation::Simulation`; the
//! owner's word, 2026-11-27): it plays as fast as it can, the sidebar says
//! each side's cities, units and gold, a slider goes back to the beginning
//! of any round while the game goes on, Pause stops it, and once it is over
//! the screen says who won and stays. Kept in a file, it opens there again;
//! the new game screen starts one when nobody plays but the computer.

use crate::common;

use std::path::PathBuf;

use common::assets;
use hexlords::game::Game;
use hexlords::headless;
use hexlords::new_game::{START_ID, continue_id, seat_id};
use hexlords::render::SELECTED_BORDER;
use hexlords::replay::round_begins;
use hexlords::screen::Scene;
use hexlords::script;
use hexlords::setup::Setup;
use hexlords::shell::Shell;
use hexlords::simulation::{GONE_WORDS, KEEP_ID, LIVE_ID, PAUSE_ID, PICK_WORDS, SLIDER_ID, Simulation, event_id};
use hexlords::stack_bar::{LEADER_ID, STACK_SLOTS, unit_button_id};
use hexlords::state::scenario::side_name;
use hexlords::state::{Hex, Side, UnitId};
use turbo_ferret::{Modifiers, Point, Size, SpecialKey, TbId};

/// The continent, every side the computer's, the seed 7.
fn continent(players: &str) -> Game {
    let (game, _) = Game::load(&assets().join("maps/continent")).unwrap();
    let mut setup = Setup::solo(&game.map, None, "steady");
    setup.set_players(players).unwrap();
    setup.seed = 7;
    game.with_setup(setup)
}

fn watch(game: Game) -> Simulation {
    Simulation::new(&assets(), Size::new(1024, 768), 96, game).expect("it starts")
}

const FOUR: &str = "red=steady,green=bold,blue=careful,yellow=steady";
const STEADY: &str = "red=steady,green=steady,blue=steady,yellow=steady";

/// An empty directory for a test's files.
fn dir(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hexlords-sim-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// Click the middle of the widget with this id, in whatever `scene` shows.
fn press(scene: &mut dyn Scene, id: &str) {
    let ui = &scene.screen().ui;
    let widget = ui.find(ui.root(), TbId::new(id)).unwrap_or_else(|| panic!("no {id}"));
    scene.screen_mut().ui.scroll_into_view_recursive(widget);
    scene.screen_mut().settle();
    let r = scene.screen().area(widget);
    let p = Point::new(r.x + r.w / 2, r.y + r.h / 2);
    let ui = &mut scene.screen_mut().ui;
    ui.pointer_move(p, Modifiers::NONE);
    ui.pointer_down(p, 1, Modifiers::NONE);
    ui.pointer_up(p, Modifiers::NONE);
    scene.pump();
}

/// Type a character, as the window sends it.
fn type_char(sim: &mut Simulation, ch: char) {
    sim.screen.ui.key(Some(ch), SpecialKey::None, Modifiers::NONE, true);
    sim.screen.ui.key(Some(ch), SpecialKey::None, Modifiers::NONE, false);
    sim.pump();
}

fn disabled(sim: &Simulation, id: &str) -> bool {
    let ui = &sim.screen.ui;
    ui.find(ui.root(), TbId::new(id)).and_then(|w| ui.node(w)).is_some_and(|n| n.is_disabled())
}

/// A word with a capital: "Red".
fn title(word: &str) -> String {
    format!("{}{}", word[..1].to_uppercase(), &word[1..])
}

/// Play until the game is over (or stops).
fn to_the_end(sim: &mut Simulation) {
    while sim.playing() {
        sim.play(10_000);
    }
    sim.pump();
}

#[test]
fn it_plays_round_after_round_and_says_where_each_side_stands() {
    let mut sim = watch(continent(FOUR));
    assert_eq!(sim.when_line(), "Live: round 1");
    assert_eq!(sim.game_line(), "Playing as fast as it can");
    let lines = sim.side_lines();
    assert_eq!(lines.len(), 8, "two lines a side: {lines:?}");
    assert!(lines[0].starts_with("Red (steady): ") && lines[2].starts_with("Green (bold): "), "{lines:?}");
    assert!(lines[1].contains("gold 50 +"), "{lines:?}");
    assert_eq!(sim.event_lines(), ["None yet"]);
    // A frame plays as much as its time lets it: a round or more, at the
    // start.
    sim.frame(16);
    assert!(sim.live().turn() > 1 || sim.timeline().steps().len() > 10, "{}", sim.timeline().steps().len());
    while sim.live().turn() < 25 && sim.playing() {
        sim.next_round();
    }
    assert_eq!(sim.live().turn(), 25);
    assert_eq!(sim.timeline().marks().len(), 25, "a mark for each round's beginning");
    assert_eq!(sim.when_line(), "Live: round 25");
    // The cities that changed hands, the last first, by round.
    let events = sim.event_lines();
    assert!(events.iter().any(|l| l.contains(", nobody's to ")), "{events:?}");
    let rounds: Vec<u32> = events.iter().map(|l| l.split(':').next().unwrap().parse().unwrap()).collect();
    assert!(rounds.windows(2).all(|w| w[0] >= w[1]), "{events:?}");
    // A side out says when (played on until one is: when is the agents'
    // business).
    while !sim.side_lines().iter().any(|l| l.contains("out in round")) && sim.live().turn() < 120 && sim.playing() {
        sim.next_round();
    }
    let lines = sim.side_lines();
    assert!(lines.iter().any(|l| l.contains("out in round")), "{lines:?}");
    // Nothing is kept to be shown moving.
    assert!(sim.live().clone().take_happened().is_empty());
}

#[test]
fn it_plays_the_same_game_as_without_a_window() {
    let mut sim = watch(continent(STEADY));
    to_the_end(&mut sim);
    let mut alone = continent(STEADY);
    let outcome = headless::play(&mut alone, 500, &mut |_, _| {}).unwrap();
    assert_eq!(sim.live().winner(), outcome.winner);
    assert_eq!(sim.live().digest(), alone.digest(), "the same game, step for step");
}

#[test]
fn the_slider_goes_back_while_the_game_goes_on() {
    let mut sim = watch(continent(FOUR));
    for _ in 0..12 {
        sim.next_round();
    }
    assert_eq!(sim.live().turn(), 13);
    // To round 4's beginning: as it was then, frozen.
    sim.go_to(3);
    assert_eq!(sim.looking(), Some(3));
    assert_eq!(sim.round_shown(), 4);
    assert!(sim.screen.game.frozen());
    assert_eq!(sim.screen.game.digest(), sim.timeline().state(3).unwrap().digest());
    assert_eq!(sim.when_line(), "In the past: round 4");
    assert_eq!(sim.game_line(), "The game goes on: round 13");
    assert!(!disabled(&sim, LIVE_ID));
    let events_then = sim.event_lines();
    assert!(events_then.iter().all(|l| l.split(':').next().unwrap().parse::<u32>().unwrap() < 4), "{events_then:?}");
    // The game goes on meanwhile; the screen stays in round 4.
    while sim.live().turn() == 13 {
        sim.frame(16);
    }
    assert!(sim.live().winner().is_none(), "still going");
    assert_eq!((sim.round_shown(), sim.looking()), (4, Some(3)));
    assert_eq!(sim.game_line(), format!("The game goes on: round {}", sim.live().turn()));
    // The keys: a round on, ten back.
    type_char(&mut sim, ']');
    assert_eq!(sim.round_shown(), 5);
    type_char(&mut sim, '{');
    assert_eq!(sim.round_shown(), 1);
    // The slider itself: put at 6, the screen goes there.
    let slider = sim.screen.ui.find(sim.screen.ui.root(), TbId::new(SLIDER_ID)).unwrap();
    sim.screen.ui.set_value(slider, 6);
    sim.pump();
    assert_eq!((sim.looking(), sim.round_shown()), (Some(6), 7));
    // Live: as it is.
    press(&mut sim, LIVE_ID);
    assert_eq!(sim.looking(), None);
    assert!(!sim.screen.game.frozen());
    assert_eq!(sim.when_line(), format!("Live: round {}", sim.live().turn()));
    assert!(disabled(&sim, LIVE_ID));
    // L too.
    sim.go_to(2);
    type_char(&mut sim, 'l');
    assert_eq!(sim.looking(), None);
}

#[test]
fn pause_stops_it_until_it_goes_on() {
    let mut sim = watch(continent(FOUR));
    sim.next_round();
    press(&mut sim, PAUSE_ID);
    assert!(sim.paused());
    let steps = sim.timeline().steps().len();
    for t in 1..20 {
        sim.frame(t * 16);
    }
    assert_eq!(sim.timeline().steps().len(), steps, "nothing played while paused");
    assert_eq!(sim.game_line(), "Paused in round 2");
    let ui = &sim.screen.ui;
    assert_eq!(ui.text(ui.find(ui.root(), TbId::new(PAUSE_ID)).unwrap()), Some("Go on"));
    // The past can still be gone to, and the game stays where it is.
    sim.go_to(0);
    assert_eq!(sim.game_line(), "Paused in round 2");
    type_char(&mut sim, ' ');
    assert!(!sim.paused());
    sim.frame(400);
    assert!(sim.timeline().steps().len() > steps);
}

#[test]
fn once_over_it_says_who_won_and_stays() {
    let mut sim = watch(continent(STEADY));
    to_the_end(&mut sim);
    // (Whoever wins: the computer's play changes, and with it the game.)
    let winner = sim.live().winner().expect("a winner");
    let round = sim.live().turn();
    let name = hexlords::state::scenario::side_name(winner);
    let title = format!("{}{}", name[..1].to_uppercase(), &name[1..]);
    assert_eq!(sim.game_line(), format!("Over: {title} won in round {round}"));
    assert!(
        sim.side_lines().iter().any(|l| l.starts_with(&title) && l.contains("the winner")),
        "{:?}",
        sim.side_lines()
    );
    assert!(disabled(&sim, PAUSE_ID));
    assert!(sim.event_lines()[0].ends_with(&format!("{name} wins")), "{:?}", sim.event_lines());
    // Frames go by: nothing more happens, and the slider still goes back.
    let steps = sim.timeline().steps().len();
    sim.frame(100);
    assert_eq!(sim.timeline().steps().len(), steps);
    sim.go_to(5);
    assert_eq!((sim.round_shown(), sim.when_line()), (6, "In the past: round 6"));
    assert_eq!(sim.game_line(), format!("Over: {title} won in round {round}"));
}

#[test]
fn it_stops_when_the_rounds_run_out() {
    let mut sim = watch(continent(FOUR));
    sim.set_rounds(5);
    to_the_end(&mut sim);
    assert_eq!(sim.live().turn(), 6);
    assert_eq!(sim.live().winner(), None);
    assert_eq!(sim.game_line(), "Over: nobody won by round 5");
}

#[test]
fn a_game_kept_opens_again_with_all_its_rounds() {
    let dir = dir("kept");
    let mut sim = watch(continent(STEADY));
    // Nowhere to keep it: it says so.
    sim.keep();
    assert!(sim.keep_problem().is_some());
    sim.set_saves(Some(dir.clone()));
    for _ in 0..3 {
        sim.next_round();
    }
    press(&mut sim, KEEP_ID);
    let path = sim.kept_in().expect("kept").to_path_buf();
    assert_eq!(path, dir.join("continent-1.save"));
    assert!(sim.keep_problem().is_none());
    // Written again as it goes, and at the end.
    to_the_end(&mut sim);
    let (loaded, timeline) = hexlords::save::load_file_marked(&path, round_begins).unwrap();
    assert_eq!(loaded.game.digest(), sim.live().digest());
    assert!(loaded.game.winner().is_some());
    // Opened again: every round to go back to, each as it was.
    let again = Simulation::from_save(&assets(), Size::new(1024, 768), 96, (loaded, timeline)).unwrap();
    assert_eq!(again.timeline().marks(), sim.timeline().marks());
    assert_eq!(again.timeline().state(10).unwrap().digest(), sim.timeline().state(10).unwrap().digest());
    assert_eq!(again.game_line(), sim.game_line());
    // The new game screen lists it to watch, and opens it here.
    let mut shell = Shell::new_game(&assets(), Size::new(1024, 768), 96, None).unwrap();
    shell.keep_games_in(dir.clone());
    let ui = &shell.screen().ui;
    let button = ui.find(ui.root(), TbId::new(&continue_id(0))).unwrap();
    assert_eq!(ui.text(button), Some("Watch"));
    press(&mut shell, &continue_id(0));
    let watched = shell.simulation().expect("watched, not played");
    assert_eq!(watched.live().digest(), sim.live().digest());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_saved_game_with_a_person_is_watched_but_not_played_on() {
    let mut game = continent("red=person,green=steady,blue=steady,yellow=steady");
    game.record(true);
    let start = game.clone();
    // (Red's first turn ended, by hand.)
    game.end_turn();
    let mut agents = hexlords::agents::Agents::for_game(&game).unwrap();
    for _ in 0..3 {
        let side = game.player();
        hexlords::agents::play_turn(&mut game, agents.get_mut(side).unwrap());
    }
    let steps = game.take_steps();
    let text = hexlords::save::text(&game, &steps, &[], 0).unwrap();
    let (loaded, timeline) = hexlords::save::load_marked(&text, round_begins).unwrap();
    assert_eq!(loaded.start.digest(), start.digest());
    let mut sim = Simulation::from_save(&assets(), Size::new(1024, 768), 96, (loaded, timeline)).unwrap();
    assert_eq!(sim.timeline().marks().len(), 2);
    sim.frame(16);
    assert!(sim.stuck().is_some_and(|why| why.contains("red's turn is a person's")), "{:?}", sim.stuck());
    assert!(sim.game_line().starts_with("Stopped in round 2"), "{}", sim.game_line());
    sim.go_to(0);
    assert_eq!(sim.round_shown(), 1);
}

#[test]
fn the_new_game_screen_starts_a_game_of_computers_watched() {
    let mut shell = Shell::new_game(&assets(), Size::new(1024, 768), 96, None).unwrap();
    // Red, the person, to the computer: nobody plays but the computer.
    press(&mut shell, &seat_id(Side::Red, false));
    press(&mut shell, START_ID);
    assert!(shell.session().is_none());
    let sim = shell.simulation().expect("watched");
    assert_eq!(sim.when_line(), "Live: round 1");
    // New game: back to the new game screen.
    sim.screen.ui.key(Some('n'), SpecialKey::None, Modifiers::CTRL, true);
    sim.screen.ui.key(Some('n'), SpecialKey::None, Modifiers::CTRL, false);
    shell.pump();
    assert!(shell.new_game_screen().is_some());
}

#[test]
fn the_help_says_its_keys() {
    let sim = watch(continent(FOUR));
    let help = sim.screen.help();
    let text: String = help.iter().flat_map(|s| &s.rows).map(|(k, w)| format!("{k}: {w}\n")).collect();
    for keys in [
        "[  /  ]",
        "{  /  }",
        "Space,  P,  or  Pause",
        "L,  or  Live",
        "The slider",
        "+S,  or  Keep",
        "Click a stack (any side's)",
        "Click a city",
        "Enter,  Esc",
        "Point at a unit below",
        "crossed out",
    ] {
        assert!(text.contains(keys), "{keys}: {text}");
    }
}

/// Click the middle of a hex of the main map, as the window does (the view
/// first goes to it).
fn click(sim: &mut Simulation, hex: Hex) {
    script::run(sim, &format!("cursor:{}:{},click:{}:{}", hex.row, hex.col, hex.row, hex.col)).unwrap();
}

/// A stack in the field (on no city), of more than one unit if there is
/// one: its hex and its units.
fn a_stack(game: &Game) -> (Hex, Vec<UnitId>) {
    let map = &game.map;
    let mut stacks: Vec<Hex> = map.units().iter().map(|u| u.pos()).filter(|hex| map.city_at(*hex).is_none()).collect();
    stacks.sort_by_key(|hex| std::cmp::Reverse(map.units_at(*hex).len()));
    let hex = *stacks.first().expect("a stack in the field");
    (hex, map.units_at(hex).to_vec())
}

/// The owner's word, 2026-11-28: "Add the stack bar at bottom back and allow
/// the view to click any stacks or cities to view them."
#[test]
fn a_click_on_a_stack_shows_its_units_and_follows_it() {
    let mut sim = watch(continent(FOUR));
    assert_eq!(sim.picked_title(), PICK_WORDS);
    assert!(sim.stack().is_empty());
    for _ in 0..4 {
        sim.next_round();
    }
    sim.toggle_pause();
    let (hex, units) = a_stack(&sim.screen.game);
    click(&mut sim, hex);
    assert_eq!(sim.shown(), Some(hex));
    assert!(
        sim.picked_title().starts_with(&format!("Row {}, column {}: ", hex.row, hex.col)),
        "{}",
        sim.picked_title()
    );
    assert_eq!(sim.stack().len(), units.len(), "a box for each: {:?}", sim.stack());
    // The boxes are the units' (any side's), in their colors, with their
    // numbers.
    let map = &sim.screen.game.map;
    let side = map.units().get(units[0]).unwrap().side();
    let first = (0..=STACK_SLOTS).find_map(|i| sim.box_icon(i)).expect("an icon");
    assert_eq!(first.1, side);
    assert!(sim.stack().iter().all(|n| n.contains(" \u{b7} ")), "{:?}", sim.stack());
    assert!(sim.picked_line().starts_with(&format!("{}: ", title(side_name(side)))), "{}", sim.picked_line());
    // The pointer on a box: all about the unit.
    let first_box = if sim.box_icon(0).is_some() { LEADER_ID.to_string() } else { unit_button_id(0) };
    script::run(&mut sim, &format!("point:{first_box}")).unwrap();
    let tip = sim.tip();
    assert!(!tip.is_empty() && tip[0].contains(&format!("({})", side_name(side))), "{tip:?}");
    // The map rings it.
    assert_eq!(sim.rings(), vec![(hex, SELECTED_BORDER)]);
    // It only looks: nothing is selected, the game is as it was.
    assert!(sim.screen.game.selection().is_empty());
    // As the game goes on, the stack is followed wherever it goes.
    sim.toggle_pause();
    let follow = units[0];
    let mut moved = false;
    for _ in 0..10 {
        sim.next_round();
        let Some(unit) = sim.screen.game.map.units().get(follow) else { break };
        let at = unit.pos();
        assert_eq!(sim.shown(), Some(at), "where it is now");
        assert!(sim.stack().len() == sim.screen.game.map.units_at(at).len());
        moved |= at != hex;
        if moved {
            break;
        }
    }
    assert!(moved, "it went somewhere in 10 rounds");
    // Esc forgets it.
    sim.screen.ui.key(None, SpecialKey::Esc, Modifiers::NONE, true);
    sim.screen.ui.key(None, SpecialKey::Esc, Modifiers::NONE, false);
    sim.pump();
    assert_eq!((sim.shown(), sim.picked_title()), (None, PICK_WORDS));
    assert!(sim.stack().is_empty() && sim.rings().is_empty());
}

#[test]
fn what_was_clicked_shows_as_it_was_in_the_round_shown() {
    let mut sim = watch(continent(FOUR));
    for _ in 0..8 {
        sim.next_round();
    }
    sim.toggle_pause();
    let (hex, units) = a_stack(&sim.screen.game);
    click(&mut sim, hex);
    // Back to a round's beginning: the same stack, where it was then (or,
    // not built yet, where it was last seen, and the line says so).
    for i in (0..sim.timeline().marks().len()).rev() {
        sim.go_to(i);
        let then = sim.timeline().state(i).unwrap();
        match units.iter().find_map(|id| then.map.units().get(*id)) {
            Some(unit) => {
                assert_eq!(sim.shown(), Some(unit.pos()), "round {}", sim.round_shown());
                assert_eq!(sim.stack().len(), then.map.units_at(unit.pos()).len());
            }
            None => assert!(sim.picked_line().starts_with(GONE_WORDS), "{}", sim.picked_line()),
        }
    }
    // Live again: where it is now.
    sim.back_to_live();
    let now = units.iter().find_map(|id| sim.screen.game.map.units().get(*id)).map(|u| u.pos());
    assert_eq!(sim.shown(), Some(now.unwrap_or(hex)));
    // A click in the past shows the past's stack.
    sim.go_to(2);
    let (then, then_units) = a_stack(&sim.screen.game);
    click(&mut sim, then);
    assert_eq!((sim.shown(), sim.stack().len()), (Some(then), then_units.len()));
}

#[test]
fn a_click_on_a_city_shows_it_and_stays_on_it() {
    let mut sim = watch(continent(FOUR));
    for _ in 0..3 {
        sim.next_round();
    }
    let map = &sim.screen.game.map;
    let city = map.cities().iter().find(|c| !map.units_at(c.pos).is_empty()).expect("a city with a garrison");
    let (at, name, garrison) = (city.pos, city.name.clone(), map.units_at(city.pos).len());
    click(&mut sim, at);
    let lines = sim.city();
    assert_eq!(lines[0], name, "{lines:?}");
    assert!(lines.iter().any(|l| l.starts_with("Walls ")) && lines.iter().any(|l| l.contains("Garrison")), "{lines:?}");
    // What it builds, whose ever it is: the watcher sees it all.
    assert!(lines.iter().any(|l| l.contains("Builds") || l.contains("builds") || l.contains('/')), "{lines:?}");
    assert_eq!(sim.stack().len(), garrison, "who stands in it, under the map");
    assert!(sim.picked_title().contains(&format!("({name})")), "{}", sim.picked_title());
    // The game goes on: the panel stays on the city, whoever comes and goes.
    for _ in 0..5 {
        sim.next_round();
        assert_eq!(sim.shown(), Some(at));
        assert_eq!(sim.city()[0], name);
        assert_eq!(sim.stack().len(), sim.screen.game.map.units_at(at).len());
    }
    // A hex with neither: no city in the sidebar.
    let map = &sim.screen.game.map;
    let empty = (0..map.rows())
        .flat_map(|r| (0..map.cols()).map(move |c| Hex::new(r, c)))
        .find(|h| map.city_at(*h).is_none() && map.units_at(*h).is_empty())
        .unwrap();
    click(&mut sim, empty);
    assert!(sim.city().is_empty() && sim.stack().is_empty());
    assert!(sim.picked_title().ends_with("no units"), "{}", sim.picked_title());
}

#[test]
fn a_row_of_the_cities_taken_shows_the_city() {
    let mut sim = watch(continent(FOUR));
    while sim.event_lines() == ["None yet"] {
        sim.next_round();
    }
    sim.toggle_pause();
    press(&mut sim, &event_id(0));
    let city = sim.screen.game.map.city_at(sim.shown().expect("shown")).expect("a city");
    assert!(sim.event_lines()[0].contains(&city.name), "{:?}", sim.event_lines());
    assert_eq!(sim.city()[0], city.name);
}

/// The owner's word, 2026-11-28: "Add the side color to the name or
/// something for quick viewing", "Add a red X or similar to sides when they
/// are out".
#[test]
fn each_side_has_its_color_and_one_out_is_crossed_out() {
    let mut sim = watch(continent(FOUR));
    assert_eq!(sim.crossed_out(), [false; 4]);
    while !sim.live().out().iter().any(|_| true) && sim.live().turn() < 150 && sim.playing() {
        sim.next_round();
    }
    let out = sim.live().out().to_vec();
    assert!(!out.is_empty(), "a side went out");
    let seats: Vec<Side> = sim.screen.game.setup().seats.iter().map(|s| s.side).collect();
    let crossed: Vec<bool> = seats.iter().map(|s| out.contains(s)).collect();
    assert_eq!(sim.crossed_out(), crossed);
    // Back before it went out: not crossed out then.
    sim.go_to(0);
    assert_eq!(sim.crossed_out(), [false; 4]);
}

#[test]
fn watching_and_clicking_change_nothing_of_the_game() {
    let mut sim = watch(continent(STEADY));
    sim.set_rounds(40);
    let mut alone = continent(STEADY);
    while sim.playing() {
        sim.next_round();
        // Clicks on stacks and cities, the boxes pointed at, Enter, the past.
        let (hex, _) = a_stack(&sim.screen.game);
        click(&mut sim, hex);
        script::run(&mut sim, &format!("point:{},enter", unit_button_id(0))).unwrap();
        let city = sim.screen.game.map.cities().iter().next().map(|c| c.pos);
        if let Some(city) = city {
            click(&mut sim, city);
        }
        let marks = sim.timeline().marks().len();
        sim.go_to(marks / 2);
        click(&mut sim, hex);
        sim.back_to_live();
    }
    headless::play(&mut alone, 40, &mut |_, _| {}).unwrap();
    assert_eq!(sim.live().digest(), alone.digest(), "the same game, step for step");
}

/// A random map with eight sides, every side the computer's.
fn eight_sides() -> Game {
    use hexlords::mapgen::config::{Config, Size as MapSize};
    let units = std::fs::read_to_string(assets().join("mapgen/units.txt")).unwrap();
    let mut config = Config { seed: 3, size: Some(MapSize::Named("large")), ..Config::default() };
    config.set("sides", "8").unwrap();
    let made = hexlords::mapgen::generate(&config, &units, "mapgen/units.txt").unwrap();
    let game =
        Game::from_scenario(hexlords::state::Scenario { map: made.map().unwrap(), assets: None, warnings: Vec::new() });
    let mut setup = Setup::solo(&game.map, None, "steady");
    let players: Vec<String> = Setup::sides_of(&game.map).iter().map(|s| format!("{}=steady", side_name(*s))).collect();
    setup.set_players(&players.join(",")).unwrap();
    setup.seed = 7;
    assert_eq!(setup.seats.len(), 8);
    game.with_setup(setup)
}

/// The review, 2026-11-28: with eight sides at 150% (and a city clicked),
/// the sides' lines and the cities taken went off the bottom of a 1024 x
/// 768 window, where nothing could bring them back. Each can be scrolled
/// to now, and then shows in the window, under the buttons.
#[test]
fn eight_sides_at_150_can_all_be_seen() {
    let mut sim = Simulation::new(&assets(), Size::new(1024, 768), 144, eight_sides()).expect("it starts");
    while sim.event_lines() == ["None yet"] && sim.playing() {
        sim.next_round();
    }
    assert!(sim.playing(), "round {}: {:?}", sim.live().turn(), sim.stuck());
    sim.toggle_pause();
    let city = sim.screen.game.map.cities().iter().next().map(|c| c.pos).unwrap();
    click(&mut sim, city);
    assert!(!sim.city().is_empty());
    let find = |sim: &Simulation, id: &str| {
        let ui = &sim.screen.ui;
        ui.find(ui.root(), TbId::new(id)).unwrap_or_else(|| panic!("no {id}"))
    };
    let buttons = sim.screen.area(find(&sim, "sim_buttons"));
    let minimap = sim.screen.area(find(&sim, "mini_map"));
    let viewport = sim.screen.ui.viewport();
    let sides = find(&sim, "sim_sides");
    let mut rows: Vec<_> = sim.screen.ui.children(sides).to_vec();
    rows.push(find(&sim, "sim_events_heading"));
    rows.push(find(&sim, &event_id(0)));
    assert_eq!(rows.len(), 8 * 2 + 2);
    // None is squeezed onto the next.
    let areas: Vec<_> = rows.iter().map(|row| sim.screen.area(*row)).collect();
    for (i, pair) in areas.windows(2).enumerate() {
        assert!(pair[1].y >= pair[0].y + pair[0].h, "rows {i} and {}: {areas:?}", i + 1);
    }
    for (i, row) in rows.into_iter().enumerate() {
        sim.screen.ui.scroll_into_view_recursive(row);
        sim.screen.settle();
        let r = sim.screen.area(row);
        assert!(r.h > 0, "row {i}: {r:?}");
        assert!(r.y >= buttons.y + buttons.h && r.y + r.h <= viewport.h, "row {i}: {r:?} in {viewport:?}");
        // (The minimap, the slider and the buttons stay where they are: the
        // list goes under them, not the whole sidebar.)
        assert_eq!(sim.screen.area(find(&sim, "mini_map")), minimap, "row {i}");
        assert_eq!(sim.screen.area(find(&sim, "sim_buttons")), buttons, "row {i}");
    }
}
