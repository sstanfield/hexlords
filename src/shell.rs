//! The game's window, from start to end: the new game screen, then the game
//! it sets up, and the new game screen again when a game is over and a new
//! one is asked for. The window runs one scene (`app::App`); this is a scene
//! that is now the one, now the other. A game that is left before it is
//! over is kept in a file (`save`), if the shell was told where
//! (`keep_games_in`): the new game screen lists those, to be played on.
//! A game the computer plays alone, new or kept, is watched instead
//! (`simulation`). The set of a map's pictures chosen last goes from one
//! game to the next, and is kept in the settings: by its name.
//!
//! Not a port: the C++ started its demo at once.

use std::path::{Path, PathBuf};

use turbo_ferret::Size;

use crate::new_game::NewGame;
use crate::options_window::Options;
use crate::render::PictureSet;
use crate::screen::{MapScreen, Scene};
use crate::session::Session;
use crate::setup::Controller;
use crate::simulation::Simulation;
use crate::state::{Hex, UnitId};

enum Now {
    NewGame(Box<NewGame>),
    Playing(Box<Session>),
    Watching(Box<Simulation>),
}

/// True if nobody plays `game` but the computer: it is watched
/// (`simulation`), not played.
pub fn computers_only(game: &crate::game::Game) -> bool {
    !game.setup().seats.is_empty() && game.setup().seats.iter().all(|s| s.controller != Controller::Person)
}

pub struct Shell {
    assets: PathBuf,
    now: Now,
    /// The person's options, from one game to the next.
    options: Options,
    /// Where the games in progress are kept, if anywhere (and the
    /// settings, `settings`).
    saves: Option<PathBuf>,
    /// The interface's size the screen is built at, in percent of what the
    /// system says (`app::ui_dpi`), and the system's DPI (the screen's is
    /// the skin's nearest, which does not say it back).
    ui_scale: u32,
    system_dpi: Option<i32>,
    /// The name of the set of a map's pictures chosen last (on the new game
    /// screen, or kept in the settings): a map that has a set of that name
    /// is drawn with it, another with its first.
    pictures: Option<String>,
    /// The maps the new game screen could not read, left out of its list
    /// from then on while the program runs.
    unplayable: Vec<std::path::PathBuf>,
}

impl Shell {
    /// Begin with the new game screen, `chosen` (a map's path) chosen.
    pub fn new_game(assets: &Path, viewport: Size, dpi: i32, chosen: Option<&Path>) -> Result<Shell, String> {
        let screen = NewGame::new(assets, viewport, dpi, chosen)?;
        let now = Now::NewGame(Box::new(screen));
        let (options, ui_scale, system_dpi) = (Options::default(), 100, None);
        let unplayable = Vec::new();
        Ok(Shell {
            assets: assets.to_path_buf(),
            now,
            options,
            saves: None,
            ui_scale,
            system_dpi,
            pictures: None,
            unplayable,
        })
    }

    /// Begin with a game.
    pub fn playing(assets: &Path, session: Session) -> Shell {
        let options = session.options();
        let now = Now::Playing(Box::new(session));
        Shell {
            assets: assets.to_path_buf(),
            now,
            options,
            saves: None,
            ui_scale: 100,
            system_dpi: None,
            pictures: None,
            unplayable: Vec::new(),
        }
    }

    /// Begin by watching a game the computer plays alone.
    pub fn watching(assets: &Path, simulation: Simulation) -> Shell {
        let now = Now::Watching(Box::new(simulation));
        Shell {
            assets: assets.to_path_buf(),
            now,
            options: Options::default(),
            saves: None,
            ui_scale: 100,
            system_dpi: None,
            pictures: None,
            unplayable: Vec::new(),
        }
    }

