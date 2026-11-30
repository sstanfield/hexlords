//! A city holds what it finishes while its side's upkeep is too high a
//! share of its taxes (the owner, 2026-11-30: "production slowdown when
//! upkeep raises to high. Base it on a percent upkeep/tax. Each city can set
//! a threshold to pause production ... (off by default has to be enabled).
//! It can also be set above 100 ... Maybe a global setting each city can
//! override? ... once the new unit is ready it won't come out until the
//! upkeep is low enough"). `Order::Hold`, `Hold`.

use hexlords::agents::{order_text, parse_order};
use hexlords::game::{Game, Wait};
use hexlords::orders::{Event, Order};
use hexlords::setup::Setup;
use hexlords::state::scenario::{self, Scenario};
use hexlords::state::{CityId, Hex, Hold, Side, UnitId};

const REDHOLD: Hex = Hex::new(5, 5);
const BLUEMOOR: Hex = Hex::new(5, 15);

/// Red's Redhold (taxes 10) builds levies (a turn each, upkeep 1, price 1);
/// `garrison` soldiers (upkeep 2 each) in it; red's Southwick (no taxes,
/// nothing built) far off, and blue's Bluemoor.
fn game(garrison: usize) -> Game {
    let mut rows = vec!["g".repeat(20); 20];
    rows[5] = "gggggcgggggggggcgggg".to_string();
    rows[15] = "gggggcgggggggggggggg".to_string();
    let terrain = format!("20\n20\n{}\n", rows.join("\n"));
    let units = "unit soldiers\nname Soldiers\nstrength 3\nmoves 12\nupkeep 2\nprice 10\nenter grass 2, city 1\n\
                 unit levy\nname Levy\nstrength 1\nmoves 12\nupkeep 1\nprice 1\nenter grass 2, city 1\n";
    let garrison = "garrison soldiers\n".repeat(garrison);
    let cities = format!(
        "city 5 5\nname Redhold\nside red\nincome 10\nproduce levy 1\n{garrison}city 5 15\nname Bluemoor\nside blue\n\
         city 15 5\nname Southwick\nside red\nincome 0\n"
    );
    let (map, warnings) = scenario::parse(&terrain, Some(units), Some(&cities)).unwrap();
    let game = Game::from_scenario(Scenario { map, assets: None, warnings });
    let mut s = Setup::solo(&game.map, Some(Side::Red), "passive");
    s.gold = 100;
    let mut game = game.with_setup(s);
    let redhold = city(&game, REDHOLD);
    game.apply(Order::Build { city: redhold, what: Some(0) }).unwrap();
    game
}

fn city(game: &Game, hex: Hex) -> CityId {
    game.map.city_at(hex).unwrap().id
}

/// Red's next pay day: the levies Redhold built on it.
fn next_round(game: &mut Game) -> usize {
    let mut events = game.end_turn();
    events.extend(game.end_turn());
    events.iter().filter(|e| matches!(e, Event::Built { .. })).count()
}

fn soldiers(game: &Game) -> Vec<UnitId> {
    let kind = game.map.units().kind_named("soldiers").unwrap();
    game.map.units().of_side(Side::Red).filter(|u| u.kind == Some(kind)).map(|u| u.id()).collect()
}

#[test]
fn a_city_holds_while_the_upkeep_is_at_its_share_and_lets_out_once_it_falls() {
    // Four soldiers: upkeep 8 of taxes 10, 80%.
    let mut game = game(4);
    let redhold = city(&game, REDHOLD);
    assert_eq!(game.upkeep_share(Side::Red), Some(80));
    // Off at first: it builds.
    assert_eq!((game.hold_of(Side::Red), game.city_hold(redhold)), (None, None));
    assert_eq!(next_round(&mut game), 1);
    // All of red's cities hold at 80%: upkeep 9 (the levy too), 90%: held.
    game.apply(Order::Hold { city: None, hold: Hold::At(80) }).unwrap();
    assert_eq!(game.city_hold(redhold), Some(80));
    assert_eq!(next_round(&mut game), 0, "held");
    let c = game.map.cities().get(redhold).unwrap();
    assert!(c.progress >= 1 && c.building.is_some(), "what it finished waits, done");
    assert_eq!(game.forecast(Side::Red, 1).days[0].waiting, [(redhold, Wait::Upkeep)]);
    // Above 100: it builds again (a city overrides its side).
    game.apply(Order::Hold { city: Some(redhold), hold: Hold::At(120) }).unwrap();
    assert_eq!(game.city_hold(redhold), Some(120));
    assert_eq!(next_round(&mut game), 1);
    // Back to its side's (80%): held; the upkeep falls (two soldiers go
    // home): let out on the next pay day.
    game.apply(Order::Hold { city: Some(redhold), hold: Hold::Side }).unwrap();
    assert_eq!(next_round(&mut game), 0);
    let two: Vec<UnitId> = soldiers(&game).into_iter().take(2).collect();
    game.apply(Order::Disband { units: two }).unwrap();
    assert!(game.upkeep_share(Side::Red).unwrap() < 80);
    assert_eq!(game.forecast(Side::Red, 1).days[0].built.len(), 1, "the forecast says so");
    assert_eq!(next_round(&mut game), 1, "let out");
    // Off for this city alone: never held, whatever the side's.
    game.apply(Order::Hold { city: None, hold: Hold::At(50) }).unwrap();
    game.apply(Order::Hold { city: Some(redhold), hold: Hold::Off }).unwrap();
    assert_eq!(game.city_hold(redhold), None);
    assert_eq!(next_round(&mut game), 1);
}

