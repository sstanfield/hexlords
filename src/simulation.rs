//! A game the computer plays alone, for a person to watch (the owner's word,
//! 2026-11-27: "When a game is started with only AI players this is a
//! 'simulation' game for a human to observe ... a high level tool to allow a
//! human visibility into simulated games as they unfold").
//!
//! The computer plays as fast as it can, a few milliseconds of every frame
//! ([`FRAME_MS`]: the window stays quick), and nothing is shown moving: the
//! map shows where everything is. The sidebar says, for each side (by its
//! color, crossed out once it is out), its cities, units and gold, what
//! comes in and goes out, or the round it went out in; what happened to the
//! cities, the last first; and where the screen is. A click on a stack, any
//! side's, shows its units in the boxes under the map (`stack_bar`), as the
//! game's screen does, and follows it wherever it goes; a click on a city
//! shows it in the sidebar. Both are what the screen shows, live or past,
//! and only look: nobody gives an order here. A slider goes back to the beginning of any round so far
//! (`replay::Timeline`: the map, the sides and the list are as they were
//! then), while the game goes on; Pause stops it, and Live comes back to it.
//! Once it is over the screen says who won, and stays: the slider still goes
//! back.
//!
//! A game the computer plays alone can be kept in a file (Keep, `save`), and
//! the new game screen opens it here again (or `--replay`); without a
//! window, `--headless --save` writes one.
//!
//! Like the game's screen, a scene on a [`MapScreen`]; it gives no orders of
//! its own: the computer's agents give them all (`agents::play_step`).

use std::path::{Path, PathBuf};

use turbo_ferret::widgets::{ImageWidget, Slider};
use turbo_ferret::{LayoutParams, Modifiers, Size, TbId, Ui, Visibility, WidgetId};

use crate::agents::{self, Agents};
use crate::game::{Game, SEE_ALL, Sight};
use crate::gui::build;
use crate::gui::menu::{ItemWords, Menu, MenuBar};
use crate::gui::{MapCommand, MapKey, RootCommand};
use crate::help::{HelpSection, command_key, fullscreen_keys};
use crate::info;
use crate::orders::Event;
use crate::platform::{Clock, WEB};
use crate::render::{PictureSet, SELECTED_BORDER, side_disc};
use crate::replay::Timeline;
use crate::save::{self, Loaded};
use crate::screen::{FULLSCREEN_ID, HELP_KEYS_ID, MapScreen, QUIT_ID, Scene, ZOOM_IN_ID, ZOOM_OUT_ID};
use crate::setup::Controller;
use crate::stack_bar::{self, BoxShows, Icons, StackBar};
use crate::state::scenario::side_name;
use crate::state::{Hex, Map, Side, UnitId};
use crate::{about, guide};

/// The layout, relative to the asset directory.
pub const LAYOUT: &str = "layouts/simulation.tb.txt";

/// The menus' titles.
pub const MENU_GAME_ID: &str = "menu_game";
pub const MENU_VIEW_ID: &str = "menu_view";
pub const MENU_HELP_ID: &str = "menu_help";
const MENU_TITLES: [(&str, &str); 3] = [(MENU_GAME_ID, "Game"), (MENU_VIEW_ID, "View"), (MENU_HELP_ID, "Help")];
/// The slider over the rounds, and the buttons and items: Pause (or Go on),
/// Live, a round back and on, ten back and on, Keep, New game.
pub const SLIDER_ID: &str = "sim_slider";
pub const PAUSE_ID: &str = "sim_pause";
pub const LIVE_ID: &str = "sim_live";
pub const BACK_ID: &str = "sim_back";
pub const ON_ID: &str = "sim_on";
pub const FAR_BACK_ID: &str = "sim_far_back";
pub const FAR_ON_ID: &str = "sim_far_on";
pub const KEEP_ID: &str = "sim_keep";
pub const NEW_GAME_ID: &str = "sim_new_game";
/// The lines that say where the screen is, and where the game is.
pub const WHEN_ID: &str = "sim_when";
pub const GAME_LINE_ID: &str = "sim_game";
/// The lines under the map: the hex under the cursor, and who or what is
/// there.
pub const STATUS_ID: &str = "status";
pub const HEX_LINE_ID: &str = "hex_line";
/// Under them, the hex last clicked: its heading, and a line about the
/// stack and the city there (the stack's boxes are between the two).
pub const PICKED_ID: &str = "sim_picked";
pub const PICKED_LINE_ID: &str = "sim_picked_line";
/// What the heading says while nothing has been clicked; what the line
/// says when the stack clicked is not on the map in the round shown.
pub const PICK_WORDS: &str = "Click a stack or a city on the map to see it here";
pub const GONE_WORDS: &str = "The stack clicked is not on the map in this round: it was here last.";
/// The most lines the city clicked has in the sidebar.
const CITY_LINES: usize = 6;

/// The id of the `i`th row of the list of what happened to the cities (a
/// click goes to the city).
pub fn event_id(i: usize) -> String {
    format!("sim_event_{i}")
}

/// How long the computer plays in a frame, at most, in ms (the window stays
/// quick: a frame is 16 at 60 a second).
pub const FRAME_MS: u64 = 10;
/// The most steps it plays in a frame, however quick they are.
const STEPS_PER_FRAME: usize = 5000;
/// The rounds a game goes on for at most, unless told otherwise
/// (`--rounds`): then it stops, with nobody the winner.
pub const ROUNDS: u32 = 500;
/// The most rows the list of what happened to the cities has.
const EVENT_ROWS: usize = 200;

/// The share of the window's width the map takes (the sidebar has more
/// room than the game's: the sides' numbers), and the minimap's share of
/// the height. The space between widgets, a line's height, in dp.
const MAP_WIDTH_SHARE: f32 = 0.75;
const MINIMAP_HEIGHT_SHARE: f32 = 0.3;
const SPACING_DP: i32 = 5;
const LINE_DP: i32 = 20;
/// The room a scroll bar takes, in dp (the list of sides and cities taken
/// leaves it).
const SCROLL_BAR_DP: i32 = 18;
/// A side's disc in the list of sides, and the room after it, in dp.
const DISC_DP: i32 = 14;
const DISC_GAP_DP: i32 = 5;

/// A text widget, with what it says now (written only when that changes).
struct Line {
    widget: WidgetId,
    text: String,
}

impl Line {
    fn find(screen: &MapScreen, id: &str) -> Result<Line, String> {
        Ok(Line { widget: find(screen, id)?, text: String::new() })
    }

    fn set(&mut self, screen: &mut MapScreen, text: &str) {
        if self.text != text {
            screen.ui.set_text(self.widget, text);
            self.text = text.to_string();
        }
    }
}

fn find(screen: &MapScreen, id: &str) -> Result<WidgetId, String> {
    screen.ui.find(screen.ui.root(), TbId::new(id)).ok_or(format!("{LAYOUT}: no widget with id {id}"))
}