    /// The set of pictures called `name` was the one chosen last (kept in
    /// the settings; none: no name known): what shows now is drawn with it,
    /// if its map has a set of that name, else with its first (a game from
    /// the command line or a saved one; the new game screen's map).
    pub fn remember_pictures(&mut self, name: Option<String>) {
        if name.is_some() {
            self.pictures = name;
        }
        let name = self.pictures.clone();
        match &mut self.now {
            Now::NewGame(screen) => screen.prefer_pictures(name),
            Now::Playing(session) => {
                let set = PictureSet::for_map(session.screen.game.assets.as_deref(), name.as_deref());
                session.use_pictures(set);
            }
            Now::Watching(simulation) => {
                let set = PictureSet::for_map(simulation.screen.game.assets.as_deref(), name.as_deref());
                simulation.use_pictures(set);
            }
        }
    }

    /// The name of the set of pictures chosen last, if one was.
    pub fn pictures(&self) -> Option<&str> {
        self.pictures.as_deref()
    }

    /// The interface's size the screen was built at (`--ui-scale`, the
    /// environment's, the settings'), and the DPI that made (`app::ui_dpi`
    /// of the system's): for the Options window to show, and to change from.
    pub fn set_ui_scale(&mut self, percent: u32, dpi: i32) {
        self.ui_scale = percent;
        self.system_dpi = Some((dpi * 100 + percent as i32 / 2) / percent.max(1) as i32);
        self.options.ui_scale = percent;
        if let Now::Playing(session) = &mut self.now {
            let options = Options { ui_scale: percent, ..session.options() };
            session.set_options(options);
        }
    }

    /// The screen built again at the size the Options window chose, around
    /// the same game (its windows close); the size kept in the settings.
    fn rebuild(&mut self, viewport: Size, dpi: i32) {
        let Now::Playing(session) = &mut self.now else { return };
        let pictures = session.pictures().cloned();
        let parts = session.take_parts();
        let options = parts.options;
        // The system's DPI (or, not told, from the one it was built at).
        let system = self.system_dpi.unwrap_or((dpi * 100 + self.ui_scale as i32 / 2) / self.ui_scale.max(1) as i32);
        let dpi = crate::app::ui_dpi(system, Some(options.ui_scale));
        match Session::with_options(&self.assets, viewport, dpi, parts.game.clone(), options) {
            Ok(mut fresh) => {
                fresh.use_pictures(pictures);
                fresh.carry(parts);
                self.now = Now::Playing(Box::new(fresh));
                (self.ui_scale, self.options) = (options.ui_scale, options);
                if let Some(dir) = &self.saves
                    && let Err(e) = crate::settings::set_ui_scale(dir, options.ui_scale)
                {
                    crate::platform::complain(&format!("hexlords: {e}"));
                }
            }
            Err(e) => {
                // (The game goes on as it was, at the size it was.)
                crate::platform::complain(&format!("hexlords: the screen was not built again: {e}"));
                if let Now::Playing(session) = &mut self.now {
                    let size = self.ui_scale;
                    let mut parts = parts;
                    parts.options.ui_scale = size;
                    session.put_back(parts);
                }
            }
        }
    }

    /// Keep the games that are not over in files in `dir` (`save`), from
    /// now on: the one being played, if one is, in a new file there; and
    /// the new game screen lists those there are.
    pub fn keep_games_in(&mut self, dir: PathBuf) {
        match &mut self.now {
            Now::NewGame(screen) => screen.set_saves(Some(dir.clone())),
            Now::Playing(session) => keep(session, &dir),
            Now::Watching(simulation) => simulation.set_saves(Some(dir.clone())),
        }
        self.saves = Some(dir);
    }

    /// The new game screen, while it shows.
    pub fn new_game_screen(&mut self) -> Option<&mut NewGame> {
        match &mut self.now {
            Now::NewGame(screen) => Some(screen),
            _ => None,
        }
    }

    /// The game, while it is played.
    pub fn session(&mut self) -> Option<&mut Session> {
        match &mut self.now {
            Now::Playing(session) => Some(session),
            _ => None,
        }
    }

    /// The game the computer plays alone, while it is watched.
    pub fn simulation(&mut self) -> Option<&mut Simulation> {
        match &mut self.now {
            Now::Watching(simulation) => Some(simulation),
            _ => None,
        }
    }

