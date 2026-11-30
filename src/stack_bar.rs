//! The stack's boxes under the map: a box for its leader (its commander),
//! then one for each of the eight units a hex holds, in the stack's order;
//! each a button with the unit's icon and its strength and moves (empty
//! boxes stay, dimmed). The pointer on one opens a box over it with all
//! about the unit (the tip). The game's screen (`session`) and the watched
//! game (`simulation`) both have it: the scene says what each box shows,
//! and what a click on one does.
//!
//! Also the units' icons for the UI, drawn the first time each is asked
//! for ([`Icons`]).
//!
//! Not a port: the C++ had no panels.

use std::collections::HashMap;
use std::path::Path;

use turbo_ferret::widgets::ImageWidget;
use turbo_ferret::{Image, ImageHandle, LayoutParams, Point, Rect, TbId, Ui, Visibility, WidgetId};

use crate::render::{AssetDirs, PictureSet, unit_icon};
use crate::state::{DEFAULT_UNIT_IMAGE, MAX_STACK, Map, Side, Unit, UnitId};

/// How many boxes the stack has for units: one for each a hex can hold. Its
/// leader (its commander) has one more, on the left: [`LEADER_ID`].
pub const STACK_SLOTS: usize = MAX_STACK;
pub const LEADER_ID: &str = "unit_leader";
/// The box about the unit under the pointer, and its lines (`tip_0` ...).
pub const UNIT_TIP_ID: &str = "unit_tip";
pub const TIP_LINES: usize = 7;
/// A unit's box: its width (less if they do not fit), the space between
/// two, and the size of the icon in it, in dp.
const SLOT_DP: i32 = 84;
pub const SLOT_SPACING_DP: i32 = 4;
pub const ICON_DP: i32 = 40;
/// How far the tip stays from the box it is about, in dp.
const TIP_SPACING_DP: i32 = 5;

/// The look of a unit's box in the stack: of one on the hex, and of one on
/// its way there (the owner's word, 2026-11-22: "use some color coding to
/// make it clearer what is happening (there now vs will be there soon)").
const SLOT_SKIN: &str = "UnitSlot";
const COMING_SKIN: &str = "UnitComing";

/// The id of the button of the `i`th unit of the stack.
pub fn unit_button_id(i: usize) -> String {
    format!("unit_{i}")
}

/// The box a button's id is: 0 the leader's, then the units' (`None`: not
/// one of the stack's).
pub fn box_of(id: TbId) -> Option<usize> {
    if id == TbId::new(LEADER_ID) {
        return Some(0);
    }
    (0..STACK_SLOTS).find(|i| id == TbId::new(&unit_button_id(*i))).map(|i| i + 1)
}

/// The units in the stack's boxes, of the units `ids` (in the stack's
/// order): its leader first (`None` if it has none), then a box for each of
/// the eight a hex holds, its units in their order (`None` for an empty
/// box).
pub fn boxes(map: &Map, ids: &[UnitId]) -> Vec<Option<UnitId>> {
    let leader = ids.iter().copied().find(|id| map.is_commander(*id));
    let mut boxes = vec![leader];
    boxes.extend(ids.iter().copied().filter(|id| Some(*id) != leader).map(Some));
    boxes.resize(STACK_SLOTS + 1, None);
    boxes
}

/// What the leader's empty box says: whose it is (the map's first kind of
/// commander).
pub fn leader_word(map: &Map) -> String {
    map.units().kinds().iter().find(|k| k.commander > 0).map_or("Leader", |k| k.name.as_str()).to_string()
}

/// A unit's icon, by its kind's picture, its side, its level (the ring) and
/// whether it defends (a badge).
pub type IconKey = (String, Side, u8, bool);

/// The key of a unit's icon, as its box shows it.
pub fn icon_key(map: &Map, unit: &Unit) -> IconKey {
    let image = map.units().kind_of(unit).map_or(DEFAULT_UNIT_IMAGE, |kind| kind.image.as_str());
    (image.to_string(), unit.side(), unit.level, unit.defending)
}