fn set_visibility(screen: &mut MapScreen, widget: WidgetId, visibility: Visibility) {
    if screen.ui.node(widget).is_some_and(|n| n.visibility() != visibility) {
        screen.ui.set_visibility(widget, visibility);
    }
}

/// The scene's keys and clicks, for the help window (F1).
fn help_section() -> Vec<HelpSection> {
    help_section_for(WEB)
}

/// The scene's keys and clicks for the help, in a browser (`web`) or not: there Ctrl+N is the
/// browser's, and nothing is kept.
pub fn help_section_for(web: bool) -> Vec<HelpSection> {
    let keep = if web { "Keep".to_string() } else { format!("{}+S,  or  Keep", command_key()) };
    let keep_what = if web {
        "Not in a browser: there is nowhere to keep it"
    } else {
        "Keep the game in a file: the new game screen opens it here again (Watch)"
    };
    let new_game = if web { "The Game menu's New game".to_string() } else { format!("{}+N", command_key()) };
    vec![HelpSection::new(
        "Watching the computer play",
        &[
            ("A game of computers only", "Watched here: it plays as fast as it can, nothing shown moving"),
            ("The slider", "Back to the beginning of any round so far (all the way right: live); the game goes on"),
            ("[  /  ]", "A round back  /  on"),
            ("{  /  }", "Ten rounds back  /  on"),
            ("Space,  P,  or  Pause", "Stop the game where it is, or let it go on (Go on)"),
            ("L,  or  Live", "Back to the game as it is now"),
            (
                "The sides",
                "Each side's color, cities, units and gold, taxes (+) and upkeep (-); out: crossed out, and when",
            ),
            (
                "Click a stack (any side's)",
                "Its units in the boxes under the map; it is followed wherever it goes (ringed on the map)",
            ),
            ("Click a city", "It shows in the sidebar, and who stands in it under the map"),
            ("Enter,  Esc", "The same of the hex under the cursor;  forget what was clicked"),
            ("Point at a unit below", "All about it"),
            ("Back in a round", "What was clicked shows as it was then (the same stack, wherever it was)"),
            (
                "Cities taken",
                "\"20: Eskerfall, green to red\": red took it from green in round 20; a click goes to it, and shows it",
            ),
            ("Pointer on the map", "The lines under the map: the hex, who stands there, its city"),
            (&keep, keep_what),
            (&new_game, "The new game screen"),
        ],
    )]
}

pub struct Simulation {
    /// The map screen; its game is the one shown: the game as it is, or a
    /// copy of how it was (`present` is the game as it is meanwhile).
    pub screen: MapScreen,
    present: Option<Box<Game>>,
    /// The mark of the timeline shown, while it is the past.
    looking: Option<usize>,
    /// The game from its start, marked at each round's beginning.
    timeline: Timeline,
    agents: Agents,
    /// How many orders the agent whose turn it is has given in it.
    given: usize,
    paused: bool,
    /// The rounds it goes on for at most.
    rounds: u32,
    /// Why it cannot go on, if it cannot (a side a person plays, in a saved
    /// game opened here).
    stuck: Option<String>,
    /// The round it was in after the last step.
    round: u32,
    menus: MenuBar,
    menu_bar: WidgetId,
    menu_room: WidgetId,
    sidebar: WidgetId,
    slider: WidgetId,
    /// Where the slider was put last, and as how many marks there were.
    slider_at: (usize, usize),
    status: Line,
    hex_line: Line,
    when: Line,
    game_line: Line,
    pause: Line,
    live: WidgetId,
    keep_button: Line,
    /// Two lines for each seat, made as the game starts; the disc of the
    /// seat's color before the first (and whether it shows the side out),
    /// and the room before the second.
    side_lines: Vec<Line>,
    side_discs: Vec<(WidgetId, Option<bool>)>,
    side_gaps: Vec<WidgetId>,
    /// The panel under the map: the hex last clicked, its stack's boxes
    /// (and the units' icons in them), the line about them.
    panel: WidgetId,
    picked_title: Line,
    stack_bar: StackBar,
    icons: Icons,
    picked_line: Line,
    /// What was clicked last, if anything.
    picked: Option<Picked>,
    /// The city at the hex shown there, in the sidebar, a line at a time;
    /// and how many show (the list under them is sized again when that
    /// changes).
    city_lines: Vec<Line>,
    city_shown: usize,
    events: WidgetId,
    /// What scrolls under the buttons: the sides and the list, and their
    /// headings.
    lists_scroll: WidgetId,
    lists: WidgetId,
    headings: [WidgetId; 2],
    /// What the list was made from (how many records it has, the mark shown),
    /// and where each row's city is.
    events_of: Option<(usize, Option<usize>)>,
    event_places: Vec<Hex>,
    /// Who held each city when the minimap was drawn last.
    holders: Vec<Side>,
    /// A press on the map closed a menu: the click it makes does nothing.
    swallow_click: bool,
    /// Where games are kept (`save`), if anywhere; the file this one is
    /// kept in once Keep was pressed, the round it was written in, and
    /// what went wrong if it could not be.
    saves: Option<PathBuf>,
    kept: Option<PathBuf>,
    kept_round: Option<(u32, bool)>,
    keep_problem: Option<String>,
    wants_new_game: bool,
}

/// What was clicked last on the map: the hex, and the stack there to follow
/// (none for a city's hex, which stays put, or an empty one).
struct Picked {
    hex: Hex,
    follow: Vec<UnitId>,
}

impl Simulation {
    /// Watch `game` played from where it is (its beginning), every side the
    /// computer's, in a window of `viewport` pixels at `dpi`.
    pub fn new(assets: &Path, viewport: Size, dpi: i32, game: Game) -> Result<Simulation, String> {
        let mut game = game;
        game.record(true);
        game.watch(false);
        game.take_steps();
        let mut timeline = Timeline::begin(&game);
        timeline.mark(&game);
        Simulation::with_timeline(assets, viewport, dpi, game, timeline)
    }

    /// Draw the units with the set of the map's pictures `set` (none: as
    /// its assets have them). Nobody watching is a side, so every unit is
    /// drawn with the set's pictures of ours.
    pub fn use_pictures(&mut self, set: Option<PictureSet>) {
        self.icons.use_set(set.as_ref());
        self.screen.pictures = set;
        self.stack_bar.forget();
        self.refresh_picked();
    }

    /// The set of the map's pictures the units are drawn with, if one is.
    pub fn pictures(&self) -> Option<&PictureSet> {
        self.screen.pictures.as_ref()
    }

    /// Watch a saved game (`save::load_marked`, with its timeline marked at
    /// each round's beginning, `replay::round_begins`): everything that
    /// happened in it can be gone back to, and it plays on from where it
    /// was.
    pub fn from_save(
        assets: &Path,
        viewport: Size,
        dpi: i32,
        (loaded, timeline): (Loaded, Timeline),
    ) -> Result<Simulation, String> {
        let mut game = loaded.game;
        game.record(true);
        game.watch(false);
        game.take_steps();
        Simulation::with_timeline(assets, viewport, dpi, game, timeline)
    }

