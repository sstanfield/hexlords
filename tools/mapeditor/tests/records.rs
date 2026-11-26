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
    // Walls 5, a side by its button, and Apply.
    put(&mut e, 'c', "walls", 0, "5");
    push(&mut e, &forms::choice_id('c', "side", "purple"));
    assert_eq!(field(&e, 'c', "side", 0), "purple");
    push(&mut e, forms::APPLY_CITY_ID);
    assert_eq!(e.message(), "Changed");
    assert!(e.modified());
    assert_eq!((city_named(&e, "Eskerfall").walls, city_named(&e, "Eskerfall").side), (5, Side::Purple));
    assert_eq!(e.cities().records[i].get("walls"), Some("5"));
    // Undo: as it was; Redo: again.
    e.undo();
    assert_eq!(city_named(&e, "Eskerfall").walls, 2);
    assert_eq!(field(&e, 'c', "walls", 0), "2");
    e.redo();
    assert_eq!(city_named(&e, "Eskerfall").walls, 5);
}

#[test]
fn what_the_game_cannot_read_is_not_kept() {
    let dir = copy("continent");
    let mut e = open(&dir);
    push(&mut e, "mode_cities");
    put(&mut e, 'c', "side", 0, "mauve");
    push(&mut e, forms::APPLY_CITY_ID);
    assert!(e.message().starts_with("Not changed: cities.txt line"), "{}", e.message());
    assert_eq!(e.cities().records[e.chosen().0.unwrap()].get("side"), Some("red"));
    assert!(!e.modified());
    // A city builds a unit there is none of.
    put(&mut e, 'c', "produce", 0, "dragons 3");
    push(&mut e, forms::APPLY_CITY_ID);
    assert!(e.message().contains("dragons"), "{}", e.message());
}

#[test]
fn enter_in_a_field_applies_it() {
    let dir = copy("continent");
    let mut e = open(&dir);
    push(&mut e, "mode_cities");
    let id = find(&e, &forms::field_id('c', "income", 0)).unwrap();
    e.screen.ui.set_focus(id);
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
    push(&mut e, forms::APPLY_UNIT_ID);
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
    push(&mut e, forms::APPLY_UNIT_ID);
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
    push(&mut e, forms::APPLY_CITY_ID);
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

#[test]
fn the_records_are_saved_with_their_comments_and_read_back() {
    let dir = copy("continent");
    let mut e = open(&dir);
    push(&mut e, "mode_cities");
    put(&mut e, 'c', "income", 0, "41");
    push(&mut e, forms::APPLY_CITY_ID);
    e.save();
    assert!(e.message().starts_with("Saved "), "{}", e.message());
    let text = std::fs::read_to_string(dir.join(scenario::CITIES_FILE)).unwrap();
    assert!(text.starts_with("# The cities of this map"), "the comments stay");
    let whole = scenario::load(&dir).unwrap();
    assert!(whole.map.cities().iter().any(|c| c.name == "Brindlewick" && c.income == 41));
    let _ = std::fs::remove_dir_all(&dir);
}
