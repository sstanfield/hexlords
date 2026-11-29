//! The editor's city and unit modes (the owner's word, 2026-11-26: "allow the
//! mapeditor to edit any and all aspects of a map not just terrain"): a panel
//! over the map area (the minimap stays, and rings the chosen city), in three
//! columns, built again whenever what it shows changes.
//!
//! - **Cities:** every city; the chosen one's fields (name, side, walls,
//!   taxes, the level it trains at, what it builds and who stands in it); and
//!   a unit of those, edited for every city that has it, or as a copy for
//!   this city alone (it builds its own kind from then on).
//! - **Units:** every kind of unit; the chosen one's fields and the cities
//!   that build it; and one of those cities, edited there.
//!
//! The panel holds no data: the editor's records (`records`) are what it
//! shows, and what its fields say goes back into them as soon as the person
//! leaves the field (another field, a button, the map, Enter), checked by
//! the game's reader. An edit the reader refuses is a draft (the editor's):
//! the form shows it in place of the record, with why, until it is mended.

use hexlords::gui::build::{self, WindowParts};
use turbo_ferret::widgets::{ScrollContainer, ScrollMode};
use turbo_ferret::{LayoutParams, Point, Rect, TbId, Ui, WidgetId};

use crate::records::{Record, Records};

/// What the panel shows: the cities, or the units.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Mode {
    Terrain,
    Cities,
    Units,
}

/// A city's fields, a line each, and its fields of several lines.
pub const CITY_KEYS: [(&str, &str); 6] = [
    ("name", "Name"),
    ("side", "Side"),
    ("capital", "Capital of"),
    ("walls", "Walls"),
    ("income", "Taxes"),
    ("trains", "Trains"),
];
pub const CITY_LISTS: [(&str, &str); 2] = [("produce", "Builds"), ("garrison", "Garrison")];
/// A unit's.
pub const UNIT_KEYS: [(&str, &str); 11] = [
    ("id", "Id"),
    ("name", "Name"),
    ("image", "Picture"),
    ("strength", "Strength"),
    ("moves", "Moves"),
    ("upkeep", "Upkeep"),
    ("price", "Price"),
    ("commander", "Commander"),
    ("travels", "Travels"),
    ("carries", "Carries"),
    ("siege", "Siege"),
];
pub const UNIT_LISTS: [(&str, &str); 2] = [("enter", "Enters"), ("bonus", "Bonus")];

/// A form's keys: each with what its label says.
type Keys<'a> = &'a [(&'a str, &'a str)];
/// What names the button beside a line of a list (its key, its place).
type Opener<'a> = &'a dyn Fn(&str, usize) -> String;

/// What the person sees each field's value hint as.
fn hint(key: &str) -> &'static str {
    match key {
        "side" => "black white red green blue orange yellow purple neutral",
        "capital" => "the side whose capital it is (empty: none)",
        "trains" => "regular, veteran or elite",
        "produce" => "unit turns [cost]",
        "garrison" => "unit [how many]",
        "travels" => "land, sea or air",
        "enter" => "grass 2, forest 4, city 1, road 1 ...",
        "bonus" => "forest 1, city 1 ...",
        "image" => "units/name.png",
        _ => "",
    }
}

/// The words a key of a few may say, if it is one.
pub fn choices(key: &str) -> Option<&'static [&'static str]> {
    match key {
        "side" => Some(&["neutral", "black", "white", "red", "green", "blue", "orange", "yellow", "purple"]),
        "capital" => Some(&["black", "white", "red", "green", "blue", "orange", "yellow", "purple"]),
        "trains" => Some(&["regular", "veteran", "elite"]),
        "travels" => Some(&["land", "sea", "air"]),
        _ => None,
    }
}

/// The button that puts `word` in the field of `key`.
pub fn choice_id(form: char, key: &str, word: &str) -> String {
    format!("{form}choice_{key}_{word}")
}

/// The ids of the panel's buttons and fields.
pub const PANEL_ID: &str = "editor_panel";
pub const ADD_CITY_ID: &str = "add_city";
pub const REMOVE_CITY_ID: &str = "remove_city";
pub const MOVE_CITY_ID: &str = "move_city";
pub const ADD_UNIT_ID: &str = "add_unit";
pub const REMOVE_UNIT_ID: &str = "remove_unit";
pub const SCOPE_ALL_ID: &str = "unit_for_all";
pub const SCOPE_CITY_ID: &str = "unit_for_city";
pub const CLOSE_PANEL_ID: &str = "close_panel";