/// The units' icons drawn so far, for the UI, and where their pictures come
/// from (the map's own assets first; the set of them chosen, if the map has
/// sets): a unit of the viewer's side is drawn with the set's pictures of
/// ours, another side's with those of theirs.
pub struct Icons {
    assets: AssetDirs,
    /// The side whose units are ours (none: every unit is drawn as ours).
    viewer: Option<Side>,
    /// By the key, and whether the unit is another side's.
    made: HashMap<(IconKey, bool), ImageHandle>,
    /// The boxes' pictures, by the key, whether the unit is another side's,
    /// and how wide (`Icons::boxed`).
    boxed: HashMap<(IconKey, bool, i32), ImageHandle>,
}

impl Icons {
    pub fn new(assets: &Path, map_assets: Option<&Path>) -> Icons {
        Icons { assets: AssetDirs::new(assets, map_assets), viewer: None, made: HashMap::new(), boxed: HashMap::new() }
    }

    /// Draw the units with the set of pictures `set` (none: as the asset
    /// directories have them) from now on: the icons drawn so far go.
    pub fn use_set(&mut self, set: Option<&PictureSet>) {
        if self.assets.set() != set {
            self.assets = self.assets.clone().with_set(set);
            self.made.clear();
            self.boxed.clear();
        }
    }

    /// The set of pictures the units are drawn with, if one is chosen.
    pub fn set(&self) -> Option<&PictureSet> {
        self.assets.set()
    }

    /// The side whose units are ours from now on (the person at the
    /// screen; none: every unit is drawn as ours).
    pub fn set_viewer(&mut self, viewer: Option<Side>) {
        self.viewer = viewer;
    }

    /// True if a unit of `side` is drawn as another side's.
    pub fn theirs(&self, side: Side) -> bool {
        self.viewer.is_some_and(|v| v != side)
    }

    /// The icon of a unit whose kind is drawn with `image`, of `side`, for
    /// the UI: drawn the first time it is asked for. A picture that cannot
    /// be read is the default unit's; if that cannot be read either, the
    /// disc alone. The image is named by the file of its picture (and the
    /// rest of the key), so a test can tell which it is.
    pub fn get(&mut self, ui: &mut Ui, key: &IconKey) -> ImageHandle {
        let theirs = self.theirs(key.1);
        if let Some(handle) = self.made.get(&(key.clone(), theirs)) {
            return handle.clone();
        }
        let (icon, file) = self.draw(ui, key, theirs, None);
        let (_, side, level, defending) = key;
        let size = icon.size.h;
        let name = format!("unit icon {file} {side:?} {level} {defending} {size}");
        let handle = ui.image_from_pixels(&name, icon.size, &icon.rgba);
        self.made.insert((key.clone(), theirs), handle.clone());
        handle
    }

    /// The picture of a stack's box: the icon as [`Icons::get`] draws it,
    /// in the middle of an image `width` pixels wide, its ribbon in that
    /// image's corner (`unit_icon::in_box`).
    pub fn boxed(&mut self, ui: &mut Ui, key: &IconKey, width: i32) -> ImageHandle {
        let theirs = self.theirs(key.1);
        if let Some(handle) = self.boxed.get(&(key.clone(), theirs, width)) {
            return handle.clone();
        }
        let (icon, file) = self.draw(ui, key, theirs, Some(width));
        let (_, side, level, defending) = key;
        let size = icon.size.h;
        let name = format!("unit icon {file} {side:?} {level} {defending} {size} in a box {width}");
        let handle = ui.image_from_pixels(&name, icon.size, &icon.rgba);
        self.boxed.insert((key.clone(), theirs, width), handle.clone());
        handle
    }

    /// The icon of `key` and the file of its picture: square, its ribbon
    /// on it; or, `in_box` of a width, in a box's image of that width.
    fn draw(&self, ui: &Ui, key: &IconKey, theirs: bool, in_box: Option<i32>) -> (Image, String) {
        let (image, side, level, defending) = key;
        let picture = self.assets.image_as(image, theirs).or_else(|_| self.assets.image_as(DEFAULT_UNIT_IMAGE, theirs));
        let size = ui.dimension_converter().dp_to_px(ICON_DP);
        let drawn = picture.as_ref().ok().map(|(picture, _)| picture);
        let mut icon = unit_icon(drawn, *side, if in_box.is_some() { 1 } else { *level }, size);
        if *defending {
            icon = unit_icon::defender_badge(icon);
        }
        if let Some(width) = in_box {
            icon = unit_icon::in_box(icon, width, *level);
        }
        (icon, picture.map_or("no picture".to_string(), |(_, file)| file.display().to_string()))
    }
}