/// What a pay day makes counts toward the next of its cities the same day:
/// the upkeep is the side's with what was built before it.
#[test]
fn what_a_pay_day_builds_counts_toward_the_cities_after_it() {
    let mut game = game(3);
    // Upkeep 6 of 10: a city that holds at 65% lets one out (6 < 6.5),
    // and with it the upkeep is 7: held from then on.
    let redhold = city(&game, REDHOLD);
    game.apply(Order::Hold { city: Some(redhold), hold: Hold::At(65) }).unwrap();
    assert_eq!(next_round(&mut game), 1);
    assert_eq!(next_round(&mut game), 0);
    assert_eq!(game.upkeep_share(Side::Red), Some(70));
}

#[test]
fn the_order_is_refused_for_anothers_city_a_share_out_of_bounds_or_the_side_as_its_own() {
    let mut game = game(0);
    let (redhold, bluemoor) = (city(&game, REDHOLD), city(&game, BLUEMOOR));
    let before = game.digest();
    let refused = [
        Order::Hold { city: Some(bluemoor), hold: Hold::At(80) },
        Order::Hold { city: Some(redhold), hold: Hold::At(0) },
        Order::Hold { city: Some(redhold), hold: Hold::At(1000) },
        Order::Hold { city: None, hold: Hold::Side },
    ];
    for order in refused {
        assert!(game.apply(order.clone()).is_err(), "{order:?}");
        assert_eq!(game.digest(), before, "{order:?} changed nothing");
    }
    // A setting is the game's: the digest has it.
    game.apply(Order::Hold { city: Some(redhold), hold: Hold::At(90) }).unwrap();
    let city_set = game.digest();
    assert_ne!(city_set, before);
    game.apply(Order::Hold { city: None, hold: Hold::At(90) }).unwrap();
    assert_ne!(game.digest(), city_set);
}

/// Taken, a city holds as its new holder does.
#[test]
fn a_city_taken_holds_as_its_new_holder_does() {
    let mut game = game(0);
    let redhold = city(&game, REDHOLD);
    game.apply(Order::Hold { city: Some(redhold), hold: Hold::At(90) }).unwrap();
    game.end_turn();
    let kind = game.map.units().kind_named("soldiers").unwrap();
    let blue = game.map.new_unit_of(Side::Blue, kind).unwrap();
    game.map.place_unit(blue, Hex::new(5, 6)).unwrap();
    game.apply(Order::Move { units: vec![blue], to: REDHOLD }).unwrap();
    let c = game.map.cities().get(redhold).unwrap();
    assert_eq!((c.side, c.hold), (Side::Blue, Hold::Side));
}

/// The order in the agents' protocol: written and read back as itself.
#[test]
fn the_order_is_written_and_read_back() {
    let game = game(0);
    let redhold = city(&game, REDHOLD);
    for order in [
        Order::Hold { city: Some(redhold), hold: Hold::At(85) },
        Order::Hold { city: Some(redhold), hold: Hold::Off },
        Order::Hold { city: Some(redhold), hold: Hold::Side },
        Order::Hold { city: None, hold: Hold::At(150) },
        Order::Hold { city: None, hold: Hold::Off },
    ] {
        let text = order_text(&game, &order);
        assert_eq!(parse_order(&game, &text), Ok(Some(order.clone())), "{text}");
    }
    assert_eq!(order_text(&game, &Order::Hold { city: None, hold: Hold::At(90) }), "hold all 90");
    assert!(parse_order(&game, "hold all sometimes").is_err());
}

/// Taken and taken back (Undo), a city holds as it did: the undo gives
/// back all the order changed (the review, 2026-11-30: its hold was left
/// as its taker's).
#[test]
fn a_city_taken_back_by_undo_holds_as_it_did() {
    let mut game = game(0);
    let redhold = city(&game, REDHOLD);
    game.apply(Order::Hold { city: Some(redhold), hold: Hold::Off }).unwrap();
    game.end_turn();
    let kind = game.map.units().kind_named("soldiers").unwrap();
    let blue = game.map.new_unit_of(Side::Blue, kind).unwrap();
    game.map.place_unit(blue, Hex::new(5, 6)).unwrap();
    // (Redhold empty, no fog: the move can be taken back.)
    game.apply(Order::Move { units: vec![blue], to: REDHOLD }).unwrap();
    assert_eq!(game.map.cities().get(redhold).unwrap().hold, Hold::Side);
    game.apply(Order::Undo).unwrap();
    let c = game.map.cities().get(redhold).unwrap();
    assert_eq!((c.side, c.hold), (Side::Red, Hold::Off));
}

/// A side with no taxes holds what its cities finish while it has any
/// upkeep at all, and not with none.
#[test]
fn with_no_taxes_any_upkeep_holds_and_none_does_not() {
    use hexlords::state::Holds;
    let redhold = city(&game(0), REDHOLD);
    let holds = |upkeep| Holds { taxes: 0, upkeep, cities: vec![(redhold, 90)] };
    assert!(!holds(0).holds(redhold, 0));
    assert!(holds(1).holds(redhold, 1));
    // With taxes: at the share or above.
    let with = Holds { taxes: 10, upkeep: 0, cities: vec![(redhold, 90)] };
    assert!(!with.holds(redhold, 8) && with.holds(redhold, 9));
}
