//! In a game a person plays, the turns' slider (the owner's word,
//! 2026-11-27: "A player should be able to 'slide back' to previous turns to
//! see the state of play then (but only information they would have of
//! course)"): each of their turns as it began, as they saw it, fog of war
//! and all; and nothing of another side's that the person does not know
//! shows anywhere on the screen, the past or now.

use crate::common;

use common::{assets, click, pixel_of, push_widget, type_char, widget};
use hexlords::game::Game;
use hexlords::options_window::Options;
use hexlords::session::{
    CITIES_HELD_ID, END_TURN_ID, GOLD_ID, GOLD_IN_ID, HISTORY_LABEL_ID, HISTORY_SLIDER_ID, Session,
};
use hexlords::setup::{Fog, Mode, Setup};
use hexlords::shell::Shell;
use hexlords::state::scenario::{self, Scenario};
use hexlords::state::{Hex, Side, UnitId};
use turbo_ferret::{Size, SpecialKey, Visibility};

/// 30 x 30 grass: red's Redhold (taxes 10), blue's Bluemoor and Bluecross
/// (taxes 25 each); red a person, blue the computer's (passive), fog of
/// war. Red's soldiers by Redhold, blue's levy far off by Bluemoor.
fn game(mode: Mode) -> (Game, UnitId, UnitId) {
    let mut rows = vec!["g".repeat(30); 30];
    rows[5] = format!("{}c{}", "g".repeat(5), "g".repeat(24));
    rows[24] = format!("{}c{}c{}", "g".repeat(20), "g".repeat(3), "g".repeat(5));
    let terrain = format!("30\n30\n{}\n", rows.join("\n"));
    let units = "unit soldiers\nname Soldiers\nstrength 5\nmoves 12\nenter grass 2, city 1\n\
                 unit levy\nname Levy\nstrength 1\nmoves 12\nenter grass 2, city 1\n";
    let cities = "city 5 5\nname Redhold\nside red\nincome 10\n\
                  city 24 20\nname Bluecross\nside blue\nincome 25\n\
                  city 24 24\nname Bluemoor\nside blue\nincome 25\n";
    let (map, warnings) = scenario::parse(&terrain, Some(units), Some(cities)).unwrap();
    let mut game = Game::from_scenario(Scenario { map, assets: None, warnings });
    let mut put = |side: Side, kind: &str, hex: Hex| {
        let kind = game.map.units().kind_named(kind).unwrap();
        let id = game.map.new_unit_of(side, kind).unwrap();
        game.map.place_unit(id, hex).unwrap();
        id
    };
    let (a, b) = (put(Side::Red, "soldiers", Hex::new(6, 5)), put(Side::Blue, "levy", Hex::new(23, 24)));
    let mut setup = Setup::solo(&game.map, Some(Side::Red), "passive");
    (setup.mode, setup.fog, setup.combat.chance) = (mode, Fog::On, 0);
    (game.with_setup(setup), a, b)
}

fn session(game: Game) -> Session {
    Session::with_options(&assets(), Size::new(1024, 768), 96, game, Options::manual()).expect("the session starts")
}

fn text(s: &Session, id: &str) -> String {
    s.screen.ui.text(widget(s, id)).unwrap_or("").to_string()
}

fn pos(s: &Session, id: UnitId) -> Option<Hex> {
    s.screen.game.map.units().get(id).map(|u| u.pos())
}

fn click_hex(s: &mut Session, hex: Hex) {
    s.screen.view.center_on(hex);
    let p = pixel_of(s, hex);
    click(s, p);
}

fn shows_turns(s: &Session) -> bool {
    s.screen.ui.visibility(widget(s, "history_row")) == Visibility::Visible
}

/// Red's treasury, as the menu bar should say it.
fn reds(s: &Session) -> (String, String, String) {
    let game = &s.screen.game;
    let held = game.map.cities().iter().filter(|c| c.side == Side::Red).count();
    (game.gold(Side::Red).to_string(), format!("+{}", game.income(Side::Red)), format!("{held}/3"))
}

fn menu_bar(s: &Session) -> (String, String, String) {
    (text(s, GOLD_ID), text(s, GOLD_IN_ID), text(s, CITIES_HELD_ID))
}