pub fn city_row_id(i: usize) -> String {
    format!("city_row_{i}")
}
pub fn unit_row_id(i: usize) -> String {
    format!("unit_row_{i}")
}
/// A button beside a city's line of what it builds or keeps: that unit.
pub fn city_unit_id(key: &str, i: usize) -> String {
    format!("city_unit_{key}_{i}")
}
/// A button for a city that builds the unit shown.
pub fn builder_id(i: usize) -> String {
    format!("builder_{i}")
}
/// A picture of the library, for the unit's `image`.
pub fn picture_id(i: usize) -> String {
    format!("picture_{i}")
}
/// The field of `key` (its `i`th line), in a city's form or a unit's.
pub fn field_id(form: char, key: &str, i: usize) -> String {
    format!("{form}f_{key}_{i}")
}

/// How the unit shown in city mode is edited: for every city, or as a copy
/// for the chosen city alone.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Scope {
    All,
    City,
}

/// What the panel is to show.
pub struct View<'a> {
    pub mode: Mode,
    pub units: &'a Records,
    pub cities: &'a Records,
    pub city: Option<usize>,
    pub unit: Option<usize>,
    pub scope: Scope,
    /// The pictures to choose a unit's from.
    pub pictures: &'a [String],
    /// What the panel says at its top (what the last edit came to).
    pub note: &'a str,
    /// The map is a single terrain file: it has no units or cities to edit.
    pub terrain_only: bool,
    /// Why a file of the map's units or cities could not be read, if one
    /// could not: they are not edited, and not written.
    pub unreadable: Option<&'a str>,
    /// An edit of the chosen city, of the chosen unit, that the game cannot
    /// read: the record as the person typed it, shown in place of the
    /// record, and why it is not in the map.
    pub city_draft: Option<(&'a Record, &'a str)>,
    pub unit_draft: Option<(&'a Record, &'a str)>,
}

/// A form's fields: for each key, its fields (one, or a line each and one
/// for a new line).
pub struct Form {
    pub fields: Vec<(String, Vec<WidgetId>)>,
}

impl Form {
    /// What the fields say, key by key (the lines of a list in their order,
    /// the empty ones left out).
    pub fn read(&self, ui: &Ui) -> Vec<(String, Vec<String>)> {
        self.fields
            .iter()
            .map(|(key, ids)| {
                let values = ids.iter().map(|id| ui.text(*id).unwrap_or("").trim().to_string());
                (key.clone(), values.filter(|v| !v.is_empty()).collect())
            })
            .collect()
    }
}

/// The panel and its forms, as last built.
pub struct Panel {
    pub parts: WindowParts,
    pub city_form: Option<Form>,
    pub unit_form: Option<Form>,
    /// Its three columns' scroll containers, and what the second and third
    /// showed (their place is kept when they show the same again).
    pub scrolls: [WidgetId; 3],
    pub showing: (Option<usize>, Option<usize>),
    /// The chosen row of the list, if it has one.
    pub chosen_row: Option<WidgetId>,
}

impl Panel {
    /// Where its columns are scrolled to.
    pub fn scrolled(&self, ui: &Ui) -> [Point; 3] {
        self.scrolls.map(|s| ui.scroll_info(s).map_or(Point::ZERO, |i| i.pos))
    }
}

fn dp(ui: &Ui, v: i32) -> i32 {
    ui.dimension_converter().dp_to_px(v)
}

/// A column that scrolls, `w` x `h`: the scroll container, and what goes in
/// it.
fn scrolled(ui: &mut Ui, parent: WidgetId, w: i32, h: i32) -> (WidgetId, WidgetId) {
    let scroll = ui.add(parent, ScrollContainer::new(ScrollMode::YAuto).with_adapt_content_size(true));
    ui.set_layout_params(scroll, Some(LayoutParams::fixed(w, h)));
    (scroll, build::column(ui, scroll, dp(ui, 3)))
}

