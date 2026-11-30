//! The map editor without its window: a map screen (the main map, the minimap)
//! with the editor's sidebar, and what the player's input does to the map. Like
//! the game's session it needs no graphics context, so tests drive it.
//!
//! Three modes (the owner's word, 2026-11-26: "allow the mapeditor to edit
//! any and all aspects of a map not just terrain"): the terrain, painted on
//! the map; the cities; the kinds of unit (`forms`: a panel over the map).
//! A map directory's `units.txt` and `cities.txt` are kept as records
//! (`records`), with their comments; every change to them is checked by the
//! game's reader, the map is made again from them (its cities in their
//! sides' colors), and it is a step that Undo takes back.
//!
//! What is typed in a field of the panel goes into the records when the
//! person leaves the field: for another field, a button (another city, a
//! mode, Save, Undo ...), the map, Enter; and before the window closes or
//! is resized (the owner's word, 2026-11-28: "changing city and units is
//! still easy to lose changes. Keep track of these changes even when
//! changing to other screens and save them all on save ... Undo should work
//! on these and the 'apply' buttons should not be needed anymore"). Each
//! field's edit is a step. One the game cannot read is kept as a draft: the
//! form shows it, with why, until it is mended or undone; it is not written.
//!
//! The widgets hold nothing: the sidebar's buttons and the keys arrive as
//! commands (`hexlords::gui`), and everything the editor knows is here.

use std::path::{Path, PathBuf};

use hexlords::game::{Game, describe_terrain};
use hexlords::gui::{MapCommand, MapKey, RootCommand};
use hexlords::help::{HelpSection, command_key};
use hexlords::render::PictureSet;
use hexlords::render::map_renderer::is_stack_image;
use hexlords::screen::{MapScreen, Scene};
use hexlords::state::{Hex, Map, TileType, scenario};
use turbo_ferret::edit::CaretPos;
use turbo_ferret::widgets::EditField;
use turbo_ferret::{LayoutParams, Modifiers, Point, Size, SpecialKey, TbId, WidgetId, tbid};

use crate::brush::{MAX_RADIUS, footprint, region};
use crate::forms::{self, Mode, Panel, Scope, View};
use crate::history::{History, Texts, Undone};
use crate::records::{Line, Record, Records};

/// The layout, relative to the asset directory.
pub const LAYOUT: &str = "layouts/editor.tb.txt";

/// In an autosave directory: what the map's files were when the changes
/// kept there were begun (`base_of`).
pub const BASED_ON: &str = "based-on.txt";

/// The sidebar's width, the status line's height and the space between the
/// widgets (`spacing: 5` in the layout), in dp.
const SIDEBAR_DP: i32 = 270;
const STATUS_DP: i32 = 24;
const SPACING_DP: i32 = 5;
/// The height the sidebar's buttons and fields need below the minimap, in dp.
const CONTROLS_DP: i32 = 530;
/// The minimap is never lower than this, in dp.
const MIN_MINIMAP_DP: i32 = 60;
/// A drag paints every hex it crosses: between two pointer positions the brush
/// is put down this many pixels apart at most, less than any hex is wide.
const STROKE_STEP_PX: i32 = 4;

/// Laid over the hexes the brush would paint: light enough to see what has
/// been painted under it.
const BRUSH_TINT: [f32; 4] = [1.0, 1.0, 1.0, 0.25];

/// What a press on the map does.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Tool {
    /// Give the hexes under the brush the chosen terrain; a drag paints a line.
    Paint,
    /// Give the chosen terrain to the hex and to every hex of its terrain that
    /// is connected to it.
    Fill,
    /// Lay a road on the hex (over water: a bridge); a drag lays it along the
    /// way. The terrain stays.
    Road,
    /// Take the hex's road away.
    Unroad,
}

impl Tool {
    /// The tool's button in the sidebar.
    fn button(self) -> TbId {
        match self {
            Tool::Paint => tbid!("tool_paint"),
            Tool::Fill => tbid!("tool_fill"),
            Tool::Road => tbid!("tool_road"),
            Tool::Unroad => tbid!("tool_unroad"),
        }
    }

    const ALL: [Tool; 4] = [Tool::Paint, Tool::Fill, Tool::Road, Tool::Unroad];

    /// True for the tools a drag goes on with.
    fn strokes(self) -> bool {
        self != Tool::Fill
    }
}

/// Something that throws unsaved changes away, and so has to be asked twice.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum Discard {
    Quit,
    Open,
    New,
}

/// The sidebar's widgets the editor reads or writes.
struct Widgets {
    sidebar: WidgetId,
    status: WidgetId,
    file: WidgetId,
    rows: WidgetId,
    cols: WidgetId,
    undo: WidgetId,
    redo: WidgetId,
}

/// The editor's keys and clicks, for the help window (F1).
fn help_section() -> HelpSection {
    let cmd = command_key();
    let (save, undo, redo) = (format!("{cmd}+S"), format!("{cmd}+Z"), format!("{cmd}+Shift+Z  or  {cmd}+Y"));
    HelpSection::new(
        "Editing",
        &[
            ("A terrain's letter", "Choose it, and paint it at the cursor (the buttons say which)"),
            ("Click or drag on the map", "Use the tool: paint, fill, lay a road or take one up"),
            ("Enter  or  Space", "Use the tool at the cursor"),
            ("[  /  ]", "A smaller  /  bigger brush"),
            ("The buttons beside the map", "The terrain, the tool, the brush, Undo, Redo, Save, Open, New"),
            ("Enter  or  Esc, in a field", "Give the keys back to the map"),
            ("Open, New, quitting", "Ask a second time when the map has changes not saved"),
            ("Changes not saved", "Kept as you go; the map opened again has them back (Open again: the file)"),
            (
                "Its files changed since",
                "The changes kept are not put back over them: the status line says where they are",
            ),
            ("Terrain, Cities, Units", "The modes: paint the map, or edit its cities or its kinds of unit"),
            (
                "A city or a unit in a list",
                "Choose it: its fields beside the list (and the city, ringed on the minimap)",
            ),
            ("A city on the minimap, there", "Choose it (the nearest to the click), and show it in the list"),
            (
                "Leaving a field (Enter, Tab, a click)",
                "What it says goes into the map, a step Undo takes back; nothing to apply",
            ),
            ("A field the game cannot read", "Stays as typed, with why; not saved until it is mended (or undone)"),
            ("Unit, beside what a city builds", "That kind: for all its cities, or as a copy for this city alone"),
            ("Move the city", "Then a click on the map (or Enter at the cursor): it goes there, with all it has"),
            ("Esc, in the cities or units", "Back to the terrain (while a city moves: it stays)"),
            (&save, "Save"),
            (&undo, "Undo"),
            (&redo, "Redo"),
        ],
    )
}

pub struct Editor {
    pub screen: MapScreen,
    widgets: Widgets,
    brush: TileType,
    /// The brush's size: 0 is one hex, 1 is seven, 2 is nineteen.
    radius: u8,
    tool: Tool,
    history: History,
    /// A drag is painting: the pointer's last position in the map area.
    stroke: Option<Point>,
    /// The file the map was read from or last written to.
    path: Option<PathBuf>,
    /// The map differs from the file.
    modified: bool,
    /// The thing that was refused once because of unsaved changes.
    armed: Option<Discard>,
    /// What the last action has to say, for the status line.
    message: String,
    /// The hexes the brush would paint at the cursor (shown when it is larger
    /// than the cursor's own hex).
    preview: Vec<Hex>,
    /// What the status line shows now.
    status: String,
    /// The asset directory (the pictures for a unit's `image`).
    assets: PathBuf,
    /// The map's units and cities (empty for a single terrain file), and
    /// whether it has them (a map directory).
    units: Records,
    cities: Records,
    has_records: bool,
    /// Why a file of the map directory's units or cities could not be read
    /// (not text, not to be opened), if one could not: the map is edited as
    /// its terrain alone, and that file is never written over.
    unreadable: Option<String>,
    mode: Mode,
    panel: Option<Panel>,
    /// The city and the kind of unit chosen (their records' places), and how
    /// the unit is edited in city mode.
    city: Option<usize>,
    unit: Option<usize>,
    scope: Scope,
    /// The pictures a unit's `image` may name.
    pictures: Vec<String>,
    /// The city being moved (its record's place): the next click on the map
    /// says where to.
    moving: Option<usize>,
    /// Where the changes not saved are kept as they are made (`autosave`),
    /// if anywhere; and the map whose changes were restored from there.
    autosaves: Option<PathBuf>,
    restored: Option<PathBuf>,
    /// A change not kept in the autosave directory yet.
    unkept: bool,
    /// What the map's files were when it was read or last saved
    /// (`base_of`): the autosave says so, and is not restored over files
    /// changed since.
    base: String,
    /// The edits of the forms the game could not read, oldest first.
    drafts: Vec<Draft>,
    /// The widget that had the keyboard at the end of the last pump.
    focus_seen: Option<WidgetId>,
}

/// An edit of a record's form that the game could not read: what the
/// person typed, shown in the form in place of the record (with why) until
/// it is mended, or undone. It is not in the map, and not saved.
#[derive(Clone, Debug)]
struct Draft {
    /// `c`, a city's form; `u`, a unit's.
    form: char,
    /// The record it is of (its head).
    head: String,
    /// What the form said.
    read: Vec<(String, Vec<String>)>,
    why: String,
    /// When it was made, among the steps of the history (`History::stamp`).
    stamp: u64,
}

fn terrain_id(kind: TileType) -> TbId {
    TbId::new(&format!("terrain_{}", kind.to_char()))
}

const BRUSH_IDS: [TbId; MAX_RADIUS as usize + 1] = [tbid!("brush_1"), tbid!("brush_7"), tbid!("brush_19")];