#[test]
fn the_person_goes_back_to_their_turns_as_they_saw_them() {
    for mode in [Mode::Turns, Mode::Rounds] {
        let (game, a, b) = game(mode);
        let mut s = session(game);
        s.pump();
        // Their first turn is one to go back to (its beginning).
        assert_eq!(s.turn_at(), Some((1, 1)), "{mode:?}");
        assert!(shows_turns(&s));
        assert_eq!(text(&s, HISTORY_LABEL_ID), "Turns");
        // Three turns: the soldiers go a little way each.
        let ways = [Hex::new(9, 5), Hex::new(12, 5), Hex::new(15, 5)];
        for to in ways {
            let from = pos(&s, a).unwrap();
            click_hex(&mut s, from);
            click_hex(&mut s, to);
            assert!(s.next_turn(), "{mode:?}");
        }
        assert_eq!(pos(&s, a), Some(Hex::new(15, 5)), "{mode:?}");
        assert_eq!(s.turn_at(), Some((4, 4)), "{mode:?}");
        // Back to the first: everything as it was then, the person's sight
        // then (blue's levy far off, not seen), their treasury then.
        s.go_back_to_turn(0);
        assert!(s.in_the_past() && s.screen.game.frozen(), "{mode:?}");
        assert_eq!((s.screen.game.turn(), pos(&s, a)), (1, Some(Hex::new(6, 5))), "{mode:?}");
        assert!(!s.sight().sees(Hex::new(23, 24)), "{mode:?}: blue's levy is in the fog");
        assert!(pos(&s, b).is_some());
        assert_eq!(menu_bar(&s), reds(&s), "{mode:?}");
        assert_eq!(text(&s, GOLD_ID), "50");
        assert_eq!(text(&s, HISTORY_LABEL_ID), "Turn 1");
        assert_eq!(text(&s, END_TURN_ID), "Back to now");
        // The Game menu's item says what its key does there, and can be
        // chosen (it was greyed while Ctrl+T went back to now).
        push_widget(&mut s, hexlords::session::MENU_GAME_ID);
        let (_, items) = s.open_menu_items().unwrap();
        assert!(items.iter().any(|(id, label, _)| *id == END_TURN_ID && *label == "Back to now"), "{items:?}");
        let drop = widget(&s, "menu_drop");
        let item = s.screen.ui.find(drop, turbo_ferret::TbId::new(END_TURN_ID)).unwrap();
        assert!(!s.screen.ui.node(item).unwrap().is_disabled());
        common::press(&mut s, SpecialKey::Esc);
        assert!(s.unit_line().starts_with("Your turn of round 1 as it began"), "{}", s.unit_line());
        // The past takes no orders.
        click_hex(&mut s, Hex::new(6, 5));
        click_hex(&mut s, Hex::new(8, 5));
        assert_eq!(pos(&s, a), Some(Hex::new(6, 5)), "{mode:?}");
        // A turn on (]), and the slider to the third.
        type_char(&mut s, ']');
        assert_eq!((s.screen.game.turn(), pos(&s, a)), (2, Some(ways[0])), "{mode:?}");
        let slider = widget(&s, HISTORY_SLIDER_ID);
        s.screen.ui.set_value(slider, 2);
        s.pump();
        assert_eq!((s.turn_at(), pos(&s, a)), (Some((2, 4)), Some(ways[1])), "{mode:?}");
        // Esc: now, as it was left.
        common::press(&mut s, SpecialKey::Esc);
        assert!(!s.in_the_past());
        assert_eq!((s.screen.game.turn(), pos(&s, a)), (4, Some(ways[2])), "{mode:?}");
        assert_eq!(s.turn_at(), Some((4, 4)));
        // [ goes back to this turn's beginning (before its orders), again
        // to the turn before; End turn's button (Back to now) comes back.
        type_char(&mut s, '[');
        assert!(s.in_the_past() && s.screen.game.turn() == 4, "{mode:?}");
        type_char(&mut s, '[');
        assert_eq!(s.screen.game.turn(), 3);
        push_widget(&mut s, END_TURN_ID);
        assert!(!s.in_the_past() && s.screen.game.turn() == 4);
    }
}

/// The menu bar says the person's own gold, taxes and cities, never
/// another side's: on their turn, while the computer plays, between turns,
/// in the past.
#[test]
fn the_menu_bar_is_always_the_persons_own() {
    let (game, _, _) = game(Mode::Turns);
    let mut s = session(game);
    s.pump();
    assert_eq!(menu_bar(&s), reds(&s));
    assert_eq!(text(&s, CITIES_HELD_ID), "1/3");
    s.end_turn();
    // Blue's turn, played by the frames.
    let mut t = 0;
    while s.screen.game.player() == Side::Blue && t < 5_000 {
        assert_eq!(menu_bar(&s), reds(&s), "in blue's turn");
        t += 16;
        s.frame(t);
    }
    assert_eq!(menu_bar(&s), reds(&s));
    s.next_turn();
    s.go_back_to_turn(0);
    assert_eq!(menu_bar(&s), reds(&s));
}

/// A saved game played on: the turns before it was saved can be gone back
/// to too.
#[test]
fn a_saved_game_keeps_its_turns_to_go_back_to() {
    let dir = std::env::temp_dir().join(format!("hexlords-turns-slider-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (game, _) = Game::load(&assets().join("maps/continent")).unwrap();
    let mut setup = Setup::solo(&game.map, Some(Side::Red), "passive");
    setup.seed = 3;
    let mut shell = Shell::playing(&assets(), session(game.with_setup(setup)));
    shell.keep_games_in(dir.clone());
    let s = shell.session().unwrap();
    for _ in 0..3 {
        s.next_turn();
    }
    s.save_now();
    let path = s.kept_in().unwrap().to_path_buf();
    let (loaded, timeline) = hexlords::save::load_file_marked(&path, hexlords::replay::persons_turns).unwrap();
    // (Made as it loaded: the same as made again from its start.)
    let (again, _) = hexlords::replay::Timeline::rebuild(&loaded.start, &loaded.steps, hexlords::replay::persons_turns);
    assert_eq!(timeline.marks(), again.marks());
    assert_eq!(timeline.state(2).map(|g| g.digest()), again.state(2).map(|g| g.digest()));
    let mut again = session(loaded.game);
    again.restore(loaded.steps, loaded.seen);
    again.restore_history(timeline);
    assert_eq!(again.turn_at(), Some((4, 4)));
    again.go_back_to_turn(1);
    assert_eq!(again.screen.game.turn(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}