/// What a box shows of its unit: its icon, its numbers, whether it is
/// selected (pressed in) and whether it is on its way to the hex (a box of
/// another color).
pub struct BoxShows {
    pub icon: IconKey,
    pub numbers: String,
    pub chosen: bool,
    pub coming: bool,
}

/// A text widget, with what it says now (written only when that changes).
struct Text {
    widget: WidgetId,
    text: String,
}

impl Text {
    fn set(&mut self, ui: &mut Ui, text: &str) {
        if self.text != text {
            ui.set_text(self.widget, text);
            self.text = text.to_string();
        }
    }
}

/// A unit's place in the stack: a button with the unit's icon and its numbers.
struct Slot {
    button: WidgetId,
    icon: WidgetId,
    numbers: Text,
    /// The icon it shows now, and whether as another side's unit.
    shows: Option<(IconKey, bool)>,
    /// Its unit is not on the hex yet (in rounds: on its way to join the
    /// stack), and the box is in the color of those (`COMING_SKIN`).
    coming: bool,
}

fn find(ui: &Ui, id: &str) -> Result<WidgetId, String> {
    ui.find(ui.root(), TbId::new(id)).ok_or(format!("no widget with id {id}"))
}

fn set_visibility(ui: &mut Ui, widget: WidgetId, visibility: Visibility) {
    if ui.node(widget).is_some_and(|n| n.visibility() != visibility) {
        ui.set_visibility(widget, visibility);
    }
}

impl Slot {
    /// The resource the slot with the id `id` is made from (made in code,
    /// so that their number is a constant, not a list in the layout).
    fn resource(id: &str) -> String {
        format!(
            "TBButton: id: {id}, skin: {SLOT_SKIN}, is-focusable: 0\n\
             \tTBLayout: axis: y, spacing: 2\n\
             \t\tTBImageWidget: id: {id}_icon\n\
             \t\tTBTextField: id: {id}_text, text-align: center\n"
        )
    }

    /// Make the slot `id` in `row`.
    fn make(ui: &mut Ui, row: WidgetId, id: &str) -> Result<Slot, String> {
        ui.inflate(row, &Slot::resource(id)).map_err(|e| format!("a box of the stack: {e}"))?;
        let (button, icon) = (find(ui, id)?, find(ui, &format!("{id}_icon"))?);
        let numbers = Text { widget: find(ui, &format!("{id}_text"))?, text: String::new() };
        Ok(Slot { button, icon, numbers, shows: None, coming: false })
    }
}

/// The stack's boxes, and the tip the pointer opens over one.
pub struct StackBar {
    row: WidgetId,
    /// The leader's box first, then the units'.
    slots: Vec<Slot>,
    tip: WidgetId,
    tip_lines: Vec<Text>,
    /// How wide the boxes' pictures are, in pixels: the inside of a box.
    picture_w: i32,
}

impl StackBar {
    /// Make the boxes in the layout's `row`, and find the tip
    /// ([`UNIT_TIP_ID`], its lines `tip_0` ...).
    pub fn make(ui: &mut Ui, row: &str) -> Result<StackBar, String> {
        let row = find(ui, row)?;
        let mut slots = vec![Slot::make(ui, row, LEADER_ID)?];
        for i in 0..STACK_SLOTS {
            slots.push(Slot::make(ui, row, &unit_button_id(i))?);
        }
        let tip = find(ui, UNIT_TIP_ID)?;
        // The box is over the map, and the pointer goes through it.
        ui.set_ignore_input(tip, true);
        let tip_lines = (0..TIP_LINES)
            .map(|i| Ok(Text { widget: find(ui, &format!("tip_{i}"))?, text: String::new() }))
            .collect::<Result<_, String>>()?;
        Ok(StackBar { row, slots, tip, tip_lines, picture_w: 0 })
    }

