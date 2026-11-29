//! The editor's cities and units (the owner's word, 2026-11-26: "allow the
//! mapeditor to edit any and all aspects of a map not just terrain"): a map
//! directory's records read and written as they were, comments and all; the
//! city mode and the unit mode, a field at a time; a unit made a city's own;
//! every change checked by the game's reader, and undone as a step.

use std::path::{Path, PathBuf};

use hexlords::state::scenario;
use hexlords::state::{Hex, Side};
use mapeditor::editor::Editor;
use mapeditor::forms::{self, Mode, Scope};
use mapeditor::records::Records;
use turbo_ferret::{Modifiers, Point, Size, SpecialKey, TbId};

fn assets() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets")
}

/// A copy of one of the repository's maps, to edit.
fn copy(name: &str) -> PathBuf {
    let from = assets().join("maps").join(name);
    // (One each: the tests run at once.)
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let to = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("records_{name}_{}_{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&to);
    std::fs::create_dir_all(&to).unwrap();
    for file in [scenario::TERRAIN_FILE, scenario::UNITS_FILE, scenario::CITIES_FILE] {
        std::fs::copy(from.join(file), to.join(file)).unwrap();
    }
    to
}

fn open(dir: &Path) -> Editor {
    let map = hexlords::state::Map::load(&scenario::terrain_path(dir)).unwrap();
    Editor::new(&assets(), Size::new(1600, 1000), 96, map, Some(dir.to_path_buf())).expect("the editor starts")
}

fn find(e: &Editor, name: &str) -> Option<turbo_ferret::WidgetId> {
    e.screen.ui.find(e.screen.ui.root(), TbId::new(name))
}

/// Click a button (scrolled into view first: the panel's columns scroll).
fn push(e: &mut Editor, name: &str) {
    let id = find(e, name).unwrap_or_else(|| panic!("no widget {name}"));
    e.screen.ui.scroll_into_view_recursive(id);
    e.screen.settle();
    let r = e.screen.area(id);
    let p = Point::new(r.x + r.w / 2, r.y + r.h / 2);
    e.screen.ui.pointer_move(p, Modifiers::NONE);
    e.screen.ui.pointer_down(p, 1, Modifiers::NONE);
    e.screen.ui.pointer_up(p, Modifiers::NONE);
    e.pump();
}

/// Type `text` into a field of the panel's forms (`c` a city's, `u` a
/// unit's), in place of what it said.
fn put(e: &mut Editor, form: char, key: &str, line: usize, text: &str) {
    let id = find(e, &forms::field_id(form, key, line)).unwrap_or_else(|| panic!("no field {key} {line}"));
    e.screen.ui.set_text(id, text);
}

/// The keyboard goes back to the map (as with Enter, or a click on it):
/// what the fields say is kept.
fn leave(e: &mut Editor) {
    let map = e.screen.map_widget();
    e.screen.ui.set_focus(map);
    e.pump();
}

fn field(e: &Editor, form: char, key: &str, line: usize) -> String {
    let id = find(e, &forms::field_id(form, key, line)).unwrap();
    e.screen.ui.text(id).unwrap_or("").to_string()
}

fn city_named<'a>(e: &'a Editor, name: &str) -> &'a hexlords::state::City {
    e.map().cities().iter().find(|c| c.name == name).unwrap()
}

#[test]
fn every_map_of_the_repository_is_written_as_it_was_read() {
    for entry in std::fs::read_dir(assets().join("maps")).unwrap().flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
        let (terrain, units, cities) =
            (read(scenario::TERRAIN_FILE), read(scenario::UNITS_FILE), read(scenario::CITIES_FILE));
        let (u, c) = (Records::parse("unit", &units), Records::parse("city", &cities));
        let (units2, cities2) = (u.to_text(), c.to_text());
        // The same map, as the game reads it.
        let (a, _) = scenario::parse(&terrain, Some(&units), Some(&cities)).unwrap();
        let (b, _) = scenario::parse(&terrain, Some(&units2), Some(&cities2)).unwrap();
        let names = |m: &hexlords::state::Map| {
            m.cities().iter().map(|c| (c.name.clone(), c.walls, c.income)).collect::<Vec<_>>()
        };
        assert_eq!(names(&a), names(&b), "{}", dir.display());
        assert_eq!(a.units().kinds().len(), b.units().kinds().len(), "{}", dir.display());
        // Every comment is still there.
        let comments = |t: &str| t.lines().filter(|l| l.trim_start().starts_with('#')).count();
        assert_eq!(comments(&units), comments(&units2), "{}", dir.display());
        assert_eq!(comments(&cities), comments(&cities2), "{}", dir.display());
        // And written again, the same text.
        assert_eq!(Records::parse("unit", &units2).to_text(), units2);
    }
}

#[test]
fn a_map_directory_shows_its_cities_in_their_sides_colors() {
    let dir = copy("continent");
    let e = open(&dir);
    assert_eq!(e.mode(), Mode::Terrain);
    // (The renderer gives a city its side's tile: the map has them.)
    assert_eq!(city_named(&e, "Brindlewick").side, Side::Red);
    assert!(e.map().cities().iter().any(|c| c.side == Side::Grey));
    assert!(e.map().units().iter().count() > 0, "the garrisons");
}

#[test]
fn a_city_is_chosen_edited_and_the_edit_undone() {
    let dir = copy("continent");
    let mut e = open(&dir);
    push(&mut e, "mode_cities");
    assert_eq!(e.mode(), Mode::Cities);
    assert!(find(&e, forms::PANEL_ID).is_some(), "the panel over the map");
    let i = e.cities().records.iter().position(|r| r.get("name") == Some("Eskerfall")).unwrap();
    push(&mut e, &forms::city_row_id(i));
    assert_eq!(e.chosen().0, Some(i));
    assert_eq!(field(&e, 'c', "name", 0), "Eskerfall");
    // The minimap rings it.
    let ring = hexlords::screen::Scene::minimap_marks(&e).rings;
    assert_eq!(ring.first().map(|(h, _)| *h), Some(city_named(&e, "Eskerfall").pos));
    // Walls 5, then a side by its button: each kept as it is made, a step
    // each (nothing to apply).
    put(&mut e, 'c', "walls", 0, "5");
    push(&mut e, &forms::choice_id('c', "side", "purple"));
    assert_eq!(field(&e, 'c', "side", 0), "purple");
    assert_eq!(e.message(), "Changed");
    assert!(e.modified());
    assert_eq!((city_named(&e, "Eskerfall").walls, city_named(&e, "Eskerfall").side), (5, Side::Purple));
    assert_eq!(e.cities().records[i].get("walls"), Some("5"));
    // Undo: the side; again, the walls; Redo: again.
    e.undo();
    assert_eq!((city_named(&e, "Eskerfall").walls, city_named(&e, "Eskerfall").side), (5, Side::Green));
    assert_eq!(field(&e, 'c', "side", 0), "green");
    e.undo();
    assert_eq!(city_named(&e, "Eskerfall").walls, 2);
    assert_eq!(field(&e, 'c', "walls", 0), "2");
    e.redo();
    assert_eq!(city_named(&e, "Eskerfall").walls, 5);
    assert_eq!(field(&e, 'c', "walls", 0), "5");
}