    fn with_timeline(
        assets: &Path,
        viewport: Size,
        dpi: i32,
        game: Game,
        timeline: Timeline,
    ) -> Result<Simulation, String> {
        let agents = Agents::for_game(&game)?;
        let icons = Icons::new(assets, game.assets.as_deref());
        let mut screen = MapScreen::new(assets, viewport, dpi, LAYOUT, game)?;
        screen.set_help(help_section());
        screen.set_drag_pans(true);
        let titles = find(&screen, "menu_titles")?;
        let menus = MenuBar::new(&mut screen.ui, titles, &MENU_TITLES);
        // Each side: its disc and its first line, then room as wide and the
        // second.
        let sides = find(&screen, "sim_sides")?;
        let (mut side_lines, mut side_discs, mut side_gaps) = (Vec::new(), Vec::new(), Vec::new());
        let gap = screen.ui.dimension_converter().dp_to_px(DISC_GAP_DP);
        for _ in 0..screen.game.setup().seats.len() {
            let row = build::row(&mut screen.ui, sides, gap);
            side_discs.push((screen.ui.add(row, ImageWidget::new()), None));
            let widget = build::text(&mut screen.ui, row, "");
            side_lines.push(Line { widget, text: String::new() });
            let row = build::row(&mut screen.ui, sides, gap);
            side_gaps.push(build::gap(&mut screen.ui, row, 1));
            let widget = build::text(&mut screen.ui, row, "");
            side_lines.push(Line { widget, text: String::new() });
        }
        let stack_bar = StackBar::make(&mut screen.ui, "stack").map_err(|e| format!("{LAYOUT}: {e}"))?;
        let city = find(&screen, "sim_city")?;
        let mut city_lines = Vec::new();
        for i in 0..CITY_LINES {
            let ui = &mut screen.ui;
            let widget = if i == 0 { build::heading(ui, city, "") } else { build::text(ui, city, "") };
            ui.set_visibility(widget, Visibility::Gone);
            city_lines.push(Line { widget, text: String::new() });
        }
        let round = screen.game.turn();
        let mut sim = Simulation {
            present: None,
            looking: None,
            timeline,
            agents,
            given: 0,
            paused: false,
            rounds: ROUNDS,
            stuck: None,
            round,
            menus,
            menu_bar: find(&screen, "menu_bar")?,
            menu_room: find(&screen, "menu_room")?,
            sidebar: find(&screen, "main_sidebar")?,
            slider: find(&screen, SLIDER_ID)?,
            slider_at: (0, 0),
            status: Line::find(&screen, STATUS_ID)?,
            hex_line: Line::find(&screen, HEX_LINE_ID)?,
            when: Line::find(&screen, WHEN_ID)?,
            game_line: Line::find(&screen, GAME_LINE_ID)?,
            pause: Line::find(&screen, PAUSE_ID)?,
            live: find(&screen, LIVE_ID)?,
            keep_button: Line::find(&screen, KEEP_ID)?,
            side_lines,
            side_discs,
            side_gaps,
            panel: find(&screen, "hex_panel")?,
            picked_title: Line::find(&screen, PICKED_ID)?,
            stack_bar,
            icons,
            picked_line: Line::find(&screen, PICKED_LINE_ID)?,
            picked: None,
            city_lines,
            city_shown: 0,
            events: find(&screen, "sim_events")?,
            lists_scroll: find(&screen, "sim_lists_scroll")?,
            lists: find(&screen, "sim_lists")?,
            headings: [find(&screen, "sim_sides_heading")?, find(&screen, "sim_events_heading")?],
            events_of: None,
            event_places: Vec::new(),
            holders: Vec::new(),
            swallow_click: false,
            saves: None,
            kept: None,
            kept_round: None,
            keep_problem: None,
            wants_new_game: false,
            screen,
        };
        sim.apply_layout_sizes();
        sim.refresh();
        sim.screen.settle();
        Ok(sim)
    }

    /// The game goes on for at most `rounds` rounds (`--rounds`).
    pub fn set_rounds(&mut self, rounds: u32) {
        self.rounds = rounds.max(1);
    }

    /// Games are kept in `dir` (Keep writes this one there), or nowhere.
    pub fn set_saves(&mut self, dir: Option<PathBuf>) {
        self.saves = dir;
    }

    /// Keep the game in this file from now on: it is written now, and again
    /// as each round begins and when it is over.
    pub fn keep_in(&mut self, path: PathBuf) {
        self.kept = Some(path);
        self.kept_round = None;
        self.write_kept();
    }

    /// The file the game is kept in, if it is.
    pub fn kept_in(&self) -> Option<&Path> {
        self.kept.as_deref()
    }

    /// What went wrong when the game was to be kept, if anything.
    pub fn keep_problem(&self) -> Option<&str> {
        self.keep_problem.as_deref()
    }

    /// Keep (the button, the menu, Ctrl+S): in a new file where games are
    /// kept (or the one it is kept in already).
    pub fn keep(&mut self) {
        if self.kept.is_some() {
            self.kept_round = None;
            self.write_kept();
            return;
        }
        let Some(dir) = self.saves.clone() else {
            self.keep_problem = Some("there is nowhere to keep games here".to_string());
            return;
        };
        let Some(name) = self.live().source().map(|s| s.name.clone()) else {
            self.keep_problem = Some("this map was not read from files: it cannot be kept".to_string());
            return;
        };
        self.keep_in(save::fresh(&dir, &name));
    }

    /// Write the game to its file, if it is kept and a round has begun
    /// since it was last written (or it is over).
    fn write_kept(&mut self) {
        let Some(path) = self.kept.clone() else { return };
        let game = self.live();
        let now = (game.turn(), self.over());
        if self.kept_round == Some(now) {
            return;
        }
        let stamp = (crate::platform::clock_nanos() / 1_000_000_000) as u64;
        let Some(text) = save::text(game, self.timeline.steps(), &[], stamp) else {
            self.keep_problem = Some("this map was not read from files: it cannot be kept".to_string());
            self.kept = None;
            return;
        };
        self.kept_round = Some(now);
        self.keep_problem = save::write(&path, &text).err();
    }

    /// The game as it is (not as it was, while that is looked at).
    pub fn live(&self) -> &Game {
        self.present.as_deref().unwrap_or(&self.screen.game)
    }

    /// The game as it is, timeline and all.
    pub fn timeline(&self) -> &Timeline {
        &self.timeline
    }

    /// True once the game is over: a side has won, or the rounds ran out.
    pub fn over(&self) -> bool {
        let game = self.live();
        game.winner().is_some() || game.turn() > self.rounds || game.order().is_empty()
    }