    /// Size the boxes to fit `room` pixels across (as wide as they are
    /// meant to be, or less), in a row no wider than `max_w`.
    pub fn size(&mut self, ui: &mut Ui, room: i32, max_w: i32) {
        let dp = |ui: &Ui, dp: i32| ui.dimension_converter().dp_to_px(dp);
        let gap = dp(ui, SLOT_SPACING_DP);
        let boxes = self.slots.len() as i32;
        let fit = (room - gap * (boxes - 1)) / boxes;
        let slot_w = dp(ui, SLOT_DP).min(fit).max(0);
        // (Inside the box's padding and its layout's: 8 dp each side.)
        let inside = (slot_w - dp(ui, 16)).max(0);
        let icon = dp(ui, ICON_DP).min(inside);
        // The picture is as wide as the inside of the box, its ribbon in the
        // corner (where the box is narrower than the icon: the icon, made
        // smaller).
        let picture_w = inside.max(dp(ui, ICON_DP));
        if picture_w != self.picture_w {
            self.picture_w = picture_w;
            self.forget();
        }
        let shown_w = if inside >= dp(ui, ICON_DP) { inside } else { icon };
        for slot in &self.slots {
            let mut lp = LayoutParams::default();
            lp.set_width(slot_w);
            ui.set_layout_params(slot.button, Some(lp));
            ui.set_layout_params(slot.icon, Some(LayoutParams::fixed(shown_w, icon)));
            // The numbers are cut short, not the box made wider, when it is
            // narrow.
            let numbers = LayoutParams { min_w: Some(0), max_w: Some(inside), ..LayoutParams::default() };
            ui.set_layout_params(slot.numbers.widget, Some(numbers));
        }
        // The slots do not push the sidebar off a narrow window.
        ui.set_layout_params(self.row, Some(LayoutParams { max_w: Some(max_w), ..LayoutParams::default() }));
    }

    /// Show what each box shows (`shows[0]` the leader's; `None`: empty);
    /// the leader's empty box says `leader_word`.
    pub fn show(&mut self, ui: &mut Ui, icons: &mut Icons, shows: &[Option<BoxShows>], leader_word: &str) {
        for (i, slot) in self.slots.iter_mut().enumerate() {
            let unit = shows.get(i).and_then(Option::as_ref);
            let key = unit.map(|u| (u.icon.clone(), icons.theirs(u.icon.1)));
            if slot.shows != key {
                let handle =
                    key.as_ref().map_or(ImageHandle::default(), |(key, _)| icons.boxed(ui, key, self.picture_w));
                ui.with_widget::<ImageWidget, _>(slot.icon, |w, cx| w.set_image(cx, handle));
                slot.shows = key;
            }
            let empty_word = if i == 0 { leader_word } else { "" };
            slot.numbers.set(ui, unit.map_or(empty_word, |u| u.numbers.as_str()));
            let button = slot.button;
            // An empty box stays, dimmed.
            if ui.node(button).is_some_and(|n| n.is_disabled() != unit.is_none()) {
                ui.set_disabled(button, unit.is_none());
            }
            // One on its way to the hex has a box of another color.
            let on_its_way = unit.is_some_and(|u| u.coming);
            if slot.coming != on_its_way {
                slot.coming = on_its_way;
                ui.set_skin(button, TbId::new(if on_its_way { COMING_SKIN } else { SLOT_SKIN }));
            }
            // The selected units' boxes are pressed in: lighter, in a green
            // line.
            let pressed = i32::from(unit.is_some_and(|u| u.chosen));
            if ui.value(button).as_int() != pressed {
                ui.set_value(button, pressed);
            }
        }
    }

    /// The box the pointer is on, if it is on one (0: the leader's).
    pub fn hovered(&self, ui: &Ui) -> Option<usize> {
        let hovered = ui.hovered();
        self.slots.iter().position(|slot| Some(slot.button) == hovered)
    }

    /// The `i`th box's button (0: the leader's).
    pub fn button(&self, i: usize) -> Option<WidgetId> {
        self.slots.get(i).map(|slot| slot.button)
    }

