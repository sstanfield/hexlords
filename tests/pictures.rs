//! A map's sets of pictures for its units (`assets/units` a file,
//! `docs/map-format.md`): the new game screen offers them when there are two
//! or more, the choice goes with the game into the window and is remembered
//! by name, and the player's own units are drawn with the set's pictures of
//! ours, the others' with those of theirs. None of it is the game's: the
//! rules never see it. No window and no GPU.

use crate::common;

use std::path::{Path, PathBuf};

use hexlords::game::Game;
use hexlords::new_game::{START_ID, map_id, map_name, pictures_id};
use hexlords::options_window::Options;
use hexlords::render::PictureSet;
use hexlords::screen::Scene;
use hexlords::session::Session;
use hexlords::setup::Setup;
use hexlords::shell::Shell;
use hexlords::state::Side;
use turbo_ferret::widgets::ImageWidget;
use turbo_ferret::{ImageHandle, Point, Size, TbId};

/// 20 x 20 grass with a red city and a blue one; red's militia at (10, 9)
/// beside blue's at (10, 10).
const TERRAIN_ROWS: usize = 20;
const UNITS: &str =
    "unit militia\nname Militia\nimage units/militia.png\nstrength 2\nmoves 12\nenter grass 2, city 1\n";
const CITIES: &str = "city 2 2\nname Redhold\nside red\ngarrison militia\n\
                      city 17 17\nname Bluemoor\nside blue\ngarrison militia\n";

fn terrain() -> String {
    let mut rows = vec!["g".repeat(20); TERRAIN_ROWS];
    rows[2] = format!("{}c{}", "g".repeat(2), "g".repeat(17));
    rows[17] = format!("{}c{}", "g".repeat(17), "g".repeat(2));
    format!("20\n20\n{}\n", rows.join("\n"))
}

/// A fresh directory for a test.
fn fresh(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hexlords-pictures-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A map directory at `dir`: its terrain, units, cities, and in its assets
/// `units` as `sets` says (`None`: a directory of pictures) with the
/// directories `signs/`, `nato/ours/` and `nato/theirs/`, each with the
/// militia's picture.
fn map_at(dir: &Path, sets: Option<&str>) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("terrain.map"), terrain()).unwrap();
    std::fs::write(dir.join("units.txt"), UNITS).unwrap();
    std::fs::write(dir.join("cities.txt"), CITIES).unwrap();
    let assets = dir.join("assets");
    let militia = common::assets().join("units/militia.png");
    for sub in ["signs", "nato/ours", "nato/theirs", "units"] {
        std::fs::create_dir_all(assets.join(sub)).unwrap();
        std::fs::copy(&militia, assets.join(sub).join("militia.png")).unwrap();
    }
    if let Some(sets) = sets {
        std::fs::remove_dir_all(assets.join("units")).unwrap();
        std::fs::write(assets.join("units"), sets).unwrap();
    }
}

const TWO_SETS: &str = "set Signs\n  units signs/\n\nset NATO\n  units nato/ours/\n  opunits nato/theirs/\n";

/// A copy of the game's assets in `dir`, with three maps of its own: two
/// sets of pictures, one, and a directory of them.
fn assets_with_maps(dir: &Path) -> PathBuf {
    let assets = dir.join("assets");
    copy_dir(&common::assets(), &assets);
    map_at(&assets.join("maps/sets"), Some(TWO_SETS));
    map_at(&assets.join("maps/oneset"), Some("set Only\nunits signs/\n"));
    map_at(&assets.join("maps/plain"), None);
    assets
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_dir() {
            copy_dir(&path, &to.join(entry.file_name()));
        } else {
            std::fs::copy(&path, to.join(entry.file_name())).unwrap();
        }
    }
}

fn exists(s: &dyn Scene, name: &str) -> bool {
    s.screen().ui.find(s.screen().ui.root(), TbId::new(name)).is_some()
}