    /// True while the computer plays on (not over, paused or stuck).
    pub fn playing(&self) -> bool {
        !self.over() && !self.paused && self.stuck.is_none()
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    /// Why the game cannot go on, if it cannot.
    pub fn stuck(&self) -> Option<&str> {
        self.stuck.as_deref()
    }

    /// The mark shown, while the screen shows the past.
    pub fn looking(&self) -> Option<usize> {
        self.looking
    }

    /// True once a new game was asked for (the shell starts the new game
    /// screen).
    pub fn wants_new_game(&self) -> bool {
        self.wants_new_game
    }

    /// Pause, or go on (Space, P).
    pub fn toggle_pause(&mut self) {
        if !self.over() {
            self.paused = !self.paused;
        }
    }

    /// The computer plays on for `steps` steps at most (each an order, the
    /// end of a turn, or a beat of a round playing out), or until it cannot:
    /// what a frame does, for its time (`FRAME_MS`). True if it played any.
    pub fn play(&mut self, steps: usize) -> bool {
        self.play_for(steps, None)
    }

    fn play_for(&mut self, steps: usize, ms: Option<u64>) -> bool {
        let clock = Clock::start();
        let mut played = false;
        for _ in 0..steps {
            if !self.playing() || ms.is_some_and(|ms| clock.millis() >= ms) {
                break;
            }
            self.step();
            played = true;
        }
        if played {
            self.write_kept();
        }
        played
    }

    /// One step of the game as it is: the agent whose turn it is gives an
    /// order (or ends its turn), or the round that plays out goes on a beat.
    fn step(&mut self) {
        let game = match &mut self.present {
            Some(game) => game.as_mut(),
            None => &mut self.screen.game,
        };
        if game.playing_out() {
            game.play_out();
        } else {
            let side = game.player();
            match (game.controller(side), self.agents.get_mut(side)) {
                (Some(Controller::Computer(_)), Some(agent)) => {
                    let (_, over) = agents::play_step(game, agent, self.given);
                    self.given = if over { 0 } else { self.given + 1 };
                }
                _ => {
                    self.stuck =
                        Some(format!("{}'s turn is a person's: here the computer only plays", side_name(side)));
                    return;
                }
            }
        }
        self.timeline.push(game.take_steps());
        if game.turn() != self.round {
            self.round = game.turn();
            self.timeline.mark(game);
        }
    }

    /// Play until the next round begins (or the game cannot go on): a
    /// script's `turn`.
    pub fn next_round(&mut self) -> bool {
        let round = self.live().turn();
        let mut played = false;
        while self.playing() && self.live().turn() == round {
            played |= self.play(1);
        }
        self.refresh();
        played
    }

    /// Show the game as it was at the beginning of the round of the `i`th
    /// mark (past the last: as it is). It goes on meanwhile.
    pub fn go_to(&mut self, i: usize) {
        if i >= self.timeline.marks().len() {
            self.back_to_live();
            return;
        }
        let Some(mut state) = self.timeline.state(i) else { return };
        state.map.cursor = self.screen.game.map.cursor;
        match &self.present {
            Some(_) => self.screen.game = state,
            None => self.present = Some(Box::new(std::mem::replace(&mut self.screen.game, state))),
        }
        self.looking = Some(i);
        self.another_state();
    }

    /// Back to the game as it is (Live, L).
    pub fn back_to_live(&mut self) {
        let Some(present) = self.present.take() else { return };
        let cursor = self.screen.game.map.cursor;
        self.screen.game = *present;
        self.screen.game.set_cursor(cursor);
        self.looking = None;
        self.another_state();
    }

    /// The screen shows another state of the game: what was worked out for
    /// the one before goes.
    fn another_state(&mut self) {
        self.screen.redraw_minimap();
        self.screen.sync_game();
        self.events_of = None;
        self.refresh();
    }

    /// `by` rounds on (or back, below 0) from the round shown.
    pub fn step_rounds(&mut self, by: i32) {
        let marks = self.timeline.marks().len();
        let now = self.looking.unwrap_or(marks) as i32;
        self.go_to((now + by).clamp(0, marks as i32) as usize);
    }

    /// The round shown: the beginning of the one marked, or the game's own.
    pub fn round_shown(&self) -> u32 {
        self.screen.game.turn()
    }

    /// What the lines say: where the screen is, where the game is.
    pub fn when_line(&self) -> &str {
        &self.when.text
    }

    pub fn game_line(&self) -> &str {
        &self.game_line.text
    }

    /// The lines about the sides, as they show (the empty ones left out).
    pub fn side_lines(&self) -> Vec<&str> {
        self.side_lines.iter().map(|l| l.text.as_str()).filter(|t| !t.is_empty()).collect()
    }

    /// The list of what happened to the cities, as it shows.
    pub fn event_lines(&self) -> Vec<String> {
        let ui = &self.screen.ui;
        ui.children(self.events).iter().filter_map(|row| ui.text(*row).map(str::to_string)).collect()
    }

    /// The lines under the map.
    pub fn status(&self) -> &str {
        &self.status.text
    }

    pub fn hex_line(&self) -> &str {
        &self.hex_line.text
    }

    /// The hex the panel under the map is about: the one clicked, or where
    /// the stack clicked there is in the round shown (where it was last,
    /// if it is not on the map then). `None` until something is clicked.
    pub fn shown(&self) -> Option<Hex> {
        let picked = self.picked.as_ref()?;
        let units = self.screen.game.map.units();
        Some(picked.follow.iter().find_map(|id| units.get(*id).map(|u| u.pos())).unwrap_or(picked.hex))
    }

    /// The first of the stack clicked still on the map, in the round shown.
    fn followed(&self) -> Option<UnitId> {
        let units = self.screen.game.map.units();
        self.picked.as_ref()?.follow.iter().copied().find(|id| units.get(*id).is_some())
    }

    /// The panel's heading, and its line about the stack and the city.
    pub fn picked_title(&self) -> &str {
        &self.picked_title.text
    }

    pub fn picked_line(&self) -> &str {
        &self.picked_line.text
    }

    /// The numbers under the icons of the stack's boxes that have a unit,
    /// the leader's first.
    pub fn stack(&self) -> Vec<&str> {
        self.stack_bar.numbers()
    }

    /// The picture of the `i`th box (0: the leader's): the image of the
    /// unit's kind, and its side.
    pub fn box_icon(&self, i: usize) -> Option<(&str, Side)> {
        self.stack_bar.icon(i)
    }

    /// The lines of the box the pointer opens over a unit's (none while it
    /// is closed).
    pub fn tip(&self) -> Vec<&str> {
        self.stack_bar.tip(&self.screen.ui)
    }

    /// The lines about the city of the hex shown (none if it has none).
    pub fn city(&self) -> Vec<&str> {
        self.city_lines.iter().map(|l| l.text.as_str()).filter(|t| !t.is_empty()).collect()
    }

    /// Of each side, whether its disc shows it out (crossed out), in the
    /// seats' order.
    pub fn crossed_out(&self) -> Vec<bool> {
        self.side_discs.iter().map(|(_, out)| out.unwrap_or(false)).collect()
    }

    /// Show what is at `hex` in the panel under the map (a click on it, or
    /// Enter): the stack there, followed wherever it goes; or the city
    /// there. It only looks: the game is as it was.
    pub fn choose(&mut self, hex: Hex) {
        let map = &self.screen.game.map;
        if !map.contains(hex) {
            return;
        }
        let follow = if map.city_at(hex).is_some() { Vec::new() } else { map.units_at(hex).to_vec() };
        self.picked = Some(Picked { hex, follow });
        self.refresh_picked();
    }

    /// Size everything from the window's size: the map and its lines, the
    /// minimap, the sidebar's lines; the list has what the sidebar leaves.
    fn apply_layout_sizes(&mut self) {
        let Size { w, h: window_h } = self.screen.ui.viewport();
        let dp = |screen: &MapScreen, dp: i32| screen.ui.dimension_converter().dp_to_px(dp);
        let spacing = dp(&self.screen, SPACING_DP);
        let map_w = (w as f32 * MAP_WIDTH_SHARE).floor() as i32;
        let side_w = (w - map_w - spacing).max(0);
        let ui = &mut self.screen.ui;
        let bar_h = ui.preferred_size_free(self.menu_bar).pref.h;
        ui.set_layout_params(self.menu_bar, Some(LayoutParams::fixed(w.max(0), bar_h)));
        ui.set_layout_params(
            self.menu_room,
            Some(LayoutParams { min_w: Some(0), max_w: Some(w.max(0)), ..LayoutParams::default() }),
        );
        self.screen.set_clear_top(bar_h);
        let h = (window_h - bar_h - spacing).max(0);
        let line_h = dp(&self.screen, LINE_DP);
        let disc = dp(&self.screen, DISC_DP);
        let ui = &mut self.screen.ui;
        for line in [&self.status, &self.hex_line, &self.picked_title, &self.picked_line] {
            ui.set_layout_params(line.widget, Some(LayoutParams::fixed(map_w, line_h)));
        }
        self.stack_bar.size(ui, map_w, map_w);
        for line in self.city_lines.iter().chain([&self.when, &self.game_line]) {
            ui.set_layout_params(line.widget, Some(LayoutParams::fixed(side_w, line_h)));
        }
        // (A side's lines: `size_lists`.)
        for (widget, _) in &self.side_discs {
            ui.set_layout_params(*widget, Some(LayoutParams::fixed(disc, disc)));
        }
        for widget in &self.side_gaps {
            ui.set_layout_params(*widget, Some(LayoutParams::fixed(disc, 1)));
        }
        let narrow = LayoutParams { min_w: Some(0), max_w: Some(side_w), ..LayoutParams::default() };
        ui.set_layout_params(self.sidebar, Some(LayoutParams { max_h: Some(h), ..narrow }));
        let slider_h = ui.preferred_size_free(self.slider).pref.h;
        ui.set_layout_params(self.slider, Some(LayoutParams::fixed(side_w, slider_h)));
        // The map has what the panel under it leaves.
        let panel_h = ui.preferred_size_free(self.panel).pref.h;
        let map_h = (h - spacing - panel_h).max(0);
        let minimap_h = (h as f32 * MINIMAP_HEIGHT_SHARE) as i32;
        self.screen.set_map_sizes(Size::new(map_w, map_h), Size::new(side_w, minimap_h));
        self.size_lists();
    }

    /// The sides and the list of what happened have the height the rest of
    /// the sidebar leaves them, down to the window's bottom, and scroll
    /// there; laid out now (the list was made after the frame's layout). A
    /// side's lines have what its disc leaves of the width, and the scroll
    /// bar when there is one (eight sides, a larger interface).
    fn size_lists(&mut self) {
        let ui = &mut self.screen.ui;
        let dp = |ui: &Ui, dp: i32| ui.dimension_converter().dp_to_px(dp);
        let (spacing, line_h, bar) = (dp(ui, SPACING_DP), dp(ui, LINE_DP), dp(ui, SCROLL_BAR_DP));
        let (disc, disc_gap) = (dp(ui, DISC_DP), dp(ui, DISC_GAP_DP));
        let w = ui.layout_params(self.sidebar).and_then(|lp| lp.max_w).unwrap_or(200);
        let mut top = ui.to_root(self.sidebar, turbo_ferret::Point::ZERO).y;
        for child in ui.children(self.sidebar).to_vec() {
            if child == self.lists_scroll {
                break;
            }
            if ui.node(child).is_some_and(|n| n.visibility() != Visibility::Gone) {
                top += ui.preferred_size_free(child).pref.h + spacing;
            }
        }
        let h = (ui.viewport().h - top).max(dp(ui, 40));
        let overflows = ui.preferred_size_free(self.lists).pref.h > h;
        let inner = if overflows { w - bar } else { w };
        for line in &self.side_lines {
            ui.set_layout_params(line.widget, Some(LayoutParams::fixed((inner - disc - disc_gap).max(0), line_h)));
        }
        for heading in self.headings {
            let heading_h = ui.preferred_size_free(heading).pref.h;
            ui.set_layout_params(heading, Some(LayoutParams::fixed(inner.max(0), heading_h)));
        }
        ui.set_layout_params(self.lists_scroll, Some(LayoutParams::fixed(w, h)));
        if let Some(parent) = ui.parent(self.lists_scroll) {
            ui.invalidate_layout(parent);
        }
        self.screen.settle();
    }

    /// The window was resized.
    pub fn resize(&mut self, viewport: Size) {
        self.screen.ui.set_viewport(viewport);
        self.apply_layout_sizes();
        self.events_of = None;
    }

    /// Bring the panels up to date with the game shown.
    fn refresh(&mut self) {
        let game = &self.screen.game;
        let live = self.live();
        // Where the screen is, and where the game is.
        let when = match self.looking {
            Some(_) => format!("In the past: round {}", game.turn()),
            None => format!("Live: round {}", live.turn()),
        };
        let round = live.turn();
        let state = match (live.winner(), self.over(), &self.stuck) {
            (Some(winner), _, _) => format!("Over: {} won in round {round}", title(side_name(winner))),
            (None, true, _) => format!("Over: nobody won by round {}", self.rounds.min(round)),
            (None, false, Some(_)) => format!("Stopped in round {round}"),
            _ if self.paused => format!("Paused in round {round}"),
            _ if self.looking.is_some() => format!("The game goes on: round {round}"),
            _ => "Playing as fast as it can".to_string(),
        };
        let pause = if self.paused { "Go on" } else { "Pause" };
        let over = self.over();
        // Each side, two lines.
        let mut sides: Vec<String> = Vec::new();
        // (Whether each is out: its disc is crossed out.)
        let mut outs: Vec<bool> = Vec::new();
        for seat in &game.setup().seats {
            let side = seat.side;
            let who = match &seat.controller {
                Controller::Person => "person".to_string(),
                Controller::Computer(agent) => agent.clone(),
            };
            let name = title(side_name(side));
            if game.out().contains(&side) {
                let round = game
                    .history()
                    .iter()
                    .find(|r| matches!(r.event, Event::Out { side: s } if s == side))
                    .map(|r| r.round);
                sides.push(match round {
                    Some(round) => format!("{name} ({who}): out in round {round}"),
                    None => format!("{name} ({who}): out"),
                });
                outs.push(true);
                sides.push(String::new());
                continue;
            }
            let cities = game.map.cities().iter().filter(|c| c.side == side).count();
            let units = game.map.units().of_side(side).count();
            let won = if game.winner() == Some(side) { ", the winner" } else { "" };
            sides.push(format!("{name} ({who}){won}: {cities} {}", if cities == 1 { "city" } else { "cities" }));
            outs.push(false);
            sides.push(format!(
                "{units} {}, gold {} +{} -{}",
                if units == 1 { "unit" } else { "units" },
                game.gold(side),
                game.income(side),
                game.upkeep(side)
            ));
        }
        let status = info::cursor_line_for(game, &SEE_ALL);
        let hex_line = hex_words(&game.map, game.map.cursor);
        let seats: Vec<Side> = game.setup().seats.iter().map(|s| s.side).collect();
        let holders: Vec<Side> = game.map.cities().iter().map(|c| c.side).collect();

        self.when.set(&mut self.screen, &when);
        let state = match (&self.stuck, &self.keep_problem) {
            (_, Some(problem)) => format!("{state}. Not kept: {problem}"),
            (Some(why), None) => format!("{state}: {why}"),
            (None, None) => state,
        };
        self.game_line.set(&mut self.screen, &state);
        self.pause.set(&mut self.screen, pause);
        self.screen.ui.set_disabled(self.pause.widget, over || self.stuck.is_some());
        self.screen.ui.set_disabled(self.live, self.looking.is_none());
        // (Once kept, it is written as it goes: Keep again writes it now.)
        self.keep_button.set(&mut self.screen, if self.kept.is_some() { "Kept" } else { "Keep" });
        self.screen.ui.set_disabled(self.keep_button.widget, self.saves.is_none() || WEB);
        for (line, text) in self.side_lines.iter_mut().zip(&sides) {
            line.set(&mut self.screen, text);
            let shown = if text.is_empty() { Visibility::Gone } else { Visibility::Visible };
            set_visibility(&mut self.screen, line.widget, shown);
        }
        // Each side's color, crossed out once it is out (the owner's word,
        // 2026-11-28: "Add the side color to the name or something for
        // quick viewing", "Add a red X or similar to sides when they are
        // out").
        let disc_px = self.screen.ui.dimension_converter().dp_to_px(DISC_DP);
        for ((widget, shows), (side, out)) in self.side_discs.iter_mut().zip(seats.iter().zip(&outs)) {
            if *shows != Some(*out) {
                let disc = side_disc(*side, *out, disc_px);
                let name = format!("side disc {side:?} {out} {disc_px}");
                let handle = self.screen.ui.image_from_pixels(&name, disc.size, &disc.rgba);
                self.screen.ui.with_widget::<ImageWidget, _>(*widget, |w, cx| w.set_image(cx, handle));
                *shows = Some(*out);
            }
        }
        self.refresh_picked();
        self.status.set(&mut self.screen, &status);
        self.hex_line.set(&mut self.screen, &hex_line);
        if holders != self.holders {
            self.holders = holders;
            self.screen.redraw_minimap();
        }
        self.refresh_slider();
        self.refresh_events();
        // While a menu is open, the pointer on another title opens that one.
        if let Some(title) = self.menus.hovered_title(&self.screen.ui) {
            if self.menus.open_menu(&self.screen.ui).is_some_and(|open| open != title) {
                self.open_menu(title);
            }
        }
    }

    /// The panel under the map and the city in the sidebar: what is at the
    /// hex shown, in the game shown (live or past).
    fn refresh_picked(&mut self) {
        let shown = self.shown();
        // (Where the stack clicked was last, if it is not on the map in
        // another round shown.)
        if let (Some(picked), Some(at)) = (&mut self.picked, shown) {
            picked.hex = at;
        }
        let gone = self.picked.as_ref().is_some_and(|p| !p.follow.is_empty()) && self.followed().is_none();
        let game = &self.screen.game;
        let map = &game.map;
        let ids = shown.map_or(Vec::new(), |hex| map.units_at(hex).to_vec());
        let boxes = stack_bar::boxes(map, &ids);
        let shows: Vec<Option<BoxShows>> = boxes
            .iter()
            .map(|id| {
                let unit = map.units().get((*id)?)?;
                let numbers = info::unit_numbers(unit);
                Some(BoxShows { icon: stack_bar::icon_key(map, unit), numbers, chosen: false, coming: false })
            })
            .collect();
        let leader_word = stack_bar::leader_word(map);
        let tip = self.stack_bar.hovered(&self.screen.ui).and_then(|i| {
            let unit = map.units().get(boxes.get(i).copied().flatten()?)?;
            Some((info::unit_details(map, unit), self.stack_bar.button(i)?))
        });
        let (title, line) = match shown {
            None => (PICK_WORDS.to_string(), String::new()),
            Some(hex) => {
                let words = hex_words(map, hex);
                let line = match gone {
                    true if words.is_empty() => GONE_WORDS.to_string(),
                    true => format!("{GONE_WORDS}  {words}"),
                    false => words,
                };
                (info::hex_title_for(map, hex, &SEE_ALL), line)
            }
        };
        // (Everything is the watcher's to see.)
        let city =
            shown.and_then(|hex| map.city_at(hex)).map_or(Vec::new(), |c| info::city_brief(map, c, info::Known::All));

        self.picked_title.set(&mut self.screen, &title);
        self.picked_line.set(&mut self.screen, &line);
        self.stack_bar.show(&mut self.screen.ui, &mut self.icons, &shows, &leader_word);
        match tip {
            Some((lines, button)) => self.stack_bar.show_tip(&mut self.screen.ui, &lines, Some((button, false))),
            None => self.stack_bar.show_tip(&mut self.screen.ui, &[], None),
        }
        for (i, line) in self.city_lines.iter_mut().enumerate() {
            let text = city.get(i).map_or("", String::as_str);
            line.set(&mut self.screen, text);
            let shown = if text.is_empty() { Visibility::Gone } else { Visibility::Visible };
            set_visibility(&mut self.screen, line.widget, shown);
        }
        let city_shown = city.len().min(CITY_LINES);
        if city_shown != self.city_shown {
            self.city_shown = city_shown;
            self.size_lists();
        }
    }

    /// The slider: a step for each round's beginning, and one more for now.
    /// Moved by the person, the screen goes there; else it is put where the
    /// screen is.
    fn refresh_slider(&mut self) {
        let marks = self.timeline.marks().len();
        let slider = self.slider;
        let value = self.screen.ui.value(slider).as_float().round().max(0.0) as usize;
        let limits = self.screen.ui.with_widget::<Slider, _>(slider, |w, _| w.limits());
        let moved = value != self.slider_at.0 && limits.is_some_and(|(_, max)| max as usize == self.slider_at.1);
        if moved {
            self.slider_at.0 = value.min(marks);
            self.go_to(value);
            return;
        }
        let at = self.looking.unwrap_or(marks);
        if self.slider_at != (at, marks) || limits.is_some_and(|(_, max)| max as usize != marks) {
            self.slider_at = (at, marks);
            self.screen.ui.with_widget::<Slider, _>(slider, |w, cx| {
                w.set_limits(cx, 0.0, marks as f64);
                w.set_value_f(cx, at as f64);
            });
        }
    }

    /// The list of the cities taken and the sides out, the last first, as
    /// of the round shown: made again when that changes.
    fn refresh_events(&mut self) {
        let game = &self.screen.game;
        // (Of the records it shows: not every unit built.)
        let shown = |event: &Event| matches!(event, Event::Taken { .. } | Event::Out { .. } | Event::Won { .. });
        let key = (game.history().iter().filter(|r| shown(&r.event)).count(), self.looking);
        if self.events_of == Some(key) {
            return;
        }
        self.events_of = Some(key);
        let map = &game.map;
        let city = |id| map.cities().get(id);
        let mut rows: Vec<(String, Option<Hex>)> = Vec::new();
        for record in game.history().iter().rev() {
            let row = match &record.event {
                Event::Taken { city: id, from, by, .. } => {
                    let Some(c) = city(*id) else { continue };
                    let from = if *from == Side::Grey { "nobody's" } else { side_name(*from) };
                    (format!("{}: {}, {from} to {}", record.round, c.name, side_name(*by)), Some(c.pos))
                }
                Event::Out { side } => (format!("{}: {} is out", record.round, side_name(*side)), None),
                Event::Won { side } => (format!("{}: {} wins", record.round, side_name(*side)), None),
                _ => continue,
            };
            rows.push(row);
            if rows.len() == EVENT_ROWS {
                break;
            }
        }
        let ui = &mut self.screen.ui;
        for child in ui.children(self.events).to_vec() {
            ui.remove(child);
        }
        let side_w = ui.layout_params(self.sidebar).and_then(|lp| lp.max_w).unwrap_or(200);
        let bar = ui.dimension_converter().dp_to_px(SCROLL_BAR_DP);
        if rows.is_empty() {
            build::text(ui, self.events, "None yet");
        }
        for (i, (words, _)) in rows.iter().enumerate() {
            let row = build::button(ui, self.events, &event_id(i), words);
            ui.set_skin(row, TbId::new("ListRow"));
            build::set_width(ui, row, side_w - bar);
            build::text_from_left(ui, row);
        }
        self.event_places = rows.iter().map(|(_, at)| at.unwrap_or(Hex::new(u16::MAX, u16::MAX))).collect();
        self.size_lists();
    }

    /// The cursor goes to a hex and the view to the middle of it.
    fn look_at(&mut self, hex: Hex) {
        self.screen.game.set_cursor(hex);
        self.screen.view.center_on(hex);
    }

    fn open_menu(&mut self, id: TbId) {
        let Some(menu) = self.menu(id) else { return };
        let root = self.screen.root_window();
        self.menus.open(&mut self.screen.ui, root, &menu);
    }

    /// The menu with the title `id`.
    fn menu(&self, id: TbId) -> Option<Menu> {
        let command = |key: char| format!("{}+{key}", command_key());
        let keys = |key: char| if WEB { String::new() } else { command(key) };
        let marks = self.timeline.marks().len();
        let at = self.looking.unwrap_or(marks);
        let menu = if id == TbId::new(MENU_GAME_ID) {
            let pause = if self.paused { "Go on" } else { "Pause" };
            let menu = Menu::new(MENU_GAME_ID)
                .item(PAUSE_ID, pause, "Space", !self.over() && self.stuck.is_none())
                .item(KEEP_ID, "Keep this game", &command('S'), self.saves.is_some() && !WEB)
                .separator()
                .item(NEW_GAME_ID, "New game", &keys('N'), true);
            if WEB { menu } else { menu.item(QUIT_ID, "Quit", &command('Q'), true) }
        } else if id == TbId::new(MENU_VIEW_ID) {
            let menu = Menu::new(MENU_VIEW_ID)
                .item(BACK_ID, "A round back", "[", at > 0)
                .item(ON_ID, "A round on", "]", at < marks)
                .item(FAR_BACK_ID, "Ten rounds back", "{", at > 0)
                .item(FAR_ON_ID, "Ten rounds on", "}", at < marks)
                .item(LIVE_ID, "Live", "L", self.looking.is_some())
                .separator()
                .item(ZOOM_IN_ID, "Zoom in", "=", true)
                .item(ZOOM_OUT_ID, "Zoom out", "-", true);
            if WEB { menu } else { menu.item(FULLSCREEN_ID, "Fullscreen", fullscreen_keys(), true) }
        } else if id == TbId::new(MENU_HELP_ID) {
            let mut menu = Menu::new(MENU_HELP_ID).item(HELP_KEYS_ID, "Keys and mouse", "F1  or  ?", true).separator();
            for (topic, title) in guide::TOPICS {
                menu = menu.item(topic, title, "", true);
            }
            menu.separator().item(about::ABOUT_ID, about::TITLE, "", true)
        } else {
            return None;
        };
        Some(menu)
    }

    /// The menu open, if one is, and its items.
    pub fn open_menu_items(&self) -> Option<(TbId, Vec<ItemWords<'_>>)> {
        Some((self.menus.open_menu(&self.screen.ui)?, self.menus.items()))
    }

    /// Apply what the widgets recorded since the last call.
    pub fn pump(&mut self) {
        for command in self.screen.take_map_commands() {
            let menu_open = self.menus.open_menu(&self.screen.ui).is_some();
            match command {
                MapCommand::Press(..) | MapCommand::Key(MapKey::Esc) if menu_open => {
                    self.menus.close(&mut self.screen.ui);
                    self.swallow_click = matches!(command, MapCommand::Press(..));
                    continue;
                }
                MapCommand::Press(..) => self.swallow_click = false,
                MapCommand::Click(..) if self.swallow_click => {
                    self.swallow_click = false;
                    continue;
                }
                _ => {}
            }
            // Esc forgets what was clicked, once the help is closed.
            if command == MapCommand::Key(MapKey::Esc) && !self.screen.help_open() {
                self.picked = None;
            }
            self.screen.navigate(command);
            // A click shows what is there; so does Enter, at the cursor.
            match command {
                MapCommand::Click(p, size, _) => {
                    if let Some(hex) = self.screen.pick(p, size) {
                        self.choose(hex);
                    }
                }
                MapCommand::Key(MapKey::Enter) => self.choose(self.screen.game.map.cursor),
                _ => {}
            }
        }
        for command in self.screen.pump_shared() {
            if let RootCommand::Click(id) = command {
                if self.menus.is_title(id) {
                    if self.menus.open_menu(&self.screen.ui) == Some(id) {
                        self.menus.close(&mut self.screen.ui);
                    } else {
                        self.open_menu(id);
                    }
                    continue;
                }
            }
            self.menus.close(&mut self.screen.ui);
            let plain = |mods: Modifiers| !mods.intersects(Modifiers::CTRL | Modifiers::SUPER | Modifiers::ALT);
            let command_held = |mods: Modifiers| mods.intersects(Modifiers::CTRL | Modifiers::SUPER);
            match command {
                RootCommand::Click(id) if id == TbId::new(PAUSE_ID) => self.toggle_pause(),
                RootCommand::Click(id) if id == TbId::new(LIVE_ID) => self.back_to_live(),
                RootCommand::Click(id) if id == TbId::new(BACK_ID) => self.step_rounds(-1),
                RootCommand::Click(id) if id == TbId::new(ON_ID) => self.step_rounds(1),
                RootCommand::Click(id) if id == TbId::new(FAR_BACK_ID) => self.step_rounds(-10),
                RootCommand::Click(id) if id == TbId::new(FAR_ON_ID) => self.step_rounds(10),
                RootCommand::Click(id) if id == TbId::new(KEEP_ID) => self.keep(),
                RootCommand::Click(id) if id == TbId::new(NEW_GAME_ID) => self.wants_new_game = true,
                RootCommand::Click(id) if id == TbId::new(about::ABOUT_ID) => {
                    self.screen.show_topic(about::TITLE, &about::sections());
                }
                RootCommand::Click(id) if guide::TOPICS.iter().any(|(topic, _)| id == TbId::new(topic)) => {
                    let topic = guide::TOPICS.iter().find(|(topic, _)| id == TbId::new(topic)).map(|(t, _)| *t);
                    if let Some((title, sections)) = topic.and_then(|t| guide::topic(&self.screen.game, t)) {
                        self.screen.show_topic(&format!("Help: {}", title.to_lowercase()), &sections);
                    }
                }
                RootCommand::Click(id) => {
                    let row = (0..self.event_places.len()).find(|i| id == TbId::new(&event_id(*i)));
                    if let Some(hex) = row.and_then(|i| self.event_places.get(i)).copied() {
                        if self.screen.game.map.contains(hex) {
                            self.look_at(hex);
                            self.choose(hex);
                        }
                    }
                }
                RootCommand::Key(ch, mods) if command_held(mods) && ch.eq_ignore_ascii_case(&'s') => self.keep(),
                RootCommand::Key(ch, mods) if command_held(mods) && ch.eq_ignore_ascii_case(&'n') => {
                    self.wants_new_game = true;
                }
                RootCommand::Key(ch, mods) if plain(mods) => match ch {
                    ' ' | 'p' | 'P' => self.toggle_pause(),
                    'l' | 'L' => self.back_to_live(),
                    '[' => self.step_rounds(-1),
                    ']' => self.step_rounds(1),
                    '{' => self.step_rounds(-10),
                    '}' => self.step_rounds(10),
                    _ => {}
                },
                _ => {}
            }
        }
        self.refresh();
    }

    /// One frame: the computer plays on for its time, and the panels follow.
    pub fn frame(&mut self, now_ms: u64) {
        self.play_for(STEPS_PER_FRAME, Some(FRAME_MS));
        self.screen.frame(now_ms);
        self.refresh();
    }
}

/// Who stands on a hex and what city is there, in a line: "Red: 2 Militia, 1
/// Riders. Oakford: red's, walls 2, taxes 20, builds Riders 1/3".
fn hex_words(map: &Map, hex: Hex) -> String {
    let mut parts: Vec<String> = Vec::new();
    let units: Vec<_> = map.units_at(hex).iter().filter_map(|id| map.units().get(*id)).collect();
    if let Some(first) = units.first() {
        let mut kinds: Vec<(&str, usize)> = Vec::new();
        for unit in &units {
            match kinds.iter_mut().find(|(name, _)| *name == unit.name) {
                Some((_, n)) => *n += 1,
                None => kinds.push((&unit.name, 1)),
            }
        }
        let kinds: Vec<String> = kinds.iter().map(|(name, n)| format!("{n} {name}")).collect();
        let mut words = format!("{}: {}", title(side_name(first.side())), kinds.join(", "));
        if let Some(duty) = info::duty_words(first) {
            words.push_str(&format!(" ({duty})"));
        } else if !first.route.is_empty() {
            words.push_str(&format!(" (on the way to {})", info::route_words_to(map, &first.route, first.bound)));
        }
        parts.push(words);
    }
    if let Some(city) = map.city_at(hex) {
        let builds = if city.units.is_empty() { "builds nothing".to_string() } else { info::progress_short(map, city) };
        parts.push(format!(
            "{}: {}, walls {}, taxes {}, {builds}",
            city.name,
            info::holder(city.side),
            city.walls,
            city.income
        ));
    }
    parts.join(".  ")
}

/// A word with a capital: "Red".
fn title(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or(String::new(), |c| c.to_uppercase().chain(chars).collect())
}

impl Scene for Simulation {
    fn screen(&self) -> &MapScreen {
        &self.screen
    }