impl Editor {
    /// Set up the UI for a window of `viewport` pixels at `dpi` with the skin and
    /// the layout from the asset directory, editing `map`, which came from (or
    /// will be saved to) `path`.
    pub fn new(assets: &Path, viewport: Size, dpi: i32, map: Map, path: Option<PathBuf>) -> Result<Editor, String> {
        let mut screen = MapScreen::new(assets, viewport, dpi, LAYOUT, Game::new(map))?;
        screen.set_help(vec![help_section()]);
        let find = |name: &str| {
            screen.ui.find(screen.ui.root(), TbId::new(name)).ok_or(format!("{LAYOUT}: no widget with id {name}"))
        };
        let widgets = Widgets {
            sidebar: find("sidebar")?,
            status: find("status")?,
            file: find("file_name")?,
            rows: find("new_rows")?,
            cols: find("new_cols")?,
            undo: find("undo")?,
            redo: find("redo")?,
        };
        let mut editor = Editor {
            screen,
            widgets,
            brush: TileType::Grass,
            radius: 0,
            tool: Tool::Paint,
            history: History::new(),
            stroke: None,
            path,
            modified: false,
            armed: None,
            message: String::new(),
            preview: Vec::new(),
            status: String::new(),
            assets: assets.to_path_buf(),
            units: Records::empty("unit"),
            cities: Records::empty("city"),
            has_records: false,
            unreadable: None,
            mode: Mode::Terrain,
            panel: None,
            city: None,
            unit: None,
            scope: Scope::All,
            pictures: Vec::new(),
            moving: None,
            autosaves: None,
            restored: None,
            unkept: false,
            base: String::new(),
            drafts: Vec::new(),
            focus_seen: None,
        };
        if let Some(path) = editor.path.as_ref().filter(|p| !p.exists()) {
            editor.message = format!("{} is not there yet: save to make it", path.display());
        }
        if let Some(path) = editor.path.clone().filter(|p| p.is_dir()) {
            editor.load_records(&path);
        }
        editor.base = editor.path.as_deref().map(base_of).unwrap_or_default();
        editor.find_pictures();
        editor.show_map_in_fields();
        editor.apply_layout_sizes();
        editor.screen.settle();
        editor.refresh();
        Ok(editor)
    }

    /// The map being edited.
    pub fn map(&self) -> &Map {
        &self.screen.game.map
    }

    pub fn brush(&self) -> TileType {
        self.brush
    }

    pub fn radius(&self) -> u8 {
        self.radius
    }