/// Click the middle of a widget of whatever the shell shows.
fn push(shell: &mut Shell, name: &str) {
    let id = shell.screen().ui.find(shell.screen().ui.root(), TbId::new(name)).unwrap_or_else(|| panic!("no {name}"));
    shell.screen_mut().ui.scroll_into_view_recursive(id);
    shell.screen_mut().settle();
    let r = shell.screen().area(id);
    let p = Point::new(r.x + r.w / 2, r.y + r.h / 2);
    let ui = &mut shell.screen_mut().ui;
    ui.pointer_move(p, turbo_ferret::Modifiers::NONE);
    ui.pointer_down(p, 1, turbo_ferret::Modifiers::NONE);
    ui.pointer_up(p, turbo_ferret::Modifiers::NONE);
    shell.pump();
}

fn choose_map(shell: &mut Shell, name: &str) {
    let screen = shell.new_game_screen().unwrap();
    let i = screen.maps().iter().position(|m| map_name(m) == name).unwrap_or_else(|| panic!("no map {name}"));
    push(shell, &map_id(i));
}

fn pressed(shell: &Shell, name: &str) -> bool {
    let ui = &shell.screen().ui;
    ui.find(ui.root(), TbId::new(name)).is_some_and(|w| ui.value(w).as_int() == 1)
}

fn set_name(set: Option<&PictureSet>) -> Option<&str> {
    set.map(|s| s.name.as_str())
}

