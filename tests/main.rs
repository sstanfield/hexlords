//! The game's tests, as one program (`cargo test --test suite`; one file's,
//! `cargo test --test suite fuzz::`). Each file of `tests/` is a module of
//! it: one program links once, where a program for each file linked the
//! game's library some eighty times over, and they ran one after another;
//! here all the tests share the machine's cores. `Cargo.toml` says
//! `autotests = false`, so a new file is a test only once it is listed
//! here (`every_file_is_listed` checks).

mod common;

mod battle_order;
mod battle_place;
mod battles;
mod blows_back;
mod browser;
mod bug_hunt;
mod churn;
mod cities;
mod crossing;
mod digest;
mod fog;
mod forecast;
mod fuzz;
mod gold;
mod help;
mod hold;
mod interaction;
mod layout;
mod levels;
mod log;
mod mapgen_cities;
mod mapgen_roads;
mod mapgen_sites;
mod mapgen_target;
mod mapgen_taste;
mod mapgen_terrain;
mod mapgen_validate;
mod marauders;
mod menus;
mod minimap;
mod mixed_stacks;
mod moves_left;
mod navigation;
mod new_game;
mod orders_list;
mod overseas;
mod panels;
mod patrols;
mod pictures;
mod planner;
mod planner_review;
mod play;
mod production_window;
mod queue;
mod rally_points;
mod replay_screen;
mod replay_speed;
mod review_fifth_rules;
mod review_fourth_screen;
mod review_rounds_rules;
mod review_rounds_screen;
mod review_rules;
mod review_screen;
mod review_second;
mod review_sixth_rules;
mod review_third_rules;
mod review_third_save;
mod review_third_screen;
mod rounds;
mod rounds_screen;
mod routes;
mod save;
mod script;
mod shapes;
mod ships;
mod showing;
mod simulation;
mod stacks_and_orders;
mod standing_orders;
mod turn_flow;
mod turns;
mod turns_slider;
mod ui_scale;
mod unit_cap;
mod walls_and_disband;
mod watch;
mod way_out;
mod waypoints;
mod wounds;

/// Every file of `tests/` is a module here: with `autotests = false`, one
/// left out would never run.
#[test]
fn every_file_is_listed() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let main = std::fs::read_to_string(dir.join("main.rs")).unwrap();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let Some(name) = path.file_stem().and_then(|s| s.to_str()) else { continue };
        if path.extension().is_some_and(|e| e == "rs") && name != "main" {
            assert!(main.contains(&format!("\nmod {name};\n")), "tests/{name}.rs is not a module of tests/main.rs");
        }
    }
}