    pub fn tool(&self) -> Tool {
        self.tool
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// True if the map differs from its file.
    pub fn modified(&self) -> bool {
        self.modified
    }

    /// True if the map differs from its file, or a form has an edit the
    /// game cannot read (which the file does not have either).
    fn unsaved(&self) -> bool {
        self.modified || !self.drafts.is_empty()
    }

    /// The edits of the forms the game could not read, kept in the forms:
    /// the head of each one's record, and why.
    pub fn drafts(&self) -> Vec<(String, String)> {
        self.drafts.iter().map(|d| (d.head.clone(), d.why.clone())).collect()
    }

    /// What the last action had to say.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The status line's text.
    pub fn status(&self) -> &str {
        &self.status
    }

    /// The map fills the window but for the sidebar on the right (the minimap at
    /// its top, as wide as the sidebar and as high as the map's shape asks, or
    /// lower in a low window) and the status line at the bottom. Called again when the window or the map
    /// changes size.
    fn apply_layout_sizes(&mut self) {
        let Size { w, h } = self.screen.ui.viewport();
        let dp = |v: i32| self.screen.ui.dimension_converter().dp_to_px(v);
        let (spacing, status_h) = (dp(SPACING_DP), dp(STATUS_DP));
        let sidebar_w = dp(SIDEBAR_DP).min(w * 2 / 5);
        // A spacing between the map and the sidebar, and one at the window's edge.
        let map = Size::new((w - sidebar_w - 2 * spacing).max(0), (h - status_h - spacing).max(0));
        // As high as the map's shape asks, if that leaves room for the rest of
        // the sidebar.
        let snug = (sidebar_w as f32 * self.screen.mini_view.shape()) as i32;
        let room = (map.h - dp(CONTROLS_DP)).max(dp(MIN_MINIMAP_DP));
        let minimap = Size::new(sidebar_w, snug.min(room));
        self.screen.set_map_sizes(map, minimap);
        self.screen.ui.set_layout_params(self.widgets.sidebar, Some(LayoutParams::fixed(sidebar_w, map.h)));
        self.screen.ui.set_layout_params(self.widgets.status, Some(LayoutParams::fixed(w, status_h)));
    }

    /// The window was resized.
    pub fn resize(&mut self, viewport: Size) {
        self.keep_forms();
        self.screen.ui.set_viewport(viewport);
        self.apply_layout_sizes();
        self.screen.settle();
        self.show_panel();
    }

    /// Apply what the widgets recorded since the last call. The host calls this
    /// after every input event it forwards to the UI.
    pub fn pump(&mut self) {
        let commands = self.screen.take_map_commands();
        // Anything done but moving the pointer: the fields' edits first.
        if commands.iter().any(|c| !matches!(c, MapCommand::Hover(..))) {
            self.keep_forms();
        }
        for command in commands {
            self.screen.navigate(command);
            match command {
                // Moving a city: the press says where to.
                MapCommand::Press(p, size) if self.moving.is_some() => {
                    if let Some(hex) = self.screen.pick(p, size) {
                        self.move_city(hex);
                    }
                }
                MapCommand::Key(MapKey::Enter) if self.moving.is_some() => self.move_city(self.map().cursor),
                MapCommand::Key(MapKey::Esc) if self.moving.is_some() => {
                    self.moving = None;
                    self.message = "The city stays where it was".to_string();
                    self.show_panel();
                }
                MapCommand::Press(p, size) => {
                    if let Some(hex) = self.screen.pick(p, size) {
                        self.use_tool(hex);
                    }
                    if self.tool.strokes() {
                        self.stroke = Some(p);
                    }
                }
                MapCommand::Hover(p, size) => {
                    if let Some(last) = self.stroke {
                        self.paint_line(last, p, size);
                        self.stroke = Some(p);
                    }
                }
                MapCommand::Release => {
                    self.stroke = None;
                    self.step_done();
                }
                MapCommand::Key(MapKey::Enter) if self.mode == Mode::Terrain => self.use_tool_at_cursor(),
                // Esc, in the cities or the units: back to the terrain.
                MapCommand::Key(MapKey::Esc) if self.mode != Mode::Terrain => self.set_mode(Mode::Terrain),
                _ => {}
            }
        }
        let shared = self.screen.pump_shared();
        let picked = self.screen.take_minimap_pick();
        if picked.is_some() || !shared.is_empty() {
            self.keep_forms();
        }
        if let Some(hex) = picked {
            self.minimap_picked(hex);
        }
        for command in shared {
            match command {
                RootCommand::Click(id) => self.clicked(id),
                RootCommand::Key(ch, mods) => self.key(ch, mods),
                // Esc, in the cities or the units, with the map's keys: back
                // to the terrain.
                RootCommand::Special(SpecialKey::Esc, _) if self.mode != Mode::Terrain && self.map_has_focus() => {
                    self.set_mode(Mode::Terrain)
                }
                // Enter or Esc in a text field: back to the map (and what
                // the field says, kept).
                RootCommand::Special(SpecialKey::Enter | SpecialKey::Esc, _) => {
                    self.focus_map();
                    self.keep_forms();
                }
                _ => {}
            }
        }
        // The keyboard has left a field of the forms (for another, or for
        // the map): what it says is kept. (Not while a button is held: the
        // panel built again would lose its click.)
        let focus = self.screen.ui.focused();
        if self.screen.ui.captured().is_none() && (focus != self.focus_seen || !self.form_field_focused()) {
            self.keep_forms();
            self.focus_seen = self.screen.ui.focused();
        }
        // The buttons and the keys may have changed the map.
        self.screen.sync_game();
        // What changed is kept, between strokes (not at every hex of one).
        if self.stroke.is_none() {
            self.autosave();
        }
        self.refresh();
    }

    /// Keep the changes not saved in `dir` as they are made (the owner's
    /// word, 2026-11-26: "It is very easy to accidentally not save mapeditor
    /// changes, should save as we go I think, maybe in a temp dir until the
    /// main save button is pressed"): a directory for each map, written
    /// after every change and gone when the map is saved. If the map has
    /// one there now, its changes are restored.
    pub fn keep_autosaves_in(&mut self, dir: PathBuf) {
        self.autosaves = Some(dir);
        self.restore_autosave();
    }

    /// Where the changes not saved of the map being edited are kept: a
    /// directory named for its file, the whole of its path (the same name
    /// before the file is there as after).
    pub fn autosave_dir(&self) -> Option<PathBuf> {
        let root = self.autosaves.as_ref()?;
        let full = whole_path(self.path.as_ref()?);
        let name: String =
            full.to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
        Some(root.join(name.trim_matches('_')))
    }

    /// Keep the map as it is in its autosave directory, if it has changes
    /// not saved and one has not been kept since (`unkept`); else there is
    /// none to keep.
    fn autosave(&mut self) {
        if !std::mem::take(&mut self.unkept) {
            return;
        }
        let Some(dir) = self.autosave_dir() else { return };
        if !self.modified {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        let mut files = vec![(BASED_ON, self.base.clone()), (scenario::TERRAIN_FILE, self.map().to_text())];
        if self.has_records {
            files.push((scenario::UNITS_FILE, self.units.to_text()));
            files.push((scenario::CITIES_FILE, self.cities.to_text()));
        }
        let written = std::fs::create_dir_all(&dir).map_err(|e| e.to_string()).and_then(|_| {
            files.iter().try_for_each(|(name, text)| {
                hexlords::files::write_whole(&dir.join(name), text.as_bytes()).map_err(|e| e.to_string())
            })
        });
        if let Err(e) = written {
            self.message = format!("The changes could not be kept as they are made: {e}");
        }
    }

    /// The changes not saved that the map's autosave directory has, if it
    /// has some that differ from its files: in place of what was read, as
    /// changes not saved (Save keeps them; Open, the file as it was). Kept
    /// as they were even if the cities do not fit the terrain (painted
    /// over, as the editor lets them be between steps): the status line
    /// says why, and the work is not lost to it.
    fn restore_autosave(&mut self) {
        let Some(dir) = self.autosave_dir().filter(|d| d.join(scenario::TERRAIN_FILE).is_file()) else { return };
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).ok();
        let Some(terrain) = read(scenario::TERRAIN_FILE) else { return };
        // (Of a map whose units or cities cannot be read, the terrain alone:
        // they are not edited, nor written.)
        let unreadable = self.unreadable.clone();
        let (units, cities) = match unreadable {
            None => (read(scenario::UNITS_FILE), read(scenario::CITIES_FILE)),
            Some(_) => (None, None),
        };
        let same = terrain == self.map().to_text()
            && units.as_deref().is_none_or(|u| u == self.units.to_text())
            && cities.as_deref().is_none_or(|c| c == self.cities.to_text());
        if same {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        // Made to the files as they were: changed since (by hand, by
        // another editor), they are not written over. The changes are set
        // aside where the person can get them.
        if read(BASED_ON).is_none_or(|based| based != self.base) {
            let name = dir.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
            let aside = (1..)
                .map(|n| dir.with_file_name(format!("{name}-not-restored-{n}")))
                .find(|d| !d.exists())
                .unwrap_or_default();
            let path = self.path.as_ref().map_or(String::new(), |p| p.display().to_string());
            self.message = match std::fs::rename(&dir, &aside) {
                Ok(()) => format!(
                    "Not restored: the changes not saved last time were made to {path} as it was before it \
                     changed on the disk. They are kept in {}",
                    aside.display()
                ),
                Err(e) => format!(
                    "Not restored: the changes not saved last time were made to {path} as it was before it \
                     changed on the disk. They are in {} (not moved aside: {e}), and the next change is kept \
                     there instead",
                    dir.display()
                ),
            };
            return;
        }
        let map = match Map::parse(&terrain) {
            Ok(map) => map,
            Err(e) => {
                self.message = format!("The changes kept were not restored ({}): {e}", dir.display());
                return;
            }
        };
        let path = self.path.clone();
        self.replace_map(map, path.clone());
        // (The map's set of pictures, which `replace_map` let go.)
        self.find_pictures();
        self.unreadable = unreadable;
        if let (Some(u), Some(c)) = (units, cities) {
            (self.units, self.cities, self.has_records) =
                (Records::parse("unit", &u), Records::parse("city", &c), true);
        }
        self.modified = true;
        self.unkept = true;
        self.restored = path;
        self.message =
            "Restored the changes not saved last time: Save keeps them; Open reads the file as it was".into();
        if let Err(e) = self.rebuild() {
            self.message.push_str(&format!(". The cities do not fit the terrain: {e}"));
        }
        self.show_panel();
    }

    fn focus_map(&mut self) {
        let map = self.screen.map_widget();
        self.screen.ui.set_focus(map);
    }

    fn map_has_focus(&self) -> bool {
        self.screen.ui.focused() == Some(self.screen.map_widget())
    }

    /// A button of the sidebar.
    fn clicked(&mut self, id: TbId) {
        if let Some(kind) = TileType::ALL.into_iter().find(|k| terrain_id(*k) == id) {
            self.set_brush(kind);
        } else if let Some(radius) = BRUSH_IDS.iter().position(|b| *b == id) {
            self.set_radius(radius as u8);
        } else if let Some(tool) = Tool::ALL.into_iter().find(|tool| tool.button() == id) {
            self.set_tool(tool);
        } else if id == tbid!("undo") {
            self.undo();
        } else if id == tbid!("redo") {
            self.redo();
        } else if id == tbid!("save") {
            self.save();
        } else if id == tbid!("open") {
            self.open();
        } else if id == tbid!("new") {
            self.new_map();
        } else if id == tbid!("mode_terrain") {
            self.set_mode(Mode::Terrain);
        } else if id == tbid!("mode_cities") {
            self.set_mode(Mode::Cities);
        } else if id == tbid!("mode_units") {
            self.set_mode(Mode::Units);
        } else {
            self.panel_clicked(id);
        }
    }

    /// A key nothing in the UI used.
    fn key(&mut self, ch: char, mods: Modifiers) {
        let ch = ch.to_ascii_lowercase();
        if mods.intersects(Modifiers::CTRL | Modifiers::SUPER) {
            match ch {
                's' => self.save(),
                'z' if mods.contains(Modifiers::SHIFT) => self.redo(),
                'z' => self.undo(),
                'y' => self.redo(),
                _ => {}
            }
            return;
        }
        // The rest are the map's keys: not while a text field has the keyboard.
        if mods.contains(Modifiers::ALT) || !self.map_has_focus() {
            return;
        }
        match ch {
            ' ' => self.use_tool_at_cursor(),
            '[' => self.set_radius(self.radius.saturating_sub(1)),
            ']' => self.set_radius(self.radius + 1),
            _ => {
                // A terrain's letter chooses it and paints at the cursor.
                // C++: main.cpp, the commented-out editor keys
                if let Some(kind) = TileType::from_char(ch) {
                    self.set_brush(kind);
                    self.paint(self.map().cursor);
                    self.step_done();
                }
            }
        }
    }

    /// Choose the terrain to paint with.
    pub fn set_brush(&mut self, kind: TileType) {
        self.brush = kind;
        self.press_button(terrain_id(kind));
    }

    /// Choose the brush's size (0, 1 or 2: one hex, seven, nineteen).
    pub fn set_radius(&mut self, radius: u8) {
        self.radius = radius.min(MAX_RADIUS);
        self.press_button(BRUSH_IDS[usize::from(self.radius)]);
    }

    pub fn set_tool(&mut self, tool: Tool) {
        self.tool = tool;
        self.press_button(tool.button());
    }

    /// Show a button of a group as the chosen one (the others pop out).
    fn press_button(&mut self, id: TbId) {
        if let Some(button) = self.screen.ui.find(self.screen.ui.root(), id) {
            self.screen.ui.set_value(button, 1);
        }
    }

    /// Paint at `hex` with the brush. Part of the step in the making.
    pub fn paint(&mut self, hex: Hex) {
        let map = &mut self.screen.game.map;
        let mut changed = false;
        for target in footprint(map, hex, self.radius) {
            changed |= self.history.set(map, target, self.brush);
        }
        self.changed(changed);
    }

    /// Fill from `hex` with the chosen terrain. Part of the step in the making.
    pub fn fill(&mut self, hex: Hex) {
        let map = &mut self.screen.game.map;
        let mut changed = false;
        for target in region(map, hex) {
            changed |= self.history.set(map, target, self.brush);
        }
        self.changed(changed);
    }

    /// Lay a road on `hex`, or take it away. Part of the step in the making.
    pub fn road(&mut self, hex: Hex, road: bool) {
        let changed = self.history.set_road(&mut self.screen.game.map, hex, road);
        self.changed(changed);
    }

    fn changed(&mut self, changed: bool) {
        if changed {
            self.modified = true;
            self.unkept = true;
            self.armed = None;
            self.message.clear();
        }
    }

    fn use_tool(&mut self, hex: Hex) {
        match self.tool {
            Tool::Paint => self.paint(hex),
            Tool::Fill => self.fill(hex),
            Tool::Road => self.road(hex, true),
            Tool::Unroad => self.road(hex, false),
        }
    }

    /// Enter or Space: the tool at the cursor, as one step.
    fn use_tool_at_cursor(&mut self) {
        self.use_tool(self.map().cursor);
        self.step_done();
    }

    /// A gesture on the terrain is over: a step, and the map made again
    /// from it and the records (as at the end of a drag).
    fn step_done(&mut self) {
        if self.history.commit() > 0 {
            self.terrain_done();
        }
    }

    /// Paint along the pointer's way from `from` to `to` (points of the map
    /// area, which is `size`), so that a fast drag leaves no gaps.
    fn paint_line(&mut self, from: Point, to: Point, size: Size) {
        let (dx, dy) = (to.x - from.x, to.y - from.y);
        let steps = (dx.abs().max(dy.abs()) / STROKE_STEP_PX).clamp(1, 1024);
        let mut last = None;
        for i in 1..=steps {
            let p = Point::new(from.x + dx * i / steps, from.y + dy * i / steps);
            let hex = self.screen.pick(p, size);
            if hex != last {
                last = hex;
                if let Some(hex) = hex {
                    self.use_tool(hex);
                }
            }
        }
    }

    pub fn undo(&mut self) {
        self.keep_forms();
        self.stroke = None;
        // An edit the game could not read, if it is newer than the last
        // step, goes first.
        let newest = self.history.newest();
        if let Some(draft) = self.drafts.pop_if(|d| newest.is_none_or(|n| d.stamp > n)) {
            self.message = format!("Undid the edit that was not in the map ({})", draft.why);
            self.show_panel();
            return;
        }
        match self.history.undo(&mut self.screen.game.map) {
            Some(what) => {
                self.modified = true;
                self.unkept = true;
                self.armed = None;
                self.message = format!("Undid {}", self.came_back(what));
            }
            None => self.message = "Nothing to undo".to_string(),
        }
    }

    pub fn redo(&mut self) {
        self.keep_forms();
        match self.history.redo(&mut self.screen.game.map) {
            Some(what) => {
                self.modified = true;
                self.unkept = true;
                self.armed = None;
                self.message = format!("Redid {}", self.came_back(what));
            }
            None => self.message = "Nothing to redo".to_string(),
        }
    }

    /// What an undo or a redo did, put back on the map (the records as they
    /// were), in words.
    fn came_back(&mut self, what: Undone) -> String {
        match what {
            Undone::Tiles(tiles) => {
                self.terrain_done();
                format!("{tiles} {}", plural(tiles, "hex", "hexes"))
            }
            Undone::Records((units, cities)) => {
                self.units = Records::parse("unit", &units);
                let old = std::mem::replace(&mut self.cities, Records::parse("city", &cities));
                self.drafts_follow(&old);
                // (The city being moved may be another record now, or none.)
                self.moving = None;
                let _ = self.rebuild();
                self.keep_choices();
                self.show_panel();
                "an edit of the units and cities".to_string()
            }
        }
    }

    /// The file name in the sidebar's field.
    fn typed_path(&mut self) -> Option<PathBuf> {
        let name = self.screen.ui.text(self.widgets.file).unwrap_or("").trim().to_string();
        if name.is_empty() {
            self.message = "Type a file name first (in the File field)".to_string();
            return None;
        }
        Some(PathBuf::from(name))
    }

    /// Write the map to the file named in the sidebar. A map with units and
    /// cities is a directory, its three files; one without, saved into a map
    /// directory, is its terrain file, the directory's units and cities left
    /// as they are, and under a new name without `.map` a new map directory
    /// (its units and cities none yet). What the game has to say of the whole after it (a city
    /// that is no longer on a city tile) is said after the saving.
    pub fn save(&mut self) {
        self.keep_forms();
        let Some(path) = self.typed_path() else { return };
        self.history.commit();
        // A map with units or cities is a directory: its three files. One
        // without, saved into a map directory there is, is its terrain (the
        // directory's units and cities stay as they are, not written empty);
        // under a new name without `.map`, a new map directory, so that it
        // can be given units and cities.
        let new_directory = path.extension().is_none() && !path.exists();
        let directory = if self.has_records { path.is_dir() || path.extension().is_none() } else { new_directory };
        if directory {
            self.save_directory(path);
            return;
        }
        if self.has_records && !(self.units.records.is_empty() && self.cities.records.is_empty()) {
            self.message = format!(
                "Not saved: {} is a single terrain file, and this map has units and cities: give a directory's \
                 name (no .map)",
                path.display()
            );
            return;
        }
        if let Some(why) = would_break(&path, &self.map().to_text(), None) {
            return self.not_saved(&path, &why);
        }
        let file = scenario::terrain_path(&path);
        // (The autosave of the map as it was called: saved under another
        // name, it is that one's changes that are saved.)
        let kept = self.autosave_dir();
        match self.map().save(&file) {
            Ok(()) => {
                self.message = format!("Saved {}", file.display());
                if path.is_dir() {
                    match scenario::load(&path) {
                        Ok(whole) => {
                            if let Some(warning) = whole.warnings.first() {
                                self.message.push_str(&format!(" ({warning})"));
                            }
                        }
                        Err(e) => self.message.push_str(&format!(", but: {e}")),
                    }
                }
                self.path = Some(path);
                self.saved(kept);
            }
            Err(e) => self.message = format!("Not saved: {e}"),
        }
    }

    /// Save refused to put a map the game cannot read (`why`) in place of
    /// the one at `path`, which it reads.
    fn not_saved(&mut self, path: &Path, why: &str) {
        self.message = format!(
            "Not saved: the game could not read the map as it is ({why}), and {} is a map it reads. Undo, or \
             mend the cities, or save it under another name",
            path.display()
        );
    }

    /// The map is saved: nothing is changed, and its autosave directory goes
    /// (`kept`, the one of the map as it was called before the saving, and
    /// the one of where it is now, whose files it has replaced).
    /// (Not the drafts: the game cannot read them, and they stay to be
    /// mended. The status line says so.) Saved somewhere else, it is drawn
    /// with the pictures there (its assets do not go with it).
    fn saved(&mut self, kept: Option<PathBuf>) {
        self.find_pictures();
        if let Some(draft) = self.drafts.last() {
            let what = match draft.form {
                'c' => "a city's",
                _ => "a unit's",
            };
            let others = match self.drafts.len() {
                1 => String::new(),
                n => format!(" (and {} more)", n - 1),
            };
            self.message.push_str(&format!(". Not saved: {what} edit{others} that is not in the map: {}", draft.why));
        }
        self.modified = false;
        self.armed = None;
        self.unkept = false;
        self.restored = None;
        self.base = self.path.as_deref().map(base_of).unwrap_or_default();
        for dir in kept.into_iter().chain(self.autosave_dir()) {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// Write the map as a directory (`path`, made if it is not there): its
    /// terrain, its units and its cities.
    fn save_directory(&mut self, path: PathBuf) {
        let files = [
            (scenario::TERRAIN_FILE, self.map().to_text()),
            (scenario::UNITS_FILE, self.units.to_text()),
            (scenario::CITIES_FILE, self.cities.to_text()),
        ];
        if let Some(why) = would_break(&path, &files[0].1, Some((&files[1].1, &files[2].1))) {
            return self.not_saved(&path, &why);
        }
        let kept = self.autosave_dir();
        let written = std::fs::create_dir_all(&path).map_err(|e| e.to_string()).and_then(|_| {
            files.iter().try_for_each(|(name, text)| {
                hexlords::files::write_whole(&path.join(name), text.as_bytes())
                    .map_err(|e| format!("{}: {e}", path.join(name).display()))
            })
        });
        match written {
            Ok(()) => {
                self.message = format!("Saved {} (terrain, units, cities)", path.display());
                match scenario::load(&path) {
                    Ok(whole) => {
                        if let Some(warning) = whole.warnings.first() {
                            self.message.push_str(&format!(" ({warning})"));
                        }
                    }
                    Err(e) => self.message.push_str(&format!(", but: {e}")),
                }
                self.has_records = true;
                self.path = Some(path);
                self.saved(kept);
            }
            Err(e) => self.message = format!("Not saved: {e}"),
        }
    }

    /// Read the file named in the sidebar, in place of the map being edited.
    pub fn open(&mut self) {
        self.keep_forms();
        let Some(path) = self.typed_path() else { return };
        // Find out that the file is no good before asking to discard anything.
        // Of a map directory the editor has the terrain; the rest is text.
        let map = match Map::load(&scenario::terrain_path(&path)) {
            Ok(map) => map,
            Err(e) => {
                self.message = format!("Not opened: {e}");
                return;
            }
        };
        if !self.may_discard(Discard::Open) {
            return;
        }
        self.message = format!("Opened {}", path.display());
        // (The map whose changes not saved were restored, opened again: the
        // file as it was, and the changes gone.)
        let discard = self.restored.as_ref().is_some_and(|r| *r == path);
        self.replace_map(map, Some(path.clone()));
        if path.is_dir() {
            self.load_records(&path);
        }
        if discard {
            if let Some(dir) = self.autosave_dir() {
                let _ = std::fs::remove_dir_all(dir);
            }
            self.restored = None;
            self.message = format!("Opened {} as it was saved: the changes not saved are gone", path.display());
        } else {
            self.restore_autosave();
        }
        self.find_pictures();
        self.show_panel();
    }

    /// Start a map of the size in the sidebar's fields, all of the chosen terrain.
    pub fn new_map(&mut self) {
        self.keep_forms();
        let number = |id: WidgetId| self.screen.ui.text(id).unwrap_or("").trim().parse::<u16>().ok();
        let (Some(rows), Some(cols)) = (number(self.widgets.rows), number(self.widgets.cols)) else {
            self.message = "New map: the rows and columns have to be numbers".to_string();
            return;
        };
        let map = match Map::new(rows, cols, self.brush) {
            Ok(map) => map,
            Err(e) => {
                self.message = format!("New map: {e}");
                return;
            }
        };
        if !self.may_discard(Discard::New) {
            return;
        }
        self.message = format!("New map, {rows} x {cols}, all {}. It has no file yet.", self.brush.name());
        self.replace_map(map, None);
        self.screen.ui.set_text(self.widgets.file, "");
    }

    fn replace_map(&mut self, map: Map, path: Option<PathBuf>) {
        self.screen.set_game(Game::new(map));
        self.screen.pictures = None;
        (self.units, self.cities, self.has_records) = (Records::empty("unit"), Records::empty("city"), false);
        self.unreadable = None;
        (self.city, self.unit, self.moving) = (None, None, None);
        self.drafts.clear();
        self.history.clear();
        self.stroke = None;
        self.path = path;
        self.base = self.path.as_deref().map(base_of).unwrap_or_default();
        self.modified = false;
        self.armed = None;
        self.show_map_in_fields();
        // The minimap takes the new map's shape.
        self.apply_layout_sizes();
    }

    /// The file's name and the map's size, in the sidebar's fields.
    fn show_map_in_fields(&mut self) {
        if let Some(path) = &self.path {
            self.screen.ui.set_text(self.widgets.file, &path.display().to_string());
        }
        let (rows, cols) = (self.map().rows(), self.map().cols());
        self.screen.ui.set_text(self.widgets.rows, &rows.to_string());
        self.screen.ui.set_text(self.widgets.cols, &cols.to_string());
    }

    /// True if nothing would be lost, or the player asked for this a second
    /// time in a row. Otherwise the status line says what is at stake.
    fn may_discard(&mut self, what: Discard) -> bool {
        if !self.unsaved() || self.armed == Some(what) {
            self.armed = None;
            return true;
        }
        self.armed = Some(what);
        let again = match what {
            Discard::Quit => "Quit",
            Discard::Open => "Open",
            Discard::New => "New",
        };
        self.message = format!("The map has unsaved changes. {again} again to lose them, or save first.");
        false
    }

    /// Bring what is shown up to date with what the editor knows: the brush's
    /// preview, the undo buttons and the status line.
    fn refresh(&mut self) {
        let cursor = self.map().cursor;
        self.preview = if self.tool == Tool::Paint && self.radius > 0 {
            footprint(self.map(), cursor, self.radius)
        } else {
            Vec::new()
        };

        // (An edit still in its field is one Undo takes back too.)
        let can_undo = self.history.can_undo() || !self.drafts.is_empty() || self.form_has_edit();
        let ui = &mut self.screen.ui;
        for (button, enabled) in [(self.widgets.undo, can_undo), (self.widgets.redo, self.history.can_redo())] {
            if ui.node(button).is_some_and(|n| n.is_disabled()) == enabled {
                ui.set_disabled(button, !enabled);
            }
        }

        let status = self.status_text();
        if status != self.status {
            self.screen.ui.set_text(self.widgets.status, &status);
            self.status = status;
        }
    }

    fn status_text(&self) -> String {
        let map = self.map();
        let cursor = map.cursor;
        let terrain = map.tile(cursor).map_or(String::new(), |t| describe_terrain(t.kind, t.road));
        let tool = match self.tool {
            Tool::Paint => format!("Paint {}, {}", self.brush.name(), [1, 7, 19][usize::from(self.radius)]),
            Tool::Fill => format!("Fill with {}", self.brush.name()),
            Tool::Road => "Lay road".to_string(),
            Tool::Unroad => "Remove road".to_string(),
        };
        let file = match &self.path {
            Some(path) => path.display().to_string(),
            None => "no file".to_string(),
        };
        let modified = if self.unsaved() { " (changed)" } else { "" };
        let mut status = format!(
            "  {} x {}   |   row {}, column {}: {terrain}   |   {tool}   |   {file}{modified}",
            map.rows(),
            map.cols(),
            cursor.row,
            cursor.col
        );
        if !self.message.is_empty() {
            status.push_str("   |   ");
            status.push_str(&self.message);
        }
        status
    }
}

impl Editor {
    /// The set of the map's pictures its units are drawn with, if it has
    /// sets (`assets/units` a file): its first, every unit drawn as ours.
    /// And the pictures a unit's `image` may name.
    fn find_pictures(&mut self) {
        let map_assets = self.path.as_deref().map(|map| map.join(scenario::ASSETS_DIR));
        self.screen.pictures = PictureSet::for_map(map_assets.as_deref(), None);
        self.pictures = pictures(&self.assets, self.path.as_deref(), self.screen.pictures.as_ref());
    }

    /// The set of the map's pictures its units are drawn with, if it has
    /// sets.
    pub fn picture_set(&self) -> Option<&PictureSet> {
        self.screen.pictures.as_ref()
    }
}

/// The pictures a unit's `image` may name: the game's units' (`units/*.png`
/// of the asset directory), and the map's own (its `assets/units`, or the
/// set of them it is drawn with, `set`); not the others' stacks' banners
/// and ships, which are no unit's (`map_renderer::is_stack_image`).
fn pictures(assets: &Path, map: Option<&Path>, set: Option<&PictureSet>) -> Vec<String> {
    let mut out = Vec::new();
    let dirs = [
        Some(assets.join("units")),
        map.map(|m| m.join(scenario::ASSETS_DIR).join("units")),
        set.map(|set| set.units().to_path_buf()),
    ];
    for dir in dirs.into_iter().flatten() {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                let picture = format!("units/{name}");
                if name.ends_with(".png") && !is_stack_image(&picture) {
                    out.push(picture);
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// What the files of the map at `path` are now: a line for each, its name
/// and a fingerprint of what is in it (`none`, if it is not there or cannot
/// be read). Two maps' files that say the same are the same files.
fn base_of(path: &Path) -> String {
    let files = match path.is_dir() {
        true => {
            [scenario::TERRAIN_FILE, scenario::UNITS_FILE, scenario::CITIES_FILE].map(|f| (f, path.join(f))).to_vec()
        }
        false => vec![(scenario::TERRAIN_FILE, path.to_path_buf())],
    };
    let mut out = String::new();
    for (name, file) in files {
        // FNV-1a, 64 bits: the same from one build to the next.
        let print = hexlords::files::read(&file).ok().map(|bytes| {
            bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3))
        });
        match print {
            Some(print) => out.push_str(&format!("{name} {print:016x}\n")),
            None => out.push_str(&format!("{name} none\n")),
        }
    }
    out
}

/// Why the game could not read the map directory `path` if it were saved
/// there with the terrain `terrain` and the records `records` (the texts
/// of `units.txt` and `cities.txt`; none, the directory's own), when it
/// reads the map there now: Save is not to put a map it cannot read in
/// place of one it can. (Of a new place, or one it cannot read already,
/// nothing: what is saved is no worse, and the status line says why after.)
fn would_break(path: &Path, terrain: &str, records: Option<(&str, &str)>) -> Option<String> {
    if !path.is_dir() || scenario::load(path).is_err() {
        return None;
    }
    let read = |name: &str| hexlords::files::read_to_string(&path.join(name)).ok();
    let (units, cities) = match records {
        Some((units, cities)) => (Some(units.to_string()), Some(cities.to_string())),
        None => (read(scenario::UNITS_FILE), read(scenario::CITIES_FILE)),
    };
    scenario::parse(terrain, units.as_deref(), cities.as_deref()).err().map(|e| e.to_string())
}

/// `path` from the root, as the system knows it: what of it is there
/// resolved (`canonicalize`: links followed, `.` and `..` taken away), and
/// the rest, which is not there yet, after it as written. So a file not
/// there yet has the path it will have once it is.
fn whole_path(path: &Path) -> PathBuf {
    use std::path::Component;
    let parts: Vec<Component> = path.components().collect();
    for there in (0..=parts.len()).rev() {
        let head: PathBuf = parts[..there].iter().collect();
        let head = if head.as_os_str().is_empty() { PathBuf::from(".") } else { head };
        if let Ok(mut whole) = std::fs::canonicalize(&head) {
            for part in &parts[there..] {
                match part {
                    Component::ParentDir => {
                        whole.pop();
                    }
                    Component::Normal(name) => whole.push(name),
                    _ => {}
                }
            }
            return whole;
        }
    }
    path.to_path_buf()
}

/// A city record's place in the list, by its head (`row column`).
fn head_of(hex: Hex) -> String {
    format!("{} {}", hex.row, hex.col)
}

impl Editor {
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The map's kinds of unit and its cities, as records.
    pub fn units(&self) -> &Records {
        &self.units
    }

    pub fn cities(&self) -> &Records {
        &self.cities
    }

    /// The chosen city and kind of unit (their records' places).
    pub fn chosen(&self) -> (Option<usize>, Option<usize>) {
        (self.city, self.unit)
    }

    pub fn scope(&self) -> Scope {
        self.scope
    }

    /// Read a map directory's units and cities, and make the map again from
    /// them (its cities, in their sides' colors). One that is not there is
    /// none yet. One that is there but cannot be read (not text, not to be
    /// opened) is not taken for empty, which Save would write over it: the
    /// map is edited as its terrain alone, and Save writes its terrain.
    fn load_records(&mut self, dir: &Path) {
        let read = |name: &str| match hexlords::files::read_to_string(&dir.join(name)) {
            Ok(text) => Ok(text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
            Err(e) => Err(format!("{}: {e}", dir.join(name).display())),
        };
        let (units, cities) = match (read(scenario::UNITS_FILE), read(scenario::CITIES_FILE)) {
            (Ok(units), Ok(cities)) => (units, cities),
            (Err(e), _) | (_, Err(e)) => {
                let why = format!(
                    "{e}. The map is edited as its terrain alone: its units and cities are not, and Save writes \
                     only its terrain ({}), not their files",
                    scenario::TERRAIN_FILE
                );
                self.message = why.clone();
                self.unreadable = Some(why);
                return;
            }
        };
        self.units = Records::parse("unit", &units);
        self.cities = Records::parse("city", &cities);
        self.has_records = true;
        if let Err(e) = self.rebuild() {
            self.message = format!("The map's files: {e}");
        }
    }

    /// The texts of the records.
    fn texts(&self) -> Texts {
        (self.units.to_text(), self.cities.to_text())
    }

    /// Make the map again from its terrain and its records (as the game reads
    /// them), the view and the cursor where they were. Why not, if the game
    /// cannot read them.
    fn rebuild(&mut self) -> Result<(), String> {
        if !self.has_records {
            return Ok(());
        }
        let (units, cities) = self.texts();
        let terrain = self.map().to_text();
        let (map, _) = scenario::parse(&terrain, Some(&units), Some(&cities)).map_err(|e| e.to_string())?;
        let cursor = self.map().cursor;
        self.screen.game = Game::new(map);
        self.screen.game.map.cursor = cursor;
        self.screen.redraw_minimap();
        Ok(())
    }

    /// A step of the terrain is done: the map again from it and the records
    /// (a city painted away, or one painted where a record waits for it).
    fn terrain_done(&mut self) {
        if let Err(e) = self.rebuild() {
            self.message = format!("The cities do not fit the terrain now: {e}");
        }
    }

    /// Change the records with `change`, as one step: kept only if the game
    /// can read the map then (else the status line says why, and nothing
    /// changes, and the error is why). True if kept, false if it changed
    /// nothing.
    pub fn edit_records(
        &mut self,
        change: impl FnOnce(&mut Records, &mut Records) -> Result<(), String>,
    ) -> Result<bool, String> {
        if let Some(why) = &self.unreadable {
            let why = format!("the units and cities are not edited: {why}");
            self.message = format!("Not changed: {why}");
            return Err(why);
        }
        let before = self.texts();
        let (mut units, mut cities) = (self.units.clone(), self.cities.clone());
        if let Err(e) = change(&mut units, &mut cities) {
            self.message = format!("Not changed: {e}");
            return Err(e);
        }
        let after = (units.to_text(), cities.to_text());
        if after == before {
            self.message = "Nothing to change".to_string();
            return Ok(false);
        }
        let terrain = self.map().to_text();
        if let Err(e) = scenario::parse(&terrain, Some(&after.0), Some(&after.1)) {
            self.message = format!("Not changed: {e}");
            return Err(e.to_string());
        }
        (self.units, self.cities, self.has_records) = (units, cities, true);
        self.history.records(before, after);
        let _ = self.rebuild();
        self.keep_choices();
        self.modified = true;
        self.unkept = true;
        self.armed = None;
        self.message = "Changed".to_string();
        Ok(true)
    }

    /// A city moved (from `old`, the cities as they were, to the cities as
    /// they are: one record's head gone and one new, all else the same):
    /// its drafts go with it. (A draft is its record's by the head, and was
    /// left on the old hex, shown for the next city put there.)
    fn drafts_follow(&mut self, old: &Records) {
        let heads = |r: &Records| r.records.iter().map(|r| r.head.clone()).collect::<Vec<_>>();
        let (was, now) = (heads(old), heads(&self.cities));
        let gone: Vec<&String> = was.iter().filter(|h| !now.contains(h)).collect();
        let new: Vec<&String> = now.iter().filter(|h| !was.contains(h)).collect();
        if let ([from], [to]) = (&gone[..], &new[..]) {
            for draft in self.drafts.iter_mut().filter(|d| d.form == 'c' && d.head == **from) {
                draft.head = to.to_string();
            }
        }
    }

    /// The choices stay on what there is, and the drafts too.
    fn keep_choices(&mut self) {
        self.city = self.city.filter(|i| *i < self.cities.records.len());
        self.unit = self.unit.filter(|i| *i < self.units.records.len());
        let (units, cities) = (&self.units, &self.cities);
        self.drafts.retain(|d| if d.form == 'c' { cities.find(&d.head) } else { units.find(&d.head) }.is_some());
    }

    /// Change modes: the terrain's sidebar, or the panel of the cities or the
    /// units over the map.
    pub fn set_mode(&mut self, mode: Mode) {
        self.keep_forms();
        self.mode = mode;
        // (A city being moved stays: the map's clicks are the mode's now.)
        self.moving = None;
        let id = match mode {
            Mode::Terrain => tbid!("mode_terrain"),
            Mode::Cities => tbid!("mode_cities"),
            Mode::Units => tbid!("mode_units"),
        };
        self.press_button(id);
        // (The city under the cursor, in city mode, if none is chosen.)
        if mode == Mode::Cities && self.city.is_none() {
            let here = head_of(self.map().cursor);
            self.city = self.cities.find(&here).or((!self.cities.records.is_empty()).then_some(0));
        }
        if mode == Mode::Units && self.unit.is_none() && !self.units.records.is_empty() {
            self.unit = Some(0);
        }
        self.show_panel();
        self.focus_map();
    }

    /// Choose a city (its record's place): in city mode the unit shown is
    /// one it builds, if the one shown is not.
    pub fn choose_city(&mut self, i: usize) {
        self.keep_forms();
        if i >= self.cities.records.len() {
            return;
        }
        self.city = Some(i);
        let pos =
            self.cities.records[i].head.split_whitespace().filter_map(|w| w.parse::<u16>().ok()).collect::<Vec<_>>();
        if let [row, col] = pos[..] {
            let hex = Hex::new(row, col);
            self.screen.game.set_cursor(hex);
            self.screen.view.center_on(hex);
        }
        if self.mode == Mode::Cities {
            self.scope = Scope::All;
        }
        self.show_panel();
    }

    pub fn choose_unit(&mut self, i: usize) {
        self.keep_forms();
        if i < self.units.records.len() {
            self.unit = Some(i);
            self.show_panel();
        }
    }

    /// Build the panel again (or close it, in terrain mode).
    fn show_panel(&mut self) {
        let root = self.screen.root_window();
        // (Not while a city is moved: the map is where it goes.)
        if self.mode == Mode::Terrain || self.moving.is_some() {
            if let Some(panel) = self.panel.take() {
                hexlords::gui::build::close(&mut self.screen.ui, panel.parts.window);
            }
            return;
        }
        let area = self.screen.map_rect();
        // An edit the game could not read is shown in place of its record.
        let city_draft = self.city.and_then(|i| self.draft_of('c', &self.cities.records[i]));
        let unit_draft = self.unit.and_then(|u| self.draft_of('u', &self.units.records[u]));
        let view = View {
            mode: self.mode,
            units: &self.units,
            cities: &self.cities,
            city: self.city,
            unit: self.unit,
            scope: self.scope,
            pictures: &self.pictures,
            note: &self.message,
            terrain_only: !self.has_records,
            unreadable: self.unreadable.as_deref(),
            city_draft: city_draft.as_ref().map(|(r, why)| (r, why.as_str())),
            unit_draft: unit_draft.as_ref().map(|(r, why)| (r, why.as_str())),
        };
        let old = self.panel.take();
        // (Where its columns were scrolled to, and what they showed: the
        // list stays where it was, and so does a column that shows the same
        // again; they went back to the top at every change.)
        let before = old.as_ref().map(|p| (p.scrolled(&self.screen.ui), p.showing));
        let panel = forms::build(&mut self.screen.ui, root, area, old, &view);
        self.screen.settle();
        if let Some((at, showed)) = before {
            let ui = &mut self.screen.ui;
            ui.scroll_to(panel.scrolls[0], at[0]);
            if showed.0 == panel.showing.0 {
                ui.scroll_to(panel.scrolls[1], at[1]);
            }
            if showed == panel.showing {
                ui.scroll_to(panel.scrolls[2], at[2]);
            }
        }
        // The chosen one is in view in the list.
        if let Some(row) = panel.chosen_row {
            self.screen.ui.scroll_into_view_recursive(row);
        }
        self.panel = Some(panel);
        self.screen.settle();
        // (The keyboard was in the panel built again, on a button or a field
        // that is gone: the map has it, and its keys work.)
        let ui = &self.screen.ui;
        if ui.focused().is_none_or(|f| ui.node(f).is_none_or(|n| n.is_dying())) {
            self.focus_map();
        }
    }

    /// Record `record` of the form `form` as its draft has it, if it has
    /// one, and why the game cannot read that.
    fn draft_of(&self, form: char, record: &Record) -> Option<(Record, String)> {
        let draft = self.drafts.iter().find(|d| d.form == form && d.head == record.head)?;
        let mut shown = record.clone();
        write_fields(&mut shown, &draft.read);
        if let Some(id) = read_id(&draft.read) {
            shown.head = id;
        }
        Some((shown, draft.why.clone()))
    }

    /// The minimap was clicked on `hex`: in the cities or the units, the
    /// city nearest to it (within a few hexes) is chosen, and its row
    /// shown in the list.
    fn minimap_picked(&mut self, hex: Hex) {
        if self.mode == Mode::Terrain {
            return;
        }
        let near = self
            .cities
            .records
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                let pos: Vec<u16> = r.head.split_whitespace().filter_map(|w| w.parse().ok()).collect();
                (pos.len() == 2).then(|| (Hex::new(pos[0], pos[1]).distance(hex), i))
            })
            .min();
        // (A pixel of the minimap is a few hexes on a big map.)
        let reach = (u32::from(self.map().rows().max(self.map().cols())) / 40).max(3);
        if let Some((_, i)) = near.filter(|(d, _)| *d <= reach) {
            self.choose_city(i);
        }
    }

    /// A button of the panel.
    fn panel_clicked(&mut self, id: TbId) {
        let n = |prefix: &dyn Fn(usize) -> String, count: usize| (0..count).find(|i| TbId::new(&prefix(*i)) == id);
        if let Some(i) = n(&forms::city_row_id, self.cities.records.len()) {
            self.choose_city(i);
        } else if let Some(i) = n(&forms::unit_row_id, self.units.records.len()) {
            self.choose_unit(i);
        } else if id == TbId::new(forms::SCOPE_ALL_ID) {
            self.scope = Scope::All;
            self.show_panel();
        } else if id == TbId::new(forms::SCOPE_CITY_ID) {
            self.scope = Scope::City;
            self.show_panel();
        } else if id == TbId::new(forms::ADD_CITY_ID) {
            self.add_city();
        } else if id == TbId::new(forms::REMOVE_CITY_ID) {
            self.remove_city();
        } else if id == TbId::new(forms::MOVE_CITY_ID) {
            self.start_move();
        } else if id == TbId::new(forms::ADD_UNIT_ID) {
            self.add_unit();
        } else if id == TbId::new(forms::REMOVE_UNIT_ID) {
            self.remove_unit();
        } else if id == TbId::new(forms::CLOSE_PANEL_ID) {
            self.set_mode(Mode::Terrain);
        } else if let Some(i) = n(&forms::picture_id, self.pictures.len()) {
            self.pick_picture(i);
        } else if self.put_choice(id) {
        } else if let Some(i) = self.unit.and_then(|u| {
            // A city that builds the unit shown (unit mode's "Built in").
            let builders = forms::builders(&self.cities, &self.units.records[u].head);
            (0..builders.len()).find(|n| TbId::new(&forms::builder_id(*n)) == id).map(|n| builders[n])
        }) {
            self.choose_city(i);
        } else {
            self.open_city_unit(id);
        }
    }

    /// The Unit button beside a line of what the city builds or keeps: that
    /// kind, in the column beside.
    fn open_city_unit(&mut self, id: TbId) {
        let Some(city) = self.city.and_then(|i| self.cities.records.get(i)) else { return };
        for key in ["produce", "garrison"] {
            for (i, line) in city.all(key).iter().enumerate() {
                if TbId::new(&forms::city_unit_id(key, i)) == id {
                    let unit = line.split_whitespace().next().unwrap_or("");
                    if let Some(u) = self.units.find(unit) {
                        self.unit = Some(u);
                        self.scope = Scope::All;
                        self.show_panel();
                    }
                    return;
                }
            }
        }
    }

    /// A button of a key of a few words (a side, a level, how a unit goes):
    /// the word goes into its field. True if `id` was one.
    fn put_choice(&mut self, id: TbId) -> bool {
        for (form, keys) in [('c', &forms::CITY_KEYS[..]), ('u', &forms::UNIT_KEYS[..])] {
            for (key, _) in keys {
                for word in forms::choices(key).unwrap_or(&[]) {
                    if TbId::new(&forms::choice_id(form, key, word)) == id {
                        let field = forms::field_id(form, key, 0);
                        if let Some(f) = self.screen.ui.find(self.screen.ui.root(), TbId::new(&field)) {
                            self.screen.ui.set_text(f, word);
                            self.keep_forms();
                        }
                        return true;
                    }
                }
            }
        }
        false
    }

    /// A picture of the library goes into the unit's Picture field, and so
    /// into the unit.
    fn pick_picture(&mut self, i: usize) {
        let Some(picture) = self.pictures.get(i).cloned() else { return };
        let field = forms::field_id('u', "image", 0);
        if let Some(id) = self.screen.ui.find(self.screen.ui.root(), TbId::new(&field)) {
            self.screen.ui.set_text(id, &picture);
            self.keep_forms();
        }
    }

    /// True if a field of the forms has the keyboard.
    fn form_field_focused(&self) -> bool {
        let Some(focused) = self.screen.ui.focused() else { return false };
        self.panel.as_ref().is_some_and(|p| {
            p.city_form.iter().chain(&p.unit_form).any(|f| f.fields.iter().any(|(_, ids)| ids.contains(&focused)))
        })
    }

    /// True if a form says what its record does not (and is not a draft
    /// refused already): an edit not yet kept, in its field.
    fn form_has_edit(&self) -> bool {
        let Some(panel) = self.panel.as_ref() else { return false };
        let ui = &self.screen.ui;
        let pending = |form: Option<&forms::Form>, records: &Records, chosen: Option<usize>, letter: char| {
            let (Some(form), Some(record)) = (form, chosen.and_then(|i| records.records.get(i))) else { return false };
            let read = form.read(ui);
            differs(record, &read)
                && !self.drafts.iter().any(|d| d.form == letter && d.head == record.head && d.read == read)
        };
        pending(panel.city_form.as_ref(), &self.cities, self.city, 'c')
            || pending(panel.unit_form.as_ref(), &self.units, self.unit, 'u')
    }

    /// What the forms say that their records do not goes into the records:
    /// the city's, then the unit's, each a step of its own. One the game
    /// cannot read is kept as a draft, which the form shows (with why) until
    /// it is mended or undone. Called whenever the person leaves a field or
    /// does anything else, before it is done: nothing typed is lost to a
    /// panel built again, a mode, a city chosen, Save or Undo.
    pub fn keep_forms(&mut self) {
        let Some(panel) = self.panel.as_ref() else { return };
        let ui = &self.screen.ui;
        let city = panel.city_form.as_ref().map(|f| f.read(ui));
        let unit = panel.unit_form.as_ref().map(|f| f.read(ui));
        let mut changed = false;
        if let (Some(read), Some(i)) = (city, self.city) {
            changed |= self.keep_form('c', i, read);
        }
        // (The unit's after the city's: a kind renamed is renamed in the
        // cities, and the city's form, read before, did not know it.)
        if let (Some(read), Some(u)) = (unit, self.unit) {
            changed |= self.keep_form('u', u, read);
        }
        if changed {
            self.show_panel_keeping_focus();
        }
    }

    /// The form `form` of record `i` said `read`: into the record, or a
    /// draft. True if anything changed (the panel is to be built again).
    fn keep_form(&mut self, form: char, i: usize, read: Vec<(String, Vec<String>)>) -> bool {
        let records = if form == 'c' { &self.cities } else { &self.units };
        let Some(record) = records.records.get(i) else { return false };
        let head = record.head.clone();
        let draft = self.drafts.iter().position(|d| d.form == form && d.head == head);
        if !differs(record, &read) {
            // As the record is (a draft typed back to it): nothing to keep.
            return draft.map(|d| self.drafts.remove(d)).is_some();
        }
        if draft.is_some_and(|d| self.drafts[d].read == read) {
            return false; // the draft as it was: refused already
        }
        if let Some(d) = draft {
            self.drafts.remove(d);
        }
        let kept = if form == 'c' { self.keep_city(i, &read) } else { self.keep_unit(i, &read) };
        if let Err(why) = kept {
            self.message = format!("Not in the map: {why}");
            let stamp = self.history.stamp();
            self.drafts.push(Draft { form, head, read, why, stamp });
        }
        true
    }

    /// What the city's form says goes into its record.
    fn keep_city(&mut self, i: usize, read: &[(String, Vec<String>)]) -> Result<bool, String> {
        self.edit_records(|_, cities| {
            write_fields(&mut cities.records[i], read);
            Ok(())
        })
    }

    /// What the unit's form says goes into its record; in city mode, for
    /// this city alone, into a copy of it the city builds and keeps instead.
    fn keep_unit(&mut self, u: usize, read: &[(String, Vec<String>)]) -> Result<bool, String> {
        let alone = (self.mode == Mode::Cities && self.scope == Scope::City).then_some(self.city).flatten();
        let old = self.units.records[u].head.clone();
        // A new id (the owner's word, 2026-11-26: "When adding a new unit
        // need to be able to set the id name"): the kind is renamed, and so
        // is it in every city that builds or keeps it.
        let new = read_id(read).filter(|id| *id != old);
        if let Some(why) = new.as_deref().and_then(|id| bad_id(&self.units, id)) {
            return Err(why);
        }
        match alone {
            None => self.edit_records(|units, cities| {
                write_fields(&mut units.records[u], read);
                if let Some(id) = &new {
                    units.records[u].head = id.clone();
                    for city in &mut cities.records {
                        swap_unit(city, &old, id);
                    }
                }
                Ok(())
            }),
            Some(c) => {
                let (mut copy, mut id) = self.copy_for_city(u, c);
                if let Some(named) = &new {
                    (copy.head, id) = (named.clone(), named.clone());
                }
                let kept = self.edit_records(|units, cities| {
                    let mut record = copy;
                    write_fields(&mut record, read);
                    units.records.insert(u + 1, record);
                    swap_unit(&mut cities.records[c], &units.records[u].head, &id);
                    Ok(())
                });
                if kept == Ok(true) {
                    self.unit = Some(u + 1);
                    self.scope = Scope::All;
                    self.message = format!("A kind of its own for this city: {id}");
                }
                kept
            }
        }
    }

    /// The panel built again, and the field that had the keyboard has it
    /// again (the same field: its id), the caret at its end.
    fn show_panel_keeping_focus(&mut self) {
        let ui = &self.screen.ui;
        let field = ui.focused().filter(|_| self.form_field_focused()).and_then(|f| ui.node(f)).map(|n| n.id());
        self.show_panel();
        let Some(window) = self.panel.as_ref().map(|p| p.parts.window) else { return };
        let Some(field) = field.and_then(|id| self.screen.ui.find(window, id)) else { return };
        self.screen.ui.set_focus(field);
        self.screen.ui.with_widget::<EditField, _>(field, |edit, cx| {
            let text = edit.style_edit().text();
            edit.set_text_and_caret(cx, &text, CaretPos::End);
        });
        self.focus_seen = Some(field);
    }

    /// A copy of unit `u` for city `c`, and its id (the kind's and the
    /// city's name, made unique).
    fn copy_for_city(&self, u: usize, c: usize) -> (Record, String) {
        let unit = &self.units.records[u];
        let city = self.cities.records[c].get("name").unwrap_or("city");
        let slug: String = city
            .to_lowercase()
            .chars()
            .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
            .collect::<String>()
            .trim_matches('_')
            .to_string();
        let base = format!("{}_{}", unit.head, if slug.is_empty() { "city".to_string() } else { slug });
        let mut id = base.clone();
        let mut n = 2;
        while self.units.find(&id).is_some() {
            id = format!("{base}{n}");
            n += 1;
        }
        let mut copy = unit.clone();
        copy.head = id.clone();
        copy.before = vec![String::new(), format!("# {} as {city} builds it", unit.get("name").unwrap_or(&unit.head))];
        (copy, id)
    }

    /// A new city record at the cursor (a city tile with none), chosen.
    pub fn add_city(&mut self) {
        self.keep_forms();
        let hex = self.map().cursor;
        if self.map().tile(hex).is_none_or(|t| t.kind != TileType::City) {
            self.message = "Not added: put the cursor on a city tile (paint one with c)".to_string();
            self.show_panel();
            return;
        }
        let head = head_of(hex);
        if self.cities.find(&head).is_some() {
            self.message = "Not added: that city has a record already".to_string();
            self.show_panel();
            return;
        }
        let names: Vec<String> = self.cities.records.iter().filter_map(|r| r.get("name").map(String::from)).collect();
        let name = (1..).map(|n| format!("New City {n}")).find(|n| !names.contains(n)).unwrap_or_default();
        let kept = self.edit_records(|_, cities| {
            let mut record = Record::new(&head);
            record.set("name", &name);
            cities.records.push(record);
            Ok(())
        });
        if kept == Ok(true) {
            self.city = Some(self.cities.records.len() - 1);
        }
        self.show_panel();
    }

    /// Move the chosen city: the panel makes way, and the next click on the
    /// map (or Enter at the cursor) says where to; Esc, nowhere.
    pub fn start_move(&mut self) {
        self.keep_forms();
        let Some(i) = self.city else { return };
        let name = self.cities.records[i].get("name").unwrap_or("the city").to_string();
        self.moving = Some(i);
        self.message = format!("Click the hex {name} goes to (Esc: it stays)");
        self.show_panel();
        self.focus_map();
    }

    /// The city being moved goes to `to`, with all it has: its old hex is
    /// land again (the ground most of its neighbours are), the new one a
    /// city tile (any road on either stays). One step, which Undo takes
    /// back. Not into the water, nor onto another city.
    pub fn move_city(&mut self, to: Hex) {
        let Some(i) = self.moving.take() else { return };
        let Some(from_head) = self.cities.records.get(i).map(|r| r.head.clone()) else { return };
        let pos: Vec<u16> = from_head.split_whitespace().filter_map(|w| w.parse().ok()).collect();
        let Some(from) = (pos.len() == 2).then(|| Hex::new(pos[0], pos[1])) else { return };
        let refuse = |editor: &mut Editor, why: &str| {
            editor.message = format!("Not moved: {why}");
            editor.show_panel();
        };
        let Some((kind, road)) = self.map().tile(to).map(|t| (t.kind, t.road)) else {
            return refuse(self, "that is off the map");
        };
        if to == from {
            return refuse(self, "it is there already");
        }
        if kind == TileType::Water && !road {
            return refuse(self, "a city is not built on the water");
        }
        if self.cities.find(&head_of(to)).is_some() {
            return refuse(self, "another city is there");
        }
        // What its old hex is now: the ground most of its neighbours are.
        let mut grounds: Vec<(TileType, usize)> = Vec::new();
        for n in self.map().neighbours(from) {
            let Some(kind) = self.map().tile(n).map(|t| t.kind).filter(|k| *k != TileType::City) else { continue };
            match grounds.iter_mut().find(|(k, _)| *k == kind) {
                Some((_, count)) => *count += 1,
                None => grounds.push((kind, 1)),
            }
        }
        let ground = grounds.iter().max_by_key(|(_, n)| *n).map_or(TileType::Grass, |(k, _)| *k);
        let before = self.texts();
        let mut cities = self.cities.clone();
        cities.records[i].head = head_of(to);
        let after = (self.units.to_text(), cities.to_text());
        self.history.commit();
        let map = &mut self.screen.game.map;
        self.history.set(map, from, ground);
        self.history.set(map, to, TileType::City);
        let terrain = self.map().to_text();
        if let Err(e) = scenario::parse(&terrain, Some(&after.0), Some(&after.1)) {
            self.history.discard(&mut self.screen.game.map);
            return refuse(self, &e.to_string());
        }
        let old = std::mem::replace(&mut self.cities, cities);
        self.drafts_follow(&old);
        self.history.records_with_tiles(before, after);
        let _ = self.rebuild();
        self.modified = true;
        self.unkept = true;
        self.armed = None;
        let name = self.cities.records[i].get("name").unwrap_or("The city").to_string();
        self.message = format!("{name} moved to row {}, column {}", to.row, to.col);
        self.screen.game.set_cursor(to);
        self.show_panel();
    }

    pub fn remove_city(&mut self) {
        self.keep_forms();
        let Some(i) = self.city else { return };
        if self.edit_records(|_, cities| {
            cities.remove(i);
            Ok(())
        }) == Ok(true)
        {
            self.city = None;
        }
        self.show_panel();
    }

    /// A new kind of unit (one that walks on grass), chosen.
    pub fn add_unit(&mut self) {
        self.keep_forms();
        let id = (1..).map(|n| format!("newunit{n}")).find(|id| self.units.find(id).is_none()).unwrap_or_default();
        let kept = self.edit_records(|units, _| {
            let mut record = Record::new(&id);
            for (key, value) in [("name", "New Unit"), ("strength", "1"), ("moves", "10"), ("enter", "grass 2, city 1")]
            {
                record.set(key, value);
            }
            units.records.push(record);
            Ok(())
        });
        if kept == Ok(true) {
            self.unit = Some(self.units.records.len() - 1);
        }
        self.show_panel();
    }

    /// The chosen kind of unit goes, if no city builds or keeps it.
    pub fn remove_unit(&mut self) {
        self.keep_forms();
        let Some(u) = self.unit else { return };
        let head = self.units.records[u].head.clone();
        let users = forms::users(&self.cities, &head);
        if users > 0 {
            self.message = format!("Not removed: {users} cities build or keep {head}");
            self.show_panel();
            return;
        }
        if self.edit_records(|units, _| {
            units.remove(u);
            Ok(())
        }) == Ok(true)
        {
            self.unit = None;
        }
        self.show_panel();
    }
}

/// True if what a form read differs from the record. (A key of one line
/// is its first line: the form shows no other, and a record written by hand
/// with two is not changed by being looked at.)
fn differs(record: &Record, read: &[(String, Vec<String>)]) -> bool {
    read.iter().any(|(key, values)| {
        let now: Vec<String> = if key == "id" {
            vec![record.head.clone()]
        } else if forms::CITY_LISTS.iter().chain(&forms::UNIT_LISTS).any(|(k, _)| k == key) {
            record.all(key).iter().filter(|v| !v.trim().is_empty()).map(|v| v.trim().to_string()).collect()
        } else {
            record.get(key).map(str::trim).filter(|v| !v.is_empty()).into_iter().map(String::from).collect()
        };
        now != *values
    })
}

/// The id a unit's form says (its Id field), if it has one.
fn read_id(read: &[(String, Vec<String>)]) -> Option<String> {
    read.iter().find(|(k, _)| k == "id").and_then(|(_, v)| v.first().cloned())
}

/// Why `id` is no good for a new kind of unit among `units`, if it is not.
fn bad_id(units: &Records, id: &str) -> Option<String> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
        return Some(format!("\"{id}\" is not an id: lower-case letters, digits and _"));
    }
    units.find(id).map(|_| format!("there is a kind {id} already"))
}

/// What a form read goes into a record: a key of one line set (or taken
/// away, empty), a key of several lines set to them.
fn write_fields(record: &mut Record, read: &[(String, Vec<String>)]) {
    for (key, values) in read {
        // (A unit's id is its head, renamed apart: `keep_unit`.)
        if key == "id" {
            continue;
        }
        if forms::CITY_LISTS.iter().chain(&forms::UNIT_LISTS).any(|(k, _)| k == key) {
            record.set_all(key, values);
        } else {
            record.set(key, values.first().map_or("", String::as_str));
        }
    }
}

/// The city builds and keeps the kind `to` where it had `from`.
fn swap_unit(city: &mut Record, from: &str, to: &str) {
    for line in &mut city.lines {
        if let Line::Field(key, value) = line {
            if key == "produce" || key == "garrison" {
                let mut words = value.split_whitespace();
                if words.next() == Some(from) {
                    let rest: Vec<&str> = words.collect();
                    *value = std::iter::once(to).chain(rest).collect::<Vec<_>>().join(" ");
                }
            }
        }
    }
}

fn plural<'a>(n: usize, one: &'a str, many: &'a str) -> &'a str {
    if n == 1 { one } else { many }
}

impl Scene for Editor {
    fn screen(&self) -> &MapScreen {
        &self.screen
    }

    fn screen_mut(&mut self) -> &mut MapScreen {
        &mut self.screen
    }

    fn resize(&mut self, viewport: Size) {
        Editor::resize(self, viewport);
    }

    fn pump(&mut self) {
        Editor::pump(self);
    }

    fn frame(&mut self, now_ms: u64) {
        self.screen.frame(now_ms);
        self.refresh();
    }

    /// The chosen city, ringed on the minimap (in its modes).
    fn minimap_marks(&self) -> hexlords::render::MiniMarks {
        let chosen = (self.mode != Mode::Terrain).then_some(self.city).flatten();
        let ring = chosen.and_then(|i| self.cities.records.get(i)).and_then(|r| {
            let pos: Vec<u16> = r.head.split_whitespace().filter_map(|w| w.parse().ok()).collect();
            (pos.len() == 2).then(|| (Hex::new(pos[0], pos[1]), hexlords::render::CHOSEN_COLOR))
        });
        hexlords::render::MiniMarks { rings: ring.into_iter().collect(), line: None }
    }

    /// The hexes the brush would paint.
    fn marked(&self, hex: Hex) -> bool {
        self.preview.contains(&hex)
    }

    fn mark_color(&self) -> [f32; 4] {
        BRUSH_TINT
    }

    /// Quitting with unsaved changes has to be asked for twice.
    fn confirm_quit(&mut self) -> bool {
        // What a field says is a change too, and is kept as one.
        self.keep_forms();
        self.autosave();
        let sure = self.may_discard(Discard::Quit);
        self.refresh();
        sure
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pictures offered for a unit are the units' own: the others'
    /// stacks' banners and ships in the same directory are not (they were,
    /// once `assetgen` drew them there).
    #[test]
    fn the_pictures_offered_are_no_banners_or_ships() {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let offered = pictures(&assets, None, None);
        assert!(offered.contains(&"units/archers.png".to_string()), "{offered:?}");
        assert!(offered.contains(&"units/default_unit.png".to_string()), "{offered:?}");
        assert!(assets.join("units/banner_red.png").exists() && assets.join("units/ship_blue.png").exists());
        assert!(offered.iter().all(|p| !is_stack_image(p)), "{offered:?}");
    }
}