/// A label and a field for one line of `key`, `w` wide in all.
fn field(ui: &mut Ui, parent: WidgetId, (label, id, value): (&str, &str, &str), w: i32) -> Option<WidgetId> {
    let resource = format!(
        "TBLayout: axis: x, spacing: 4, position: center\n\
         \tTBTextField: text-align: left\n\
         \tTBEditField: id: {id}, gravity: left right\n"
    );
    ui.inflate(parent, &resource).ok()?;
    let row = *ui.children(parent).last()?;
    let label_w = dp(ui, 96);
    if let Some(text) = ui.children(row).first().copied() {
        ui.set_text(text, label);
        build::set_width(ui, text, label_w);
    }
    let edit = ui.find(row, TbId::new(id))?;
    ui.set_text(edit, value);
    build::set_width(ui, edit, (w - label_w - dp(ui, 8)).max(dp(ui, 60)));
    Some(edit)
}

/// A form of `record`'s `keys` and `lists`, its fields' ids by `form` (`c`,
/// `u`), `w` wide; beside each line of a list, with `open`, a button that
/// opens what it names (the unit a city builds).
fn form(
    ui: &mut Ui,
    parent: WidgetId,
    (record, form_letter): (&Record, char),
    (keys, lists): (Keys, Keys),
    w: i32,
    open: Option<Opener>,
) -> Form {
    let mut fields = Vec::new();
    for (key, label) in keys {
        let id = field_id(form_letter, key, 0);
        // (A unit's id is its record's head: `unit <id>`.)
        let value = if *key == "id" { record.head.as_str() } else { record.get(key).unwrap_or("") };
        if let Some(edit) = field(ui, parent, (label, &id, value), w) {
            fields.push((key.to_string(), vec![edit]));
        }
        // A key of a few words: a button for each, which puts it in the field.
        if let Some(words) = choices(key) {
            let per_row = 5;
            let mut row = None;
            for (i, word) in words.iter().enumerate() {
                if i % per_row == 0 {
                    row = Some(build::row(ui, parent, dp(ui, 2)));
                }
                if let Some(row) = row {
                    let b = build::button(ui, row, &choice_id(form_letter, key, word), word);
                    ui.set_skin(b, TbId::new("SmallButton"));
                }
            }
        } else if *key == "id" {
            let note = build::text(ui, parent, "      what the cities name it by: a-z, 0-9 and _");
            ui.set_skin(note, TbId::new("MenuKeys"));
        } else if *key == "image" {
            let note = build::text(ui, parent, "      a path in the assets, or a picture below");
            ui.set_skin(note, TbId::new("MenuKeys"));
        }
    }
    for (key, label) in lists {
        build::heading(ui, parent, &format!("{label}  ({})", hint(key)));
        let lines = record.all(key);
        let mut ids = Vec::new();
        for (i, value) in lines.iter().chain(std::iter::once(&"")).enumerate() {
            let id = field_id(form_letter, key, i);
            let row = build::row(ui, parent, dp(ui, 4));
            let field_w = if open.is_some() { w - dp(ui, 70) } else { w };
            let label = if i < lines.len() { "" } else { "new line" };
            if let Some(edit) = field(ui, row, (label, &id, value), field_w) {
                ids.push(edit);
            }
            if let (Some(open), true) = (open, i < lines.len()) {
                build::button(ui, row, &open(key, i), "Unit");
            }
        }
        fields.push((key.to_string(), ids));
    }
    Form { fields }
}