/// What the game cannot read is not put into the map, nor saved; but it
/// does not vanish either: the field keeps what was typed, with why, until
/// it is mended (or undone), wherever the person goes in between.
#[test]
fn what_the_game_cannot_read_stays_in_its_field_with_why() {
    let dir = copy("continent");
    let mut e = open(&dir);
    push(&mut e, "mode_cities");
    let city = e.chosen().0.unwrap();
    put(&mut e, 'c', "side", 0, "mauve");
    leave(&mut e);
    assert!(e.message().starts_with("Not in the map: cities.txt line"), "{}", e.message());
    assert_eq!(e.cities().records[city].get("side"), Some("red"));
    assert!(!e.modified(), "the records are as they were");
    assert_eq!(field(&e, 'c', "side", 0), "mauve", "what was typed is still there");
    assert_eq!(e.drafts().len(), 1);
    assert!(e.status().contains("(changed)"), "but it is a change not saved: {}", e.status());
    // Another city, another mode, and back: still there, and why.
    push(&mut e, &forms::city_row_id(city + 1));
    push(&mut e, "mode_units");
    push(&mut e, "mode_cities");
    push(&mut e, &forms::city_row_id(city));
    assert_eq!(field(&e, 'c', "side", 0), "mauve");
    assert!(find(&e, "editor_panel").is_some());
    // Saved: the rest is, and not it (the file is one the game reads).
    put(&mut e, 'c', "walls", 0, "7");
    e.save();
    assert!(e.message().contains("Not saved: a city's edit that is not in the map"), "{}", e.message());
    let text = std::fs::read_to_string(dir.join(scenario::CITIES_FILE)).unwrap();
    assert!(!text.contains("mauve"));
    scenario::load(&dir).expect("the game reads what was saved");
    assert_eq!(field(&e, 'c', "walls", 0), "7", "the walls are in the draft too");
    // A city builds a unit there is none of: why is that.
    put(&mut e, 'c', "side", 0, "red");
    put(&mut e, 'c', "walls", 0, "");
    put(&mut e, 'c', "produce", 0, "dragons 3");
    leave(&mut e);
    assert!(e.message().contains("dragons"), "{}", e.message());
    assert_eq!(field(&e, 'c', "produce", 0), "dragons 3");
    // Undo takes the draft away first: the record as it is, in the form.
    e.undo();
    assert!(e.drafts().is_empty());
    assert!(e.message().starts_with("Undid the edit that was not in the map"), "{}", e.message());
    assert_eq!(field(&e, 'c', "side", 0), "red");
    assert_eq!(field(&e, 'c', "produce", 0), e.cities().records[city].all("produce")[0]);
    // Mended: kept, and the draft gone.
    put(&mut e, 'c', "side", 0, "mauve");
    leave(&mut e);
    put(&mut e, 'c', "side", 0, "purple");
    leave(&mut e);
    assert!(e.drafts().is_empty());
    assert_eq!(e.cities().records[city].get("side"), Some("purple"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The review, 2026-11-29: Undo took a draft back first however old it
/// was, before the strokes of the brush made since.
#[test]
fn undo_takes_back_the_newest_first_a_draft_or_a_step() {
    let dir = copy("continent");
    let mut e = open(&dir);
    push(&mut e, "mode_cities");
    put(&mut e, 'c', "side", 0, "mauve");
    leave(&mut e);
    assert_eq!(e.drafts().len(), 1);
    // Strokes of the brush, after it.
    push(&mut e, "mode_terrain");
    let hex = Hex::new(20, 20);
    let was = e.map().tile(hex).unwrap().kind;
    hexlords::script::run(&mut e, "press:terrain_m,cursor:20:20,enter,cursor:21:20,enter").unwrap();
    assert_eq!(e.map().tile(hex).unwrap().kind, hexlords::state::TileType::Mountain);
    e.undo();
    e.undo();
    assert_eq!(e.drafts().len(), 1, "the strokes went first: {}", e.message());
    assert_eq!(e.map().tile(hex).unwrap().kind, was);
    e.undo();
    assert!(e.drafts().is_empty(), "then the draft");
    assert!(e.message().starts_with("Undid the edit that was not in the map"), "{}", e.message());
    // A draft made after a step goes before it.
    hexlords::script::run(&mut e, "cursor:20:20,enter").unwrap();
    push(&mut e, "mode_cities");
    put(&mut e, 'c', "side", 0, "mauve");
    leave(&mut e);
    e.undo();
    assert!(e.drafts().is_empty());
    assert_eq!(e.map().tile(hex).unwrap().kind, hexlords::state::TileType::Mountain);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The review, 2026-11-29: a units.txt that could not be read (not UTF-8)
/// was taken for an empty one, and the next Save wrote it empty. It is not
/// edited now, and never written.
#[test]
fn a_records_file_that_cannot_be_read_is_never_written() {
    let dir = copy("continent");
    let file = dir.join(scenario::UNITS_FILE);
    let mut bytes = std::fs::read(&file).unwrap();
    bytes.extend_from_slice(b"# \xff\xfe not UTF-8\n");
    std::fs::write(&file, &bytes).unwrap();
    let cities = std::fs::read(dir.join(scenario::CITIES_FILE)).unwrap();
    let mut e = open(&dir);
    assert!(e.message().contains("units.txt") && e.message().contains("terrain alone"), "{}", e.message());
    assert!(e.units().records.is_empty() && e.cities().records.is_empty());
    // The cities' panel says why; adding a city (on a city's tile) is refused.
    hexlords::script::run(&mut e, "cursor:13:7").unwrap();
    push(&mut e, "mode_cities");
    assert!(find(&e, forms::PANEL_ID).is_some());
    push(&mut e, forms::ADD_CITY_ID);
    assert!(e.message().starts_with("Not changed: the units and cities are not edited"), "{}", e.message());
    assert!(e.cities().records.is_empty());
    // The terrain is painted; the change kept, and restored when the map
    // is opened again, as its terrain alone still.
    let keep = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("autosaves_unread_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&keep);
    e.keep_autosaves_in(keep.clone());
    push(&mut e, "mode_terrain");
    hexlords::script::run(&mut e, "press:terrain_m,cursor:20:20,enter").unwrap();
    drop(e);
    let mut e = open(&dir);
    e.keep_autosaves_in(keep.clone());
    assert!(e.message().starts_with("Restored"), "{}", e.message());
    hexlords::script::run(&mut e, "cursor:13:7").unwrap();
    push(&mut e, "mode_cities");
    push(&mut e, forms::ADD_CITY_ID);
    assert!(e.message().starts_with("Not changed: the units and cities are not edited"), "{}", e.message());
    // Saved: the terrain; the units and cities are as they were.
    e.save();
    assert!(e.message().starts_with("Saved "), "{}", e.message());
    assert_eq!(std::fs::read(&file).unwrap(), bytes, "units.txt is not written");
    assert_eq!(std::fs::read(dir.join(scenario::CITIES_FILE)).unwrap(), cities);
    let terrain = hexlords::state::Map::load(&dir.join(scenario::TERRAIN_FILE)).unwrap();
    assert_eq!(terrain.tile(Hex::new(20, 20)).unwrap().kind, hexlords::state::TileType::Mountain);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&keep);
}

#[test]
fn enter_in_a_field_keeps_it() {
    let dir = copy("continent");
    let mut e = open(&dir);
    push(&mut e, "mode_cities");
    let id = find(&e, &forms::field_id('c', "income", 0)).unwrap();
    e.screen.ui.set_focus(id);
    e.pump();
    e.screen.ui.set_text(id, "45");
    e.screen.ui.key(None, SpecialKey::Enter, Modifiers::NONE, true);
    e.screen.ui.key(None, SpecialKey::Enter, Modifiers::NONE, false);
    e.pump();
    let city = e.chosen().0.unwrap();
    assert_eq!(e.cities().records[city].get("income"), Some("45"));
    // Esc, with the map's keys: back to the terrain.
    e.screen.ui.key(None, SpecialKey::Esc, Modifiers::NONE, true);
    e.screen.ui.key(None, SpecialKey::Esc, Modifiers::NONE, false);
    e.pump();
    assert_eq!(e.mode(), Mode::Terrain);
    assert!(find(&e, forms::PANEL_ID).is_none());
}

#[test]
fn a_unit_is_edited_for_every_city_or_made_a_citys_own() {
    let dir = copy("continent");
    let mut e = open(&dir);
    push(&mut e, "mode_cities");
    let brindlewick = e.cities().records.iter().position(|r| r.get("name") == Some("Brindlewick")).unwrap();
    push(&mut e, &forms::city_row_id(brindlewick));
    // Its first line builds militia: the Unit button beside it.
    assert!(e.cities().records[brindlewick].all("produce")[0].starts_with("militia"));
    push(&mut e, &forms::city_unit_id("produce", 0));
    assert_eq!(e.chosen().1.map(|u| e.units().records[u].head.clone()), Some("militia".to_string()));
    assert_eq!(e.scope(), Scope::All);
    // For this city alone: a copy, which Brindlewick builds and keeps.
    push(&mut e, forms::SCOPE_CITY_ID);
    assert_eq!(e.scope(), Scope::City);
    put(&mut e, 'u', "strength", 0, "5");
    leave(&mut e);
    let copy = e.units().find("militia_brindlewick").expect("a kind of its own");
    assert_eq!(e.units().records[copy].get("strength"), Some("5"));
    assert_eq!(
        e.units().records[e.units().find("militia").unwrap()].get("strength"),
        Some("2"),
        "the others' as it was"
    );
    let city = &e.cities().records[brindlewick];
    assert!(city.all("produce")[0].starts_with("militia_brindlewick "), "{:?}", city.all("produce"));
    assert!(city.all("garrison").iter().any(|g| g.starts_with("militia_brindlewick")));
    assert!(
        e.cities()
            .records
            .iter()
            .filter(|c| c.head != city.head)
            .any(|c| c.all("produce").iter().any(|p| p.starts_with("militia ")))
    );
    // The map has it: Brindlewick's garrison are the city's own.
    let pos = city_named(&e, "Brindlewick").pos;
    let units = e.map().units();
    assert!(e.map().units_at(pos).iter().filter_map(|id| units.get(*id)).any(|u| u.strength == 5));
    // For every city: the price of all militia.
    let militia = e.units().find("militia").unwrap();
    push(&mut e, "mode_units");
    push(&mut e, &forms::unit_row_id(militia));
    put(&mut e, 'u', "price", 0, "4");
    leave(&mut e);
    assert_eq!(e.units().records[militia].get("price"), Some("4"));
}

#[test]
fn in_unit_mode_the_cities_that_build_it_are_listed_and_one_is_edited() {
    let dir = copy("continent");
    let mut e = open(&dir);
    push(&mut e, "mode_units");
    let wardens = e.units().find("wardens").unwrap();
    push(&mut e, &forms::unit_row_id(wardens));
    let builders = forms::builders(e.cities(), "wardens");
    assert!(!builders.is_empty());
    push(&mut e, &forms::builder_id(0));
    assert_eq!(e.chosen().0, Some(builders[0]));
    let name = e.cities().records[builders[0]].get("name").unwrap().to_string();
    assert_eq!(field(&e, 'c', "name", 0), name);
    put(&mut e, 'c', "walls", 0, "4");
    leave(&mut e);
    assert_eq!(city_named(&e, &name).walls, 4);
    assert_eq!(e.mode(), Mode::Units, "still in unit mode");
}

#[test]
fn cities_and_units_are_added_and_removed() {
    let dir = copy("continent");
    let mut e = open(&dir);
    push(&mut e, "mode_units");
    let before = e.units().records.len();
    push(&mut e, forms::ADD_UNIT_ID);
    assert_eq!(e.units().records.len(), before + 1);
    push(&mut e, forms::REMOVE_UNIT_ID);
    assert_eq!(e.units().records.len(), before);
    // One a city builds is not removed.
    push(&mut e, &forms::unit_row_id(0));
    push(&mut e, forms::REMOVE_UNIT_ID);
    assert!(e.message().starts_with("Not removed: "), "{}", e.message());
    // A city tile with no record gets one.
    push(&mut e, "mode_terrain");
    push(&mut e, "terrain_c");
    hexlords::script::run(&mut e, "cursor:30:40,enter").unwrap();
    push(&mut e, "mode_cities");
    let cities = e.cities().records.len();
    push(&mut e, forms::ADD_CITY_ID);
    assert_eq!(e.cities().records.len(), cities + 1);
    assert_eq!(e.map().city_at(Hex::new(30, 40)).map(|c| c.name.clone()).as_deref(), Some("New City 1"));
    push(&mut e, forms::REMOVE_CITY_ID);
    assert_eq!(e.cities().records.len(), cities);
}

/// The review, 2026-11-29: the comments at the top of a file with no empty
/// line before its first record went with that record when it was removed.
#[test]
fn removing_the_first_city_keeps_the_files_comments() {
    let dir = copy("continent");
    let file = dir.join(scenario::CITIES_FILE);
    let text = std::fs::read_to_string(&file).unwrap().replacen("\n\ncity 13 7\n", "\ncity 13 7\n", 1);
    std::fs::write(&file, &text).unwrap();
    let mut e = open(&dir);
    assert!(e.cities().preamble.is_empty(), "the comments are the first record's, as read");
    push(&mut e, "mode_cities");
    push(&mut e, &forms::city_row_id(0));
    push(&mut e, forms::REMOVE_CITY_ID);
    assert_eq!(e.message(), "Changed");
    assert!(e.cities().find("13 7").is_none());
    e.save();
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(saved.starts_with("# The cities of this map"), "{saved}");
    assert!(saved.contains("# Gorsehaven trains its units"), "{saved}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_records_are_saved_with_their_comments_and_read_back() {
    let dir = copy("continent");
    let mut e = open(&dir);
    push(&mut e, "mode_cities");
    put(&mut e, 'c', "income", 0, "41");
    leave(&mut e);
    e.save();
    assert!(e.message().starts_with("Saved "), "{}", e.message());
    let text = std::fs::read_to_string(dir.join(scenario::CITIES_FILE)).unwrap();
    assert!(text.starts_with("# The cities of this map"), "the comments stay");
    let whole = scenario::load(&dir).unwrap();
    assert!(whole.map.cities().iter().any(|c| c.name == "Brindlewick" && c.income == 41));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A map of thirty cities in five rows, each neutral, in a window small
/// enough that the list of them scrolls.
fn many_cities(tag: &str) -> (PathBuf, Editor) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("records_many_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut rows = vec![vec!['g'; 40]; 40];
    let mut cities = String::new();
    for i in 0..30u16 {
        let (r, c) = (4 + (i / 6) * 7, 3 + (i % 6) * 6);
        rows[usize::from(r)][usize::from(c)] = 'c';
        cities.push_str(&format!("city {r} {c}\n  name     Town {i}\n"));
    }
    let terrain: Vec<String> = rows.into_iter().map(|r| r.into_iter().collect()).collect();
    std::fs::write(dir.join("terrain.map"), format!("40\n40\n{}\n", terrain.join("\n"))).unwrap();
    std::fs::write(dir.join("units.txt"), "unit levy\n  moves    10\n  enter    grass 2, city 1\n").unwrap();
    std::fs::write(dir.join("cities.txt"), cities).unwrap();
    let map = hexlords::state::Map::load(&dir.join("terrain.map")).unwrap();
    let e = Editor::new(&assets(), Size::new(1400, 560), 96, map, Some(dir.clone())).unwrap();
    (dir, e)
}

/// The list's scroll container: the first of the rows' ancestors that can
/// scroll (the column they are in says it can, but has nowhere to go).
fn list_scroll(e: &Editor) -> turbo_ferret::WidgetId {
    let mut at = find(e, &forms::city_row_id(0)).unwrap();
    while let Some(up) = e.screen.ui.parent(at) {
        if e.screen.ui.scroll_info(up).is_some_and(|i| i.max.y > i.min.y) {
            return up;
        }
        at = up;
    }
    panic!("no list that scrolls")
}

/// Where the list of the panel is scrolled to.
fn list_scrolled(e: &Editor) -> i32 {
    e.screen.ui.scroll_info(list_scroll(e)).map_or(0, |i| i.pos.y)
}

/// True if the row is in the part of the list that shows.
fn row_shows(e: &Editor, i: usize) -> bool {
    let row = find(e, &forms::city_row_id(i)).unwrap();
    let scroll = list_scroll(e);
    let (r, s) = (e.screen.area(row), e.screen.area(scroll));
    r.y >= s.y && r.y + r.h <= s.y + s.h
}

/// The owner, 2026-11-26: "clicking on a city on the minimap should
/// highlight it in the city edit view ... being able to click the minimap to
/// jump to a city in the list will be a huge usability improvement".
#[test]
fn a_city_clicked_on_the_minimap_is_chosen_and_shown_in_the_list() {
    let (dir, mut e) = many_cities("minimap");
    push(&mut e, "mode_cities");
    assert!(!row_shows(&e, 29), "the list scrolls: its last is out of view");
    // Town 29, at (32, 33).
    hexlords::script::run(&mut e, "minimap:32:33").unwrap();
    let chosen = e.chosen().0.unwrap();
    assert_eq!(e.cities().records[chosen].get("name"), Some("Town 29"));
    assert_eq!(field(&e, 'c', "name", 0), "Town 29");
    assert!(row_shows(&e, chosen), "its row in view");
    // A click near one (a pixel of the minimap is a few hexes): that one.
    hexlords::script::run(&mut e, "minimap:5:4").unwrap();
    assert_eq!(e.cities().records[e.chosen().0.unwrap()].get("name"), Some("Town 0"));
    // In terrain mode the minimap only moves the view.
    push(&mut e, "mode_terrain");
    hexlords::script::run(&mut e, "minimap:32:33").unwrap();
    assert_eq!(e.cities().records[e.chosen().0.unwrap()].get("name"), Some("Town 0"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The owner, 2026-11-26: "the city list often scrolls back to the top even
/// when a lower city is selected". Choosing one, or applying an edit, leaves
/// the list where it was.
#[test]
fn the_list_stays_where_it_was_scrolled_to() {
    let (dir, mut e) = many_cities("scroll");
    push(&mut e, "mode_cities");
    // Town 25, at the list's bottom: scrolled to.
    push(&mut e, &forms::city_row_id(25));
    let at = list_scrolled(&e);
    assert!(at > 0, "scrolled down to it");
    assert!(row_shows(&e, 25));
    // Its taxes, applied: the list has not moved.
    put(&mut e, 'c', "income", 0, "20");
    leave(&mut e);
    assert_eq!(e.cities().records[25].get("income"), Some("20"));
    assert_eq!(list_scrolled(&e), at, "the list where it was");
    // Another near it: still there.
    push(&mut e, &forms::city_row_id(24));
    assert_eq!(e.chosen().0, Some(24));
    assert_eq!(list_scrolled(&e), at);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The owner's word, 2026-11-26: "It needs the ability to move a city".
/// Move the city: the panel makes way, and a click on the map (or Enter at
/// the cursor) says where to. The old hex is land again, the new one a city
/// with all the city had; one step, which Undo takes back.
#[test]
fn a_city_is_moved_with_all_it_has_and_the_move_undone() {
    let dir = copy("continent");
    let mut e = open(&dir);
    push(&mut e, "mode_cities");
    let i = e.cities().records.iter().position(|r| r.get("name") == Some("Brindlewick")).unwrap();
    push(&mut e, &forms::city_row_id(i));
    let (from, to) = (Hex::new(13, 7), Hex::new(14, 9));
    let was = e.map().tile(to).unwrap().kind;
    let garrison = e.map().units_at(from).len();
    assert!(garrison > 0);
    push(&mut e, forms::MOVE_CITY_ID);
    assert!(find(&e, forms::PANEL_ID).is_none(), "the panel makes way");
    assert!(e.message().starts_with("Click the hex Brindlewick goes to"), "{}", e.message());
    // Into the water: no.
    hexlords::script::run(&mut e, "cursor:13:9,enter").unwrap();
    assert!(e.message().starts_with("Not moved: "), "{}", e.message());
    assert!(find(&e, forms::PANEL_ID).is_some(), "the panel is back");
    // Esc: it stays.
    push(&mut e, forms::MOVE_CITY_ID);
    e.screen.ui.key(None, SpecialKey::Esc, Modifiers::NONE, true);
    e.screen.ui.key(None, SpecialKey::Esc, Modifiers::NONE, false);
    e.pump();
    assert_eq!(e.cities().records[i].head, "13 7");
    assert_eq!(e.mode(), Mode::Cities);
    // To (14, 9), at the cursor.
    push(&mut e, forms::MOVE_CITY_ID);
    hexlords::script::run(&mut e, "cursor:14:9,enter").unwrap();
    assert!(e.message().starts_with("Brindlewick moved to row 14, column 9"), "{}", e.message());
    assert_eq!(e.cities().records[i].head, "14 9");
    let tile = |e: &Editor, h: Hex| e.map().tile(h).unwrap().kind;
    assert_eq!(tile(&e, to), hexlords::state::TileType::City);
    assert_ne!(tile(&e, from), hexlords::state::TileType::City, "its old hex is land");
    assert_eq!(city_named(&e, "Brindlewick").pos, to);
    assert_eq!(e.map().units_at(to).len(), garrison, "with its garrison");
    assert!(e.modified());
    // Undo: back, tiles and all, in one step.
    e.undo();
    assert_eq!(e.cities().records[i].head, "13 7");
    assert_eq!((tile(&e, from), tile(&e, to)), (hexlords::state::TileType::City, was));
    assert_eq!(city_named(&e, "Brindlewick").pos, from);
    e.redo();
    assert_eq!(city_named(&e, "Brindlewick").pos, to);
    // Onto another city: no.
    let other = city_named(&e, "Fenwyke").pos;
    push(&mut e, forms::MOVE_CITY_ID);
    hexlords::script::run(&mut e, &format!("cursor:{}:{},enter", other.row, other.col)).unwrap();
    assert!(e.message().starts_with("Not moved: another city"), "{}", e.message());
    // Saved and read back by the game.
    e.save();
    let whole = scenario::load(&dir).unwrap();
    assert_eq!(whole.map.cities().iter().find(|c| c.name == "Brindlewick").map(|c| c.pos), Some(to));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The review, 2026-11-29: a city's draft (an edit the game could not
/// read) stayed on the hex the city was moved from, and was shown for the
/// next city put there. It goes with the city, there and back.
#[test]
fn a_moved_citys_draft_goes_with_it() {
    let dir = copy("continent");
    let mut e = open(&dir);
    push(&mut e, "mode_cities");
    let i = e.cities().records.iter().position(|r| r.get("name") == Some("Brindlewick")).unwrap();
    push(&mut e, &forms::city_row_id(i));
    put(&mut e, 'c', "side", 0, "mauve");
    leave(&mut e);
    assert_eq!(e.drafts().len(), 1);
    push(&mut e, forms::MOVE_CITY_ID);
    hexlords::script::run(&mut e, "cursor:14:9,enter").unwrap();
    assert_eq!(e.cities().records[i].head, "14 9");
    assert_eq!(e.drafts().iter().map(|(head, _)| head.as_str()).collect::<Vec<_>>(), ["14 9"]);
    assert_eq!(field(&e, 'c', "side", 0), "mauve", "shown for the city it is of");
    // A city put on the old hex has none of it.
    push(&mut e, "mode_terrain");
    hexlords::script::run(&mut e, "press:terrain_c,cursor:13:7,enter").unwrap();
    push(&mut e, "mode_cities");
    push(&mut e, forms::ADD_CITY_ID);
    assert_eq!(e.cities().records[e.chosen().0.unwrap()].head, "13 7");
    assert_ne!(field(&e, 'c', "side", 0), "mauve");
    // The new city, its tile and the move undone: the draft is back where
    // the city is.
    e.undo();
    e.undo();
    e.undo();
    assert_eq!(e.cities().records[i].head, "13 7", "{}", e.message());
    assert_eq!(e.drafts().iter().map(|(head, _)| head.as_str()).collect::<Vec<_>>(), ["13 7"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The owner's word, 2026-11-26: "When adding a new unit need to be able to
/// set the id name." A kind's id is a field of its own: changed, the kind
/// is renamed, and so is it in every city that builds or keeps it.
#[test]
fn a_kinds_id_is_set_and_renamed_everywhere() {
    let dir = copy("continent");
    let mut e = open(&dir);
    push(&mut e, "mode_units");
    let militia = e.units().find("militia").unwrap();
    push(&mut e, &forms::unit_row_id(militia));
    assert_eq!(field(&e, 'u', "id", 0), "militia");
    // Not an id; one there is.
    put(&mut e, 'u', "id", 0, "Town Guard");
    leave(&mut e);
    assert!(e.message().starts_with("Not in the map: \"Town Guard\" is not an id"), "{}", e.message());
    put(&mut e, 'u', "id", 0, "archers");
    leave(&mut e);
    assert!(e.message().contains("there is a kind archers already"), "{}", e.message());
    // A new one: renamed, and every city with it.
    let users = forms::users(e.cities(), "militia");
    put(&mut e, 'u', "id", 0, "town_guard");
    leave(&mut e);
    assert_eq!(e.message(), "Changed");
    assert!(e.units().find("militia").is_none());
    assert_eq!(forms::users(e.cities(), "town_guard"), users);
    assert_eq!(forms::users(e.cities(), "militia"), 0);
    // A kind added is given its id the same way.
    push(&mut e, forms::ADD_UNIT_ID);
    put(&mut e, 'u', "id", 0, "pikes");
    leave(&mut e);
    assert!(e.units().find("pikes").is_some() && e.units().find("newunit1").is_none());
    // And a city's own copy may be named.
    push(&mut e, "mode_cities");
    push(&mut e, &forms::city_unit_id("produce", 0));
    push(&mut e, forms::SCOPE_CITY_ID);
    put(&mut e, 'u', "id", 0, "red_guard");
    leave(&mut e);
    assert!(e.units().find("red_guard").is_some(), "{}", e.message());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The owner's word, 2026-11-26: "It is very easy to accidentally not save
/// mapeditor changes, should save as we go ... in a temp dir until the main
/// save button is pressed." Every change is kept in an autosave directory;
/// the map opened again has them back; Open again, the file as it was;
/// Save, and the autosave is gone.
#[test]
fn the_changes_not_saved_are_kept_as_they_are_made() {
    let dir = copy("continent");
    let keep = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("autosaves_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&keep);
    let mut e = open(&dir);
    e.keep_autosaves_in(keep.clone());
    let auto = e.autosave_dir().unwrap();
    assert!(!auto.exists(), "nothing changed, nothing kept");
    // A city's walls, changed, not saved: kept, the files as they were.
    push(&mut e, "mode_cities");
    put(&mut e, 'c', "walls", 0, "6");
    leave(&mut e);
    let kept = std::fs::read_to_string(auto.join(scenario::CITIES_FILE)).unwrap();
    assert!(kept.contains("  walls    6"), "kept");
    assert!(
        !std::fs::read_to_string(dir.join(scenario::CITIES_FILE))
            .unwrap()
            .contains("walls    6\n  income   40\n  produce  militia")
    );
    let file_cities = std::fs::read_to_string(dir.join(scenario::CITIES_FILE)).unwrap();
    // The editor closed without saving, and opened again: they are back.
    drop(e);
    let mut e = open(&dir);
    e.keep_autosaves_in(keep.clone());
    assert!(e.modified());
    assert!(e.message().starts_with("Restored the changes not saved"), "{}", e.message());
    assert_eq!(city_named(&e, "Brindlewick").walls, 6);
    // Open again: the file as it was, and the changes gone.
    e.open();
    e.open();
    assert!(e.message().contains("the changes not saved are gone"), "{}", e.message());
    assert_eq!(city_named(&e, "Brindlewick").walls, 2);
    assert!(!auto.exists());
    // A stroke of the brush is kept too; and Save takes the autosave away.
    hexlords::script::run(&mut e, "press:terrain_m,cursor:20:20,enter").unwrap();
    assert!(auto.join(scenario::TERRAIN_FILE).is_file());
    e.save();
    assert!(!auto.exists(), "saved: nothing to keep");
    assert_eq!(std::fs::read_to_string(dir.join(scenario::CITIES_FILE)).unwrap(), file_cities);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&keep);
}

/// The review, 2026-11-29: Save As named the map anew before its autosave
/// was let go, so the new name's went and the old one's stayed; the old map
/// opened again had the changes that were saved elsewhere.
#[test]
fn saved_under_another_name_the_old_names_autosave_goes() {
    let (dir, elsewhere) = (copy("continent"), copy("continent"));
    let _ = std::fs::remove_dir_all(&elsewhere);
    let keep = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("autosaves_as_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&keep);
    let mut e = open(&dir);
    e.keep_autosaves_in(keep.clone());
    let auto = e.autosave_dir().unwrap();
    hexlords::script::run(&mut e, "press:terrain_m,cursor:20:20,enter").unwrap();
    assert!(auto.is_dir(), "the change is kept");
    let field = find(&e, "file_name").unwrap();
    e.screen.ui.set_text(field, &elsewhere.display().to_string());
    e.save();
    assert!(e.message().starts_with("Saved "), "{}", e.message());
    assert!(!auto.exists(), "the old name's autosave is gone");
    // The old map, opened again: as it is on the disk.
    let mut e = open(&dir);
    e.keep_autosaves_in(keep.clone());
    assert!(!e.modified() && !e.message().starts_with("Restored"), "{}", e.message());
    for d in [&dir, &elsewhere, &keep] {
        let _ = std::fs::remove_dir_all(d);
    }
}

/// The review, 2026-11-29: a city's hex painted over (which the editor lets
/// be between steps) was kept so in the autosave, and the restore, which
/// asked the game to read it, refused it every time: the work was lost.
/// And Save wrote a map the game could not read over a good one.
#[test]
fn a_map_whose_cities_do_not_fit_is_restored_and_not_saved_over_a_good_one() {
    let dir = copy("continent");
    let keep = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("autosaves_unfit_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&keep);
    let terrain = std::fs::read_to_string(dir.join(scenario::TERRAIN_FILE)).unwrap();
    let mut e = open(&dir);
    e.keep_autosaves_in(keep.clone());
    let brindlewick = Hex::new(13, 7);
    hexlords::script::run(&mut e, "press:terrain_m,cursor:20:20,enter,press:terrain_g,cursor:13:7,enter").unwrap();
    assert!(e.message().starts_with("The cities do not fit the terrain now"), "{}", e.message());
    // Save: refused, the files as they were.
    e.save();
    assert!(e.message().starts_with("Not saved: the game could not read the map as it is"), "{}", e.message());
    assert_eq!(std::fs::read_to_string(dir.join(scenario::TERRAIN_FILE)).unwrap(), terrain);
    scenario::load(&dir).expect("the map on the disk is still one the game reads");
    assert!(e.modified());
    // Closed, and opened again: the work is back, and why it does not fit.
    drop(e);
    let mut e = open(&dir);
    e.keep_autosaves_in(keep.clone());
    assert!(e.message().starts_with("Restored the changes not saved"), "{}", e.message());
    assert!(e.message().contains("The cities do not fit the terrain"), "{}", e.message());
    assert!(e.modified());
    let kind = |e: &Editor, h: Hex| e.map().tile(h).unwrap().kind;
    assert_eq!(kind(&e, brindlewick), hexlords::state::TileType::Grass);
    assert_eq!(kind(&e, Hex::new(20, 20)), hexlords::state::TileType::Mountain);
    assert!(e.cities().find("13 7").is_some(), "the records as they were");
    // Mended: saved.
    hexlords::script::run(&mut e, "press:terrain_c,cursor:13:7,enter").unwrap();
    e.save();
    assert!(e.message().starts_with("Saved "), "{}", e.message());
    let whole = scenario::load(&dir).unwrap();
    assert_eq!(whole.map.tile(Hex::new(20, 20)).unwrap().kind, hexlords::state::TileType::Mountain);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&keep);
}

/// The review, 2026-11-29: an autosave said nothing of the files it was
/// made to, and restoring it wrote over what was done to them by hand
/// since. It is not restored over files that changed; it is set aside, and
/// the person told where.
#[test]
fn changes_kept_are_not_restored_over_files_changed_since() {
    let dir = copy("continent");
    let keep = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("autosaves_based_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&keep);
    let mut e = open(&dir);
    e.keep_autosaves_in(keep.clone());
    let auto = e.autosave_dir().unwrap();
    push(&mut e, "mode_cities");
    put(&mut e, 'c', "walls", 0, "6");
    leave(&mut e);
    assert!(auto.join(mapeditor::editor::BASED_ON).is_file());
    drop(e);
    // The cities, changed by hand.
    let file = dir.join(scenario::CITIES_FILE);
    let by_hand = std::fs::read_to_string(&file).unwrap() + "# Changed by hand.\n";
    std::fs::write(&file, &by_hand).unwrap();
    let mut e = open(&dir);
    e.keep_autosaves_in(keep.clone());
    assert!(e.message().starts_with("Not restored: "), "{}", e.message());
    assert!(!e.modified());
    assert_eq!(city_named(&e, "Brindlewick").walls, 2, "the files as they are");
    assert!(e.cities().to_text().ends_with("# Changed by hand.\n"));
    // The changes kept, where it says.
    let aside = auto.with_file_name(format!("{}-not-restored-1", auto.file_name().unwrap().to_string_lossy()));
    assert!(e.message().ends_with(&aside.display().to_string()), "{}", e.message());
    assert!(std::fs::read_to_string(aside.join(scenario::CITIES_FILE)).unwrap().contains("  walls    6"));
    assert!(!auto.exists());
    // A change now is kept as before, and restored over the files it was
    // made to.
    hexlords::script::run(&mut e, "press:terrain_m,cursor:20:20,enter").unwrap();
    drop(e);
    let mut e = open(&dir);
    e.keep_autosaves_in(keep.clone());
    assert!(e.message().starts_with("Restored"), "{}", e.message());
    assert_eq!(e.map().tile(Hex::new(20, 20)).unwrap().kind, hexlords::state::TileType::Mountain);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&keep);
}

#[test]
fn a_city_is_made_a_sides_capital_and_saved() {
    let dir = copy("continent");
    let mut e = open(&dir);
    push(&mut e, "mode_cities");
    let i = e.cities().records.iter().position(|r| r.get("name") == Some("Eskerfall")).unwrap();
    push(&mut e, &forms::city_row_id(i));
    push(&mut e, &forms::choice_id('c', "capital", "purple"));
    assert_eq!(field(&e, 'c', "capital", 0), "purple");
    leave(&mut e);
    assert_eq!(e.message(), "Changed");
    assert_eq!(city_named(&e, "Eskerfall").capital, Some(Side::Purple));
    e.save();
    let whole = scenario::load(&dir).unwrap();
    assert!(whole.map.cities().iter().any(|c| c.name == "Eskerfall" && c.capital == Some(Side::Purple)));
    // An empty field takes it away.
    put(&mut e, 'c', "capital", 0, "");
    leave(&mut e);
    assert_eq!(city_named(&e, "Eskerfall").capital, None);
    assert_eq!(e.cities().records[i].get("capital"), None);
    let _ = std::fs::remove_dir_all(&dir);
}

// The owner's word, 2026-11-28: "changing city and units is still easy to
// lose changes. Keep track of these changes even when changing to other
// screens and save them all on save ... Undo should work on these and the
// 'apply' buttons should not be needed anymore." Each way an edit was lost
// (typed, and then gone with the panel built again before Apply), driven as
// the window drives the editor: the scene pumped after every event.

/// A click on a widget as the window gives it: a pump after the press and
/// after the release.
fn click(e: &mut Editor, name: &str) {
    let id = find(e, name).unwrap_or_else(|| panic!("no widget {name}"));
    e.screen.ui.scroll_into_view_recursive(id);
    e.screen.settle();
    let r = e.screen.area(id);
    let p = Point::new(r.x + r.w / 2, r.y + r.h / 2);
    e.screen.ui.pointer_move(p, Modifiers::NONE);
    e.pump();
    e.screen.ui.pointer_down(p, 1, Modifiers::NONE);
    e.pump();
    e.screen.ui.pointer_up(p, Modifiers::NONE);
    e.pump();
}

fn key(e: &mut Editor, ch: Option<char>, special: SpecialKey, mods: Modifiers) {
    e.screen.ui.key(ch, special, mods, true);
    e.pump();
    e.screen.ui.key(ch, special, mods, false);
    e.pump();
}

/// Click a field of a form, and type `text` in place of what it said, key
/// by key.
fn type_in(e: &mut Editor, form: char, key_name: &str, line: usize, text: &str) {
    click(e, &forms::field_id(form, key_name, line));
    let field = find(e, &forms::field_id(form, key_name, line)).unwrap();
    assert_eq!(e.screen.ui.focused(), Some(field), "the field has the keyboard");
    e.screen.ui.shortcut(TbId::new("selectall"), Modifiers::NONE);
    for ch in text.chars() {
        key(e, Some(ch), SpecialKey::None, Modifiers::NONE);
    }
    assert_eq!(field_text(e, form, key_name, line), text);
}

fn field_text(e: &Editor, form: char, key_name: &str, line: usize) -> String {
    field(e, form, key_name, line)
}

fn chosen_city(e: &Editor) -> &mapeditor::records::Record {
    &e.cities().records[e.chosen().0.unwrap()]
}

#[test]
fn an_edit_is_kept_when_another_city_is_chosen() {
    let dir = copy("continent");
    let mut e = open(&dir);
    click(&mut e, "mode_cities");
    let first = e.chosen().0.unwrap();
    type_in(&mut e, 'c', "walls", 0, "6");
    // Still in the field, not in the map yet.
    assert_eq!(chosen_city(&e).get("walls"), Some("2"));
    click(&mut e, &forms::city_row_id(first + 1));
    assert_eq!(e.chosen().0, Some(first + 1), "the click was not lost either");
    assert_eq!(e.cities().records[first].get("walls"), Some("6"));
    assert!(e.modified());
    // And back: the form shows it.
    click(&mut e, &forms::city_row_id(first));
    assert_eq!(field_text(&e, 'c', "walls", 0), "6");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_edit_is_kept_when_the_mode_changes_or_the_panel_closes() {
    let dir = copy("continent");
    let mut e = open(&dir);
    click(&mut e, "mode_cities");
    let city = e.chosen().0.unwrap();
    type_in(&mut e, 'c', "income", 0, "33");
    click(&mut e, "mode_units");
    assert_eq!(e.cities().records[city].get("income"), Some("33"));
    // A unit's, and the panel closed with its button.
    let unit = e.chosen().1.unwrap();
    type_in(&mut e, 'u', "moves", 0, "13");
    click(&mut e, forms::CLOSE_PANEL_ID);
    assert_eq!(e.mode(), Mode::Terrain);
    assert_eq!(e.units().records[unit].get("moves"), Some("13"));
    // Or with Esc from the field (the keyboard back to the map), then Esc.
    click(&mut e, "mode_units");
    type_in(&mut e, 'u', "upkeep", 0, "3");
    key(&mut e, None, SpecialKey::Esc, Modifiers::NONE);
    assert_eq!(e.units().records[unit].get("upkeep"), Some("3"));
    key(&mut e, None, SpecialKey::Esc, Modifiers::NONE);
    assert_eq!(e.mode(), Mode::Terrain);
    // Or with the Terrain button of the sidebar.
    click(&mut e, "mode_units");
    type_in(&mut e, 'u', "price", 0, "9");
    click(&mut e, "mode_terrain");
    assert_eq!(e.units().records[unit].get("price"), Some("9"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Tab (or a click) to the next field: the one left is kept, a step of its
/// own, and the keyboard is where it went; Undo and Redo put back the record
/// and what the form shows.
#[test]
fn each_field_left_is_kept_as_a_step_of_its_own() {
    let dir = copy("continent");
    let mut e = open(&dir);
    click(&mut e, "mode_cities");
    let city = e.chosen().0.unwrap();
    type_in(&mut e, 'c', "walls", 0, "4");
    key(&mut e, None, SpecialKey::Tab, Modifiers::NONE);
    assert_eq!(e.cities().records[city].get("walls"), Some("4"));
    let income = find(&e, &forms::field_id('c', "income", 0)).unwrap();
    assert_eq!(e.screen.ui.focused(), Some(income), "the keyboard went on to the next field");
    // Typed there, it goes on at the end of what it says.
    key(&mut e, Some('5'), SpecialKey::None, Modifiers::NONE);
    assert_eq!(field_text(&e, 'c', "income", 0), "405");
    click(&mut e, &forms::field_id('c', "name", 0));
    assert_eq!(e.cities().records[city].get("income"), Some("405"));
    // A new line of what it builds.
    let lines = e.cities().records[city].all("produce").len();
    type_in(&mut e, 'c', "produce", lines, "highlanders 2");
    click(&mut e, &forms::field_id('c', "name", 0));
    assert_eq!(e.cities().records[city].all("produce").len(), lines + 1, "{} {:?}", e.message(), e.drafts());
    assert!(find(&e, &forms::field_id('c', "produce", lines + 1)).is_some(), "an empty line again, for one more");
    // Back, a field at a time.
    e.undo();
    assert_eq!(e.cities().records[city].all("produce").len(), lines);
    e.undo();
    assert_eq!(e.cities().records[city].get("income"), Some("40"));
    assert_eq!(field_text(&e, 'c', "income", 0), "40");
    assert_eq!(field_text(&e, 'c', "walls", 0), "4");
    e.undo();
    assert_eq!(field_text(&e, 'c', "walls", 0), "2");
    assert_eq!(e.cities().records[city].get("walls"), Some("2"));
    e.redo();
    assert_eq!(field_text(&e, 'c', "walls", 0), "4");
    assert_eq!(e.cities().records[city].get("walls"), Some("4"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Undo with an edit still in its field: the edit is what is undone.
#[test]
fn undo_with_an_edit_in_its_field_takes_that_edit_back() {
    let dir = copy("continent");
    let mut e = open(&dir);
    click(&mut e, "mode_cities");
    type_in(&mut e, 'c', "walls", 0, "8");
    click(&mut e, "undo");
    assert_eq!(field_text(&e, 'c', "walls", 0), "2");
    assert_eq!(chosen_city(&e).get("walls"), Some("2"));
    click(&mut e, "redo");
    assert_eq!(field_text(&e, 'c', "walls", 0), "8");
    assert_eq!(chosen_city(&e).get("walls"), Some("8"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Save, with the keyboard still in the field: what it says is saved.
#[test]
fn save_writes_what_the_fields_say() {
    let dir = copy("continent");
    let mut e = open(&dir);
    click(&mut e, "mode_cities");
    let name = chosen_city(&e).get("name").unwrap().to_string();
    type_in(&mut e, 'c', "income", 0, "47");
    key(&mut e, Some('s'), SpecialKey::None, Modifiers::CTRL);
    assert!(e.message().starts_with("Saved "), "{}", e.message());
    let whole = scenario::load(&dir).unwrap();
    assert!(whole.map.cities().iter().any(|c| c.name == name && c.income == 47));
    assert!(!e.modified());
    // The keyboard is still in the field.
    let income = find(&e, &forms::field_id('c', "income", 0)).unwrap();
    assert_eq!(e.screen.ui.focused(), Some(income));
    // And with the Save button.
    type_in(&mut e, 'c', "walls", 0, "3");
    click(&mut e, "save");
    let whole = scenario::load(&dir).unwrap();
    assert!(whole.map.cities().iter().any(|c| c.name == name && c.walls == 3));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Closing the window with an edit in a field: it is a change not saved,
/// so it asks first, and it is kept with the others not saved.
#[test]
fn quitting_with_an_edit_in_a_field_asks_and_keeps_it() {
    let dir = copy("continent");
    let keep = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("autosaves_quit_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&keep);
    let mut e = open(&dir);
    e.keep_autosaves_in(keep.clone());
    click(&mut e, "mode_cities");
    type_in(&mut e, 'c', "walls", 0, "9");
    assert!(!hexlords::screen::Scene::confirm_quit(&mut e), "asked first");
    let auto = e.autosave_dir().unwrap();
    let kept = std::fs::read_to_string(auto.join(scenario::CITIES_FILE)).unwrap();
    assert!(kept.contains("  walls    9"), "kept");
    drop(e);
    let mut e = open(&dir);
    e.keep_autosaves_in(keep.clone());
    assert!(e.cities().records.iter().any(|c| c.get("walls") == Some("9")));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&keep);
}

/// The window resized with an edit in a field (the panel is built again).
#[test]
fn a_resize_keeps_an_edit() {
    let dir = copy("continent");
    let mut e = open(&dir);
    click(&mut e, "mode_cities");
    type_in(&mut e, 'c', "walls", 0, "5");
    e.resize(Size::new(1500, 950));
    assert_eq!(chosen_city(&e).get("walls"), Some("5"));
    assert_eq!(field_text(&e, 'c', "walls", 0), "5");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The buttons that put a word or a picture in a field: kept at once.
#[test]
fn a_word_or_a_picture_chosen_is_kept_at_once() {
    let dir = copy("continent");
    let mut e = open(&dir);
    click(&mut e, "mode_cities");
    click(&mut e, &forms::choice_id('c', "trains", "elite"));
    assert_eq!(chosen_city(&e).get("trains"), Some("elite"));
    click(&mut e, "mode_units");
    let unit = e.chosen().1.unwrap();
    click(&mut e, &forms::picture_id(0));
    let picture = field_text(&e, 'u', "image", 0);
    assert!(picture.starts_with("units/"), "{picture}");
    assert_eq!(e.units().records[unit].get("image"), Some(picture.as_str()));
    // A unit's edit is kept when another unit is chosen.
    type_in(&mut e, 'u', "strength", 0, "7");
    click(&mut e, &forms::unit_row_id(unit + 1));
    assert_eq!(e.units().records[unit].get("strength"), Some("7"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A city being moved is let go when what it was chosen in goes: the mode,
/// the records (an undo), the map. It was not: the next click on the map, in
/// the terrain mode, moved the city; and once an undo had taken the city
/// away, it was a panic.
#[test]
fn a_city_being_moved_is_let_go_when_the_mode_or_the_records_change() {
    let dir = copy("continent");
    let mut e = open(&dir);
    push(&mut e, "mode_cities");
    let i = e.cities().records.iter().position(|r| r.get("name") == Some("Brindlewick")).unwrap();
    push(&mut e, &forms::city_row_id(i));
    // Another mode: a click on the map is the terrain's.
    push(&mut e, forms::MOVE_CITY_ID);
    push(&mut e, "mode_terrain");
    hexlords::script::run(&mut e, "cursor:14:9,enter").unwrap();
    assert_eq!(e.cities().records[i].head, "13 7", "it stays: {}", e.message());
    assert_eq!(e.mode(), Mode::Terrain);
    // A city added, being moved, and the adding undone.
    hexlords::script::run(&mut e, "press:terrain_c,cursor:30:30,enter").unwrap();
    push(&mut e, "mode_cities");
    e.add_city();
    let added = e.cities().records.len() - 1;
    assert_eq!(e.chosen().0, Some(added), "{}", e.message());
    push(&mut e, forms::MOVE_CITY_ID);
    e.undo();
    assert_eq!(e.cities().records.len(), added);
    hexlords::script::run(&mut e, "cursor:32:30,enter").unwrap();
    assert!(e.cities().find("32 30").is_none(), "nothing moved there");
    // Another map: a city of the one before is not moved on it.
    push(&mut e, &forms::city_row_id(i));
    push(&mut e, forms::MOVE_CITY_ID);
    e.open();
    e.open();
    hexlords::script::run(&mut e, "cursor:14:9,enter").unwrap();
    assert_eq!(e.cities().records[i].head, "13 7", "{}", e.message());
    let _ = std::fs::remove_dir_all(&dir);
}