#[test]
fn the_new_game_screen_offers_a_choice_of_sets_only_when_there_is_one() {
    let dir = fresh("offer");
    let assets = assets_with_maps(&dir);
    let mut shell = Shell::new_game(&assets, Size::new(1024, 768), 96, None).unwrap();
    // The continent: its pictures are the game's, nothing to choose.
    assert!(!exists(&shell, &pictures_id(0)));
    assert_eq!(shell.new_game_screen().unwrap().pictures(), None);

    choose_map(&mut shell, "sets");
    assert!(exists(&shell, &pictures_id(0)) && exists(&shell, &pictures_id(1)) && !exists(&shell, &pictures_id(2)));
    assert!(pressed(&shell, &pictures_id(0)) && !pressed(&shell, &pictures_id(1)), "the first, at first");
    let screen = shell.new_game_screen().unwrap();
    assert_eq!(set_name(screen.pictures()), Some("Signs"));
    assert_eq!(screen.chosen_pictures(), Some("Signs"));
    // The map shown is drawn with it (the screen's, which the window draws).
    assert_eq!(set_name(screen.screen.pictures.as_ref()), Some("Signs"));
    push(&mut shell, &pictures_id(1));
    assert!(pressed(&shell, &pictures_id(1)) && !pressed(&shell, &pictures_id(0)));
    assert_eq!(set_name(shell.new_game_screen().unwrap().pictures()), Some("NATO"));

    // One set: drawn with it, not asked. A directory: as ever.
    choose_map(&mut shell, "oneset");
    assert!(!exists(&shell, &pictures_id(0)));
    let screen = shell.new_game_screen().unwrap();
    assert_eq!((set_name(screen.pictures()), screen.chosen_pictures()), (Some("Only"), None));
    choose_map(&mut shell, "plain");
    assert!(!exists(&shell, &pictures_id(0)));
    assert_eq!(shell.new_game_screen().unwrap().pictures(), None);
    // Back to the two: the one chosen there, still.
    choose_map(&mut shell, "sets");
    assert!(pressed(&shell, &pictures_id(1)));
    assert_eq!(set_name(shell.new_game_screen().unwrap().pictures()), Some("NATO"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_set_chosen_goes_with_the_game_and_is_remembered() {
    let dir = fresh("remembered");
    let assets = assets_with_maps(&dir);
    let saves = dir.join("saves");
    let mut shell = Shell::new_game(&assets, Size::new(1024, 768), 96, None).unwrap();
    shell.keep_games_in(saves.clone());
    shell.remember_pictures(hexlords::settings::pictures(&saves));
    choose_map(&mut shell, "sets");
    push(&mut shell, &pictures_id(1));
    // It is not the game's: the setup is the same whichever is chosen.
    let setup = shell.new_game_screen().unwrap().setup().clone();
    push(&mut shell, &pictures_id(0));
    assert_eq!(shell.new_game_screen().unwrap().setup(), &setup);
    push(&mut shell, &pictures_id(1));
    push(&mut shell, START_ID);
    let session = shell.session().expect("the game started");
    assert_eq!(set_name(session.pictures()), Some("NATO"));
    assert_eq!(set_name(session.screen.pictures.as_ref()), Some("NATO"), "the map is drawn with it");
    assert_eq!(shell.pictures(), Some("NATO"));
    assert_eq!(hexlords::settings::pictures(&saves).as_deref(), Some("NATO"), "kept in the settings");
    // The saved game says nothing of it.
    let kept = hexlords::save::list(&saves);
    assert_eq!(kept.len(), 1);
    let text = std::fs::read_to_string(&kept[0].0).unwrap();
    assert!(!text.contains("NATO") && !text.contains("nato"), "{text}");

    // Next time: chosen, as the window starts (`main`).
    let mut shell = Shell::new_game(&assets, Size::new(1024, 768), 96, None).unwrap();
    shell.keep_games_in(saves.clone());
    shell.remember_pictures(hexlords::settings::pictures(&saves));
    choose_map(&mut shell, "sets");
    assert!(pressed(&shell, &pictures_id(1)), "the one chosen last");
    // A map that has no set of that name: its first. And a game played on
    // from its save: the one chosen last.
    choose_map(&mut shell, "oneset");
    assert_eq!(set_name(shell.new_game_screen().unwrap().pictures()), Some("Only"));
    assert_eq!(shell.new_game_screen().unwrap().saved().len(), 1);
    push(&mut shell, &hexlords::new_game::continue_id(0));
    let session = shell.session().expect("played on");
    assert_eq!(set_name(session.pictures()), Some("NATO"));

    // Only a choice is remembered: a map with one set does not change it.
    let mut shell = Shell::new_game(&assets, Size::new(1024, 768), 96, None).unwrap();
    shell.keep_games_in(saves.clone());
    shell.remember_pictures(hexlords::settings::pictures(&saves));
    choose_map(&mut shell, "oneset");
    push(&mut shell, START_ID);
    assert_eq!(set_name(shell.session().unwrap().pictures()), Some("Only"));
    assert_eq!(hexlords::settings::pictures(&saves).as_deref(), Some("NATO"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_game_from_the_command_line_or_watched_is_drawn_with_a_set_too() {
    let dir = fresh("command-line");
    map_at(&dir.join("sets"), Some(TWO_SETS));
    // `--map`: the remembered one if the map has it, else the first.
    let (game, _) = Game::load(&dir.join("sets")).unwrap();
    let session = Session::with_game(&common::assets(), Size::new(1024, 768), 96, game.clone()).unwrap();
    let mut shell = Shell::playing(&common::assets(), session);
    shell.remember_pictures(None);
    assert_eq!(set_name(shell.session().unwrap().pictures()), Some("Signs"));
    shell.remember_pictures(Some("NATO".to_string()));
    assert_eq!(set_name(shell.session().unwrap().pictures()), Some("NATO"));
    // A game the computer plays alone: watched, every unit drawn as ours.
    let mut alone = game;
    let mut setup = Setup::solo(&alone.map, None, "passive");
    setup.seed = 3;
    alone = alone.with_setup(setup);
    let simulation = hexlords::simulation::Simulation::new(&common::assets(), Size::new(1024, 768), 96, alone).unwrap();
    let mut shell = Shell::watching(&common::assets(), simulation);
    shell.remember_pictures(Some("NATO".to_string()));
    assert_eq!(set_name(shell.simulation().unwrap().pictures()), Some("NATO"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The image an image widget shows.
fn image_of(s: &Session, id: &str) -> ImageHandle {
    let ui = &s.screen.ui;
    let widget = ui.find(ui.root(), TbId::new(id)).unwrap_or_else(|| panic!("no {id}"));
    ui.get::<ImageWidget>(widget).unwrap().image().clone()
}

/// Red (a person) attacks blue's militia from beside it, with the set
/// called `set` of the map's two: the battle's window.
fn battle_with(dir: &Path, set: &str) -> Session {
    let (mut game, _) = Game::load(&dir.join("sets")).unwrap();
    let setup = Setup::solo(&game.map, Some(Side::Red), "passive");
    game = game.with_setup(setup);
    let (from, to) = (hexlords::state::Hex::new(10, 9), hexlords::state::Hex::new(10, 10));
    for (side, hex) in [(Side::Red, from), (Side::Blue, to)] {
        let kind = game.map.units().kind_named("militia").unwrap();
        let id = game.map.new_unit_of(side, kind).unwrap();
        game.map.place_unit(id, hex).unwrap();
    }
    let mut s = Session::with_options(&common::assets(), Size::new(1024, 768), 96, game, Options::manual()).unwrap();
    let assets = s.screen.game.assets.clone();
    s.use_pictures(PictureSet::for_map(assets.as_deref(), Some(set)));
    for hex in [from, to] {
        s.screen.view.center_on(hex);
        let p = common::pixel_of(&s, hex);
        common::click(&mut s, p);
    }
    assert!(s.battle().is_some(), "the battle's window is open");
    s
}

#[test]
fn the_others_units_are_drawn_with_the_sets_pictures_of_theirs() {
    let dir = fresh("theirs");
    map_at(&dir.join("sets"), Some(TWO_SETS));
    let file = |sub: &str| dir.join("sets/assets").join(sub).join("militia.png").display().to_string();
    let s = battle_with(&dir, "NATO");
    // The attacker is red's, the player's: ours. The defender: theirs.
    let (ours, theirs) = (image_of(&s, "card_a_0_icon"), image_of(&s, "card_d_0_icon"));
    assert!(ours.name().contains(&file("nato/ours")), "{}", ours.name());
    assert!(theirs.name().contains(&file("nato/theirs")), "{}", theirs.name());
    // And the stack's boxes: red's units, ours.
    let boxes: Vec<String> = (0..9).map(|i| s.slot_image(i).name().to_string()).filter(|n| !n.is_empty()).collect();
    assert!(!boxes.is_empty() && boxes.iter().all(|n| n.contains(&file("nato/ours"))), "{boxes:?}");

    // A set with no pictures of theirs draws the others as ours.
    let s = battle_with(&dir, "Signs");
    assert!(image_of(&s, "card_d_0_icon").name().contains(&file("signs")));
    // And with no set (the map's units a directory): the map's own.
    std::fs::remove_file(dir.join("sets/assets/units")).unwrap();
    std::fs::create_dir_all(dir.join("sets/assets/units")).unwrap();
    std::fs::copy(common::assets().join("units/militia.png"), dir.join("sets/assets/units/militia.png")).unwrap();
    let s = battle_with(&dir, "NATO");
    assert_eq!(s.pictures(), None);
    assert!(image_of(&s, "card_d_0_icon").name().contains(&file("units")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_set_changes_nothing_in_the_game() {
    let dir = fresh("no-rule");
    map_at(&dir.join("sets"), Some(TWO_SETS));
    let a = battle_with(&dir, "NATO");
    let b = battle_with(&dir, "Signs");
    assert_eq!(a.screen.game.digest(), b.screen.game.digest());
    let _ = std::fs::remove_dir_all(&dir);
}