    fn scene(&self) -> &dyn Scene {
        match &self.now {
            Now::NewGame(screen) => screen.as_ref(),
            Now::Playing(session) => session.as_ref(),
            Now::Watching(simulation) => simulation.as_ref(),
        }
    }

    fn scene_mut(&mut self) -> &mut dyn Scene {
        match &mut self.now {
            Now::NewGame(screen) => screen.as_mut(),
            Now::Playing(session) => session.as_mut(),
            Now::Watching(simulation) => simulation.as_mut(),
        }
    }

    /// From the one to the other, if that was asked for.
    fn switch(&mut self) {
        let ui = &self.scene().screen().ui;
        let (viewport, dpi) = (ui.viewport(), ui.dimension_converter().dp_to_px(96));
        if matches!(&self.now, Now::Playing(session) if session.wants_rebuild()) {
            self.rebuild(viewport, dpi);
            return;
        }
        // (What the screen could not read stays out of its list.)
        if let Now::NewGame(screen) = &self.now {
            for map in screen.unplayable() {
                if !self.unplayable.contains(map) {
                    self.unplayable.push(map.clone());
                }
            }
        }
        match &mut self.now {
            Now::NewGame(screen) if screen.wants_to_start() => {
                // (The pictures chosen, if there was a choice: remembered.)
                let pictures = screen.pictures().cloned();
                if let Some(name) = screen.chosen_pictures() {
                    self.pictures = Some(name.to_string());
                    if let Some(dir) = &self.saves
                        && let Err(e) = crate::settings::set_pictures(dir, name)
                    {
                        crate::platform::complain(&format!("hexlords: {e}"));
                    }
                }
                let game = screen.take_game();
                // (Nobody plays it but the computer: it is watched.)
                if computers_only(&game) {
                    match Simulation::new(&self.assets, viewport, dpi, game) {
                        Ok(mut simulation) => {
                            simulation.use_pictures(pictures);
                            simulation.set_saves(self.saves.clone());
                            self.now = Now::Watching(Box::new(simulation));
                        }
                        Err(e) => crate::platform::complain(&format!("hexlords: the game did not start: {e}")),
                    }
                    return;
                }
                match Session::with_options(&self.assets, viewport, dpi, game, self.options) {
                    Ok(mut session) => {
                        session.use_pictures(pictures);
                        if let Some(dir) = &self.saves {
                            keep(&mut session, dir);
                        }
                        self.now = Now::Playing(Box::new(session));
                    }
                    Err(e) => crate::platform::complain(&format!("hexlords: the game did not start: {e}")),
                }
            }
            // A game in progress, to be played on: as it was left.
            Now::NewGame(screen) => {
                let Some(path) = screen.take_resume() else { return };
                // (Its timeline is made as it loads: marked at each round's
                // beginning to be watched, at each of a person's turns to be
                // played.)
                let marks = |game: &crate::game::Game, before| match computers_only(game) {
                    true => crate::replay::round_begins(game, before),
                    false => crate::replay::persons_turns(game, before),
                };
                let now = crate::save::load_file_marked(&path, marks).and_then(|(loaded, timeline)| {
                    // (Its pictures: the set chosen last, if its map has it.)
                    let pictures = PictureSet::for_map(loaded.game.assets.as_deref(), self.pictures.as_deref());
                    // (One the computer plays alone is watched, and goes on
                    // being kept where it was.)
                    if computers_only(&loaded.game) {
                        let mut simulation = Simulation::from_save(&self.assets, viewport, dpi, (loaded, timeline))?;
                        simulation.use_pictures(pictures);
                        simulation.set_saves(self.saves.clone());
                        simulation.keep_in(path);
                        return Ok(Now::Watching(Box::new(simulation)));
                    }
                    let mut session = Session::with_options(&self.assets, viewport, dpi, loaded.game, self.options)?;
                    session.use_pictures(pictures);
                    session.restore(loaded.steps, loaded.seen);
                    session.restore_history(timeline);
                    session.keep_in(path);
                    Ok(Now::Playing(Box::new(session)))
                });
                match now {
                    Ok(now) => self.now = now,
                    Err(why) => screen.resume_failed(why),
                }
            }
            Now::Playing(session) if session.wants_new_game() => {
                // (Left before it is over: kept, to be played on.)
                session.save_now();
                self.options = session.options();
                match NewGame::new(&self.assets, viewport, dpi, None) {
                    Ok(mut screen) => {
                        screen.set_saves(self.saves.clone());
                        screen.prefer_pictures(self.pictures.clone());
                        screen.leave_out(&self.unplayable);
                        self.now = Now::NewGame(Box::new(screen));
                    }
                    Err(e) => crate::platform::complain(&format!("hexlords: {e}")),
                }
            }
            Now::Watching(simulation) if simulation.wants_new_game() => {
                // (Kept, if it is, as it is now.)
                simulation.confirm_quit();
                match NewGame::new(&self.assets, viewport, dpi, None) {
                    Ok(mut screen) => {
                        screen.set_saves(self.saves.clone());
                        screen.prefer_pictures(self.pictures.clone());
                        screen.leave_out(&self.unplayable);
                        self.now = Now::NewGame(Box::new(screen));
                    }
                    Err(e) => crate::platform::complain(&format!("hexlords: {e}")),
                }
            }
            Now::Playing(_) | Now::Watching(_) => {}
        }
    }
}