/// Build the panel over `area` (the map's), for `view`; the one there was is
/// closed first.
pub fn build(ui: &mut Ui, root: WidgetId, area: Rect, old: Option<Panel>, view: &View) -> Panel {
    if let Some(old) = old {
        build::close(ui, old.parts.window);
    }
    let parts = build::panel(ui, root, PANEL_ID);
    let content = parts.content;
    let space = dp(ui, 6);
    let header = build::row(ui, content, space * 2);
    let title = match view.mode {
        Mode::Cities => format!("Cities ({})", view.cities.records.len()),
        _ => format!("Units ({})", view.units.records.len()),
    };
    build::heading(ui, header, &title);
    match view.mode {
        Mode::Cities => {
            build::button(ui, header, ADD_CITY_ID, "Add a city at the cursor");
            build::button(ui, header, MOVE_CITY_ID, "Move the city");
            build::button(ui, header, REMOVE_CITY_ID, "Remove the city");
        }
        _ => {
            build::button(ui, header, ADD_UNIT_ID, "Add a kind of unit");
            build::button(ui, header, REMOVE_UNIT_ID, "Remove the kind");
        }
    }
    build::button(ui, header, CLOSE_PANEL_ID, "Terrain (Esc)");
    if !view.note.is_empty() {
        let note = build::text(ui, content, view.note);
        ui.set_skin(note, TbId::new("Warning"));
    }
    if let Some(why) = view.unreadable {
        let note = build::text(ui, content, why);
        ui.set_skin(note, TbId::new("Warning"));
    } else if view.terrain_only {
        build::text(
            ui,
            content,
            "This map is a single terrain file: it has no units or cities. Save it as a map directory (a name with \
             no .map) and open that, to give it some.",
        );
    }
    // Three columns: the list, the chosen record, and the record it leads to.
    let inside_w = area.w - dp(ui, 24);
    let list_w = dp(ui, 220).min(inside_w / 4);
    let col_w = (inside_w - list_w - space * 3) / 2;
    let col_h = (area.h - dp(ui, 90)).max(dp(ui, 120));
    let columns = build::top_row(ui, content, space);
    let (list_scroll, list) = scrolled(ui, columns, list_w, col_h);
    let (middle_scroll, middle) = scrolled(ui, columns, col_w, col_h);
    let (right_scroll, right) = scrolled(ui, columns, col_w, col_h);
    let mut chosen_row = None;
    let (mut city_form, mut unit_form) = (None, None);
    let row_w = list_w - dp(ui, 20);
    match view.mode {
        Mode::Cities => {
            for (i, city) in view.cities.records.iter().enumerate() {
                let name = city.get("name").unwrap_or("(no name)");
                let side = city.get("side").unwrap_or("neutral");
                let label = format!("{name}  {side}");
                let row = list_row(ui, list, (&city_row_id(i), &label), view.city == Some(i), row_w);
                if view.city == Some(i) {
                    chosen_row = Some(row);
                }
            }
            if let Some(city) = view.city.and_then(|i| view.cities.records.get(i)) {
                build::heading(ui, middle, &format!("City at {}", city.head));
                let city = drafted(ui, middle, city, view.city_draft);
                let open = |key: &str, i: usize| city_unit_id(key, i);
                city_form =
                    Some(form(ui, middle, (city, 'c'), (&CITY_KEYS, &CITY_LISTS), col_w - dp(ui, 20), Some(&open)));
                if let Some(unit) = view.unit.and_then(|i| view.units.records.get(i)) {
                    unit_column(ui, right, view, unit, col_w, &mut unit_form, true);
                    pictures(ui, right, view, col_w);
                }
            }
        }
        _ => {
            for (i, unit) in view.units.records.iter().enumerate() {
                let label = unit.get("name").unwrap_or(&unit.head).to_string();
                let row = list_row(ui, list, (&unit_row_id(i), &label), view.unit == Some(i), row_w);
                if view.unit == Some(i) {
                    chosen_row = Some(row);
                }
            }
            if let Some(unit) = view.unit.and_then(|i| view.units.records.get(i)) {
                unit_column(ui, middle, view, unit, col_w, &mut unit_form, false);
                // Those that build it.
                build::heading(ui, middle, "Built in");
                let builders = builders(view.cities, &unit.head);
                if builders.is_empty() {
                    build::text(ui, middle, "No city builds it.");
                }
                for (n, i) in builders.iter().enumerate() {
                    let city = &view.cities.records[*i];
                    let label = format!("{}  ({})", city.get("name").unwrap_or("?"), city.head);
                    list_row(ui, middle, (&builder_id(n), &label), view.city == Some(*i), col_w - dp(ui, 20));
                }
                pictures(ui, middle, view, col_w);
                if let Some(city) = view.city.and_then(|i| view.cities.records.get(i)) {
                    build::heading(ui, right, &format!("City at {}", city.head));
                    let city = drafted(ui, right, city, view.city_draft);
                    city_form = Some(form(ui, right, (city, 'c'), (&CITY_KEYS, &CITY_LISTS), col_w - dp(ui, 20), None));
                }
            }
        }
    }
    for scroll in [list_scroll, middle_scroll, right_scroll] {
        if let Some(parent) = ui.parent(scroll) {
            ui.invalidate_layout(parent);
        }
    }
    build::arrange_panel(ui, parts, area);
    let showing = match view.mode {
        Mode::Cities => (view.city, view.unit),
        _ => (view.unit, view.city),
    };
    Panel { parts, city_form, unit_form, scrolls: [list_scroll, middle_scroll, right_scroll], showing, chosen_row }
}