    /// The numbers under the icons of the boxes that have a unit, the first
    /// box first.
    pub fn numbers(&self) -> Vec<&str> {
        self.slots.iter().filter(|slot| slot.shows.is_some()).map(|slot| slot.numbers.text.as_str()).collect()
    }

    /// Of each box [`StackBar::numbers`] lists: whether it is in the color
    /// of those on their way to the hex, and whether it is pressed in.
    pub fn looks(&self, ui: &Ui) -> Vec<(bool, bool)> {
        let filled = self.slots.iter().filter(|slot| slot.shows.is_some());
        filled.map(|slot| (slot.coming, ui.value(slot.button).as_int() != 0)).collect()
    }

    /// The picture the `i`th box shows (0: the leader's): the image of the
    /// unit's kind and its side (`None` for an empty box).
    pub fn icon(&self, i: usize) -> Option<(&str, Side)> {
        self.slots.get(i)?.shows.as_ref().map(|((image, side, _, _), _)| (image.as_str(), *side))
    }

    /// The image the `i`th box shows (0: the leader's; empty for an empty
    /// box): its name says which picture it is (`Icons::get`).
    pub fn image(&self, ui: &Ui, i: usize) -> ImageHandle {
        let Some(slot) = self.slots.get(i) else { return ImageHandle::default() };
        ui.get::<ImageWidget>(slot.icon).map_or(ImageHandle::default(), |w| w.image().clone())
    }

    /// Forget what the boxes show: they are drawn again when next shown
    /// (the pictures changed).
    pub fn forget(&mut self) {
        for slot in &mut self.slots {
            slot.shows = None;
        }
    }

    /// The tip says `lines` (as many as it has room for), over the widget
    /// `at` (a box: above it, or below, or wherever it fits) or `beside` it
    /// (to its left: a button of the sidebar); with no lines, or nowhere,
    /// it closes.
    pub fn show_tip(&mut self, ui: &mut Ui, lines: &[String], at: Option<(WidgetId, bool)>) {
        let lines = &lines[..lines.len().min(TIP_LINES)];
        for (i, line) in self.tip_lines.iter_mut().enumerate() {
            line.set(ui, lines.get(i).map_or("", String::as_str));
            // The box is as tall as what it says.
            let visibility = if i < lines.len() { Visibility::Visible } else { Visibility::Gone };
            set_visibility(ui, line.widget, visibility);
        }
        match at.filter(|_| !lines.is_empty()) {
            Some((widget, beside)) => self.open_tip(ui, widget, beside),
            None => set_visibility(ui, self.tip, Visibility::Gone),
        }
    }

    /// The lines of the tip (none while it is closed).
    pub fn tip(&self, ui: &Ui) -> Vec<&str> {
        let open = ui.node(self.tip).is_some_and(|n| n.visibility() == Visibility::Visible);
        let lines = self.tip_lines.iter().map(|line| line.text.as_str()).filter(|text| !text.is_empty());
        lines.filter(|_| open).collect()
    }

    /// Show the tip over `widget` (in the window: above it if it fits
    /// above, and wherever it fits in a window too small for either), or
    /// `beside` it (to its left), inside the window.
    fn open_tip(&mut self, ui: &mut Ui, widget: WidgetId, beside: bool) {
        set_visibility(ui, self.tip, Visibility::Visible);
        let size = ui.preferred_size_free(self.tip).pref;
        let window = ui.viewport();
        let spacing = ui.dimension_converter().dp_to_px(TIP_SPACING_DP);
        let at = Rect::from_origin_size(ui.to_root(widget, Point::ZERO), ui.rect(widget).size());
        if beside {
            let x = (at.x - spacing - size.w).max(0);
            let y = at.y.min(window.h - size.h).max(0);
            ui.set_rect(self.tip, Rect::new(x, y, size.w, size.h));
            return;
        }
        let x = at.x.min(window.w - size.w).max(0);
        let (above, below) = (at.y - spacing - size.h, at.bottom() + spacing);
        let y = if above >= 0 {
            above
        } else if below + size.h <= window.h {
            below
        } else {
            (window.h - size.h).max(0)
        };
        ui.set_rect(self.tip, Rect::new(x, y, size.w, size.h));
    }
}
