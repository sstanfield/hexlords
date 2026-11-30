//! The fourth review of the interface (2026-11-28): what it found wrong on
//! the screens, each held to here.

use crate::common;

use common::{assets, type_char, with_game};
use hexlords::game::Game;
use hexlords::setup::Setup;
use turbo_ferret::Size;

/// The continent, red a person's, the others the computer's.
fn continent() -> Game {
    let (game, _) = Game::load(&assets().join("maps/continent")).unwrap();
    let mut setup = Setup::solo(&game.map, None, "steady");
    setup.set_players("red=person").unwrap();
    setup.seed = 7;
    game.with_setup(setup)
}

/// V outlines the orders of the stacks in rounds; in turns nothing is
/// outlined so, the View menu's item is greyed, and the key did as the
/// item would not: it changed the option and said the map now outlined
/// orders it does not outline.
#[test]
fn v_does_nothing_in_turns_as_its_menu_item_says() {
    let mut s = with_game(&assets(), Size::new(1024, 768), 96, continent()).unwrap();
    assert!(!s.screen.game.rounds());
    let before = s.options().own_orders_only;
    type_char(&mut s, 'v');
    assert_eq!(s.options().own_orders_only, before, "in turns V changes nothing");
    assert!(!s.unit_line().contains("outlines"), "nor says it does: {}", s.unit_line());
}