/// A unit's form, in `parent`: with `scoped`, how it is to be edited (for
/// every city, or for the chosen city alone).
fn unit_column(
    ui: &mut Ui,
    parent: WidgetId,
    view: &View,
    unit: &Record,
    w: i32,
    out: &mut Option<Form>,
    scoped: bool,
) {
    build::heading(ui, parent, &format!("Unit: {}", unit.head));
    if scoped {
        let users = users(view.cities, &unit.head);
        let row = build::row(ui, parent, dp(ui, 4));
        let all = build::button(ui, row, SCOPE_ALL_ID, &format!("For all {users} cities"));
        let one = build::button(ui, row, SCOPE_CITY_ID, "For this city only");
        ui.set_group_id(all, TbId::new("unit_scope"));
        ui.set_group_id(one, TbId::new("unit_scope"));
        ui.set_value(if view.scope == Scope::All { all } else { one }, 1);
        let note = match view.scope {
            Scope::All => "A change here changes the kind for every city that builds or keeps it.",
            Scope::City => {
                "An edit here makes a copy of the kind for this city alone (a new id), and the city builds and \
                 keeps the copy from then on; the others keep the kind as it is."
            }
        };
        build::text(ui, parent, note);
    }
    let unit = drafted(ui, parent, unit, view.unit_draft);
    *out = Some(form(ui, parent, (unit, 'u'), (&UNIT_KEYS, &UNIT_LISTS), w - dp(ui, 20), None));
}

/// The record a form shows: the draft of it, if it has one (an edit the
/// game cannot read), said above the form with why; else the record.
fn drafted<'a>(ui: &mut Ui, parent: WidgetId, record: &'a Record, draft: Option<(&'a Record, &str)>) -> &'a Record {
    let Some((shown, why)) = draft else { return record };
    let note = build::text(ui, parent, &format!("Not in the map: {why}"));
    ui.set_skin(note, TbId::new("Warning"));
    shown
}

/// The library of pictures, for a unit's `image`.
fn pictures(ui: &mut Ui, parent: WidgetId, view: &View, w: i32) {
    if !view.pictures.is_empty() {
        build::heading(ui, parent, "Pictures (a click puts it in Picture)");
        let per_row = 2;
        let mut row = None;
        for (i, picture) in view.pictures.iter().enumerate() {
            if i % per_row == 0 {
                row = Some(build::row(ui, parent, dp(ui, 4)));
            }
            if let Some(row) = row {
                let name = picture.rsplit('/').next().unwrap_or(picture).trim_end_matches(".png");
                let b = build::button(ui, row, &picture_id(i), name);
                build::set_width(ui, b, (w - dp(ui, 30)) / per_row as i32);
            }
        }
    }
}

/// A row of a list: a button, pressed when chosen.
fn list_row(ui: &mut Ui, parent: WidgetId, (id, label): (&str, &str), chosen: bool, w: i32) -> WidgetId {
    let b = build::button(ui, parent, id, label);
    ui.set_skin(b, TbId::new("ListRow"));
    build::set_width(ui, b, w);
    build::text_from_left(ui, b);
    if chosen {
        ui.set_value(b, 1);
    }
    b
}

/// The cities (their records' places) that build the kind `unit`.
pub fn builders(cities: &Records, unit: &str) -> Vec<usize> {
    (0..cities.records.len())
        .filter(|i| cities.records[*i].all("produce").iter().any(|p| p.split_whitespace().next() == Some(unit)))
        .collect()
}

/// How many cities build or keep the kind `unit`.
pub fn users(cities: &Records, unit: &str) -> usize {
    cities
        .records
        .iter()
        .filter(|c| {
            c.all("produce").iter().chain(c.all("garrison").iter()).any(|p| p.split_whitespace().next() == Some(unit))
        })
        .count()
}