    fn screen_mut(&mut self) -> &mut MapScreen {
        &mut self.screen
    }

    fn resize(&mut self, viewport: Size) {
        Simulation::resize(self, viewport);
    }

    fn pump(&mut self) {
        Simulation::pump(self);
    }

    fn frame(&mut self, now_ms: u64) {
        Simulation::frame(self, now_ms);
    }

    fn marked(&self, _hex: Hex) -> bool {
        false
    }

    /// The stack clicked shows on its hex, whoever else is there.
    fn front_unit(&self) -> Option<UnitId> {
        self.followed()
    }

    /// The hex the panel under the map is about, ringed.
    fn rings(&self) -> Vec<(Hex, [f32; 3])> {
        self.shown().map_or(Vec::new(), |hex| vec![(hex, SELECTED_BORDER)])
    }

    /// The window closes: a game that is kept is written first.
    fn confirm_quit(&mut self) -> bool {
        self.kept_round = None;
        self.write_kept();
        true
    }

    /// The battles of the round shown (the one before it, live) on the
    /// minimap.
    fn battles(&self) -> Vec<(Hex, f32)> {
        let game = &self.screen.game;
        let since = game.turn().saturating_sub(1);
        let mut battles: Vec<(Hex, f32)> = Vec::new();
        for record in game.history().iter().rev().take_while(|r| r.round >= since) {
            if let Event::Battle { at, .. } = &record.event {
                if !battles.iter().any(|(b, _)| b == at) {
                    battles.push((*at, 0.0));
                }
            }
        }
        battles
    }

    fn next_turn(&mut self) -> bool {
        self.next_round()
    }

    fn viewer(&self) -> Option<Side> {
        None
    }

    fn sight(&self) -> &Sight {
        &SEE_ALL
    }
}