/// Keep `session`'s game in a new file in `dir`, if it can be kept (it
/// knows the texts its map was read from, and has sides).
fn keep(session: &mut Session, dir: &Path) {
    // (A map with no sides is no game to play on: its file could not be
    // read.)
    if session.screen.game.setup().seats.is_empty() {
        return;
    }
    if let Some(source) = session.screen.game.source() {
        let path = crate::save::fresh(dir, &source.name);
        session.keep_in(path);
    }
}

impl Scene for Shell {
    fn screen(&self) -> &MapScreen {
        self.scene().screen()
    }

    fn screen_mut(&mut self) -> &mut MapScreen {
        self.scene_mut().screen_mut()
    }

    fn resize(&mut self, viewport: Size) {
        self.scene_mut().resize(viewport);
    }

    fn pump(&mut self) {
        self.scene_mut().pump();
        self.switch();
    }

    fn frame(&mut self, now_ms: u64) {
        self.scene_mut().frame(now_ms);
    }

    fn marked(&self, hex: Hex) -> bool {
        self.scene().marked(hex)
    }

    fn front_unit(&self) -> Option<UnitId> {
        self.scene().front_unit()
    }

    fn mark_color(&self) -> [f32; 4] {
        self.scene().mark_color()
    }

    fn outlined(&self) -> &[Hex] {
        self.scene().outlined()
    }

    fn rings(&self) -> Vec<(Hex, [f32; 3])> {
        self.scene().rings()
    }

    fn flash(&self) -> Option<(Hex, [f32; 4])> {
        self.scene().flash()
    }

    fn battles(&self) -> Vec<(Hex, f32)> {
        self.scene().battles()
    }

    fn flags(&self) -> &[(Hex, u8)] {
        self.scene().flags()
    }

    fn minimap_marks(&self) -> crate::render::MiniMarks {
        self.scene().minimap_marks()
    }

    fn moving(&self) -> Vec<crate::render::Moving> {
        self.scene().moving()
    }

    // (Not forwarded, the window drew the game's map while a battle was
    // still to be shown: a stack that lost was not seen going up to it, the
    // dead were gone and a city taken had its new holder's color before
    // the attackers got there, the owner's word, 2026-12-09.)
    fn shown_map(&self) -> Option<&crate::state::Map> {
        self.scene().shown_map()
    }

    fn confirm_quit(&mut self) -> bool {
        self.scene_mut().confirm_quit()
    }

    fn next_turn(&mut self) -> bool {
        self.scene_mut().next_turn()
    }

    fn viewer(&self) -> Option<crate::state::Side> {
        self.scene().viewer()
    }

    fn sight(&self) -> &crate::game::Sight {
        self.scene().sight()
    }
}
