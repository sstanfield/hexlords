//! `mapeditor --check <map>`: read a map the way the game does and say what
//! is in it, including the things the reader forgives (short and missing rows
//! are filled with grass, a city tile nobody named) that are probably
//! mistakes in a file written by hand.

use std::path::Path;

use hexlords::render::{AssetDirs, PictureSet};
use hexlords::state::scenario::{self, side_name};
use hexlords::state::{Hex, Map, MapError, TileType};

/// What a map file holds.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Report {
    pub rows: u16,
    pub cols: u16,
    /// How many tiles of each terrain, in the order of `TileType::ALL`.
    pub counts: [usize; TileType::ALL.len()],
    /// How many tiles have a road, and how many of those are over water
    /// (bridges) and over mountains (passes).
    pub roads: usize,
    pub bridges: usize,
    pub passes: usize,
    /// The kinds of unit, a line each (a map directory's `units.txt`).
    pub units: Vec<String>,
    /// The cities, a line each (a map directory's `cities.txt`).
    pub cities: Vec<String>,
    /// The sets of pictures for the units, a line each (`assets/units` a
    /// file).
    pub sets: Vec<String>,
    /// What the reader accepted but the author may not have meant.
    pub warnings: Vec<String>,
}

/// Read `text` as a map file. An error is what the game would say.
pub fn check(text: &str) -> Result<Report, MapError> {
    let map = Map::parse(text)?;
    let (rows, cols) = (usize::from(map.rows()), usize::from(map.cols()));
    let mut counts = [0; TileType::ALL.len()];
    let (mut roads, mut bridges, mut passes) = (0, 0, 0);
    for row in 0..map.rows() {
        for col in 0..map.cols() {
            if let Some(tile) = map.tile(Hex::new(row, col)) {
                counts[tile.kind.index()] += 1;
                roads += usize::from(tile.road);
                bridges += usize::from(tile.road && tile.kind == TileType::Water);
                passes += usize::from(tile.road && tile.kind == TileType::Mountain);
            }
        }
    }

    // The map's rows start on the file's third line.
    let lines: Vec<&str> = text.lines().skip(2).map(str::trim_end).collect();
    let mut warnings = Vec::new();
    for (r, line) in lines.iter().take(rows).enumerate() {
        let tiles = line.chars().count();
        if tiles < cols {
            warnings.push(format!(
                "line {}: row {r} has {tiles} tiles, {} short of {cols} (the rest is grass)",
                r + 3,
                cols - tiles
            ));
        }
    }
    if lines.len() < rows {
        warnings.push(format!("{} of {rows} rows are missing (they are grass)", rows - lines.len()));
    }
    let extra = lines.iter().skip(rows).filter(|l| !l.trim().is_empty()).count();
    if extra > 0 {
        warnings.push(format!("{extra} lines after the last row are ignored"));
    }
    let (units, cities, sets) = (Vec::new(), Vec::new(), Vec::new());
    Ok(Report { rows: map.rows(), cols: map.cols(), counts, roads, bridges, passes, units, cities, sets, warnings })
}

/// Read a map, a file or a directory (`docs/map-format.md`), and report on
/// all of it. For a directory that is also its kinds of unit and its cities,
/// and whether every unit's picture is there: in the map's own assets or in
/// the game's (`assets`, if it is known). And its sets of pictures, if its
/// `assets/units` is a file of them. The game forgives all that is wrong
/// with them (a file it cannot read: the units drawn as if there were no
/// sets; a set's directory that is not there, or a unit's picture a set
/// lacks: drawn as without the set), so each is a warning, and the rest of
/// the report is given.
pub fn check_path(path: &Path, assets: Option<&Path>) -> Result<Report, String> {
    let terrain = scenario::terrain_path(path);
    let text = std::fs::read_to_string(&terrain).map_err(|e| format!("{}: {e}", terrain.display()))?;
    let mut report = check(&text).map_err(|e| format!("{}: {e}", terrain.display()))?;
    if !path.is_dir() {
        return Ok(report);
    }
    let whole = scenario::load(path).map_err(|e| e.to_string())?;
    let map = &whole.map;
    for kind in map.units().kinds() {
        let mut leads = if kind.commander > 0 { format!(", commander {}", kind.commander) } else { String::new() };
        for (ground, n) in &kind.bonus {
            leads.push_str(&format!(", +{n} on {ground}"));
        }
        if kind.siege > 0 {
            leads.push_str(&format!(", siege {}", kind.siege));
        }
        match kind.travel {
            hexlords::state::Travel::Sea => leads.push_str(&format!(", travels sea, carries {}", kind.carries)),
            hexlords::state::Travel::Air => leads.push_str(", travels air"),
            hexlords::state::Travel::Land => {}
        }
        report.units.push(format!(
            "{} \"{}\": strength {}, moves {}, upkeep {}, price {}{leads}, {}",
            kind.id, kind.name, kind.strength, kind.moves, kind.upkeep, kind.price, kind.image
        ));
    }
    for city in map.cities().iter() {
        let builds: Vec<String> = city.units.iter().map(|p| format!("{} ({})", p.basename, p.time)).collect();
        let builds = if builds.is_empty() { "nothing".to_string() } else { builds.join(", ") };
        report.cities.push(format!(
            "{} at {}: {}, walls {}, income {}, builds {builds}, garrison {}",
            city.name,
            city.pos,
            side_name(city.side),
            city.walls,
            city.income,
            map.units_at(city.pos).len()
        ));
    }
    report.warnings.extend(whole.warnings.iter().cloned());
    if let Some(dir) = &whole.assets {
        check_sets(dir, map, &mut report);
    }
    if let Some(assets) = assets {
        let dirs = AssetDirs::new(assets, whole.assets.as_deref());
        // (With sets, as each of them draws it: the set's, else as without.)
        // (A file of sets that cannot be read is warned of above: the game
        // draws as without it.)
        let sets = PictureSet::all_of(whole.assets.as_deref()).unwrap_or_default();
        let ways: Vec<AssetDirs> = match sets.is_empty() {
            true => vec![dirs],
            false => sets.iter().map(|set| dirs.clone().with_set(Some(set))).collect(),
        };
        for kind in map.units().kinds() {
            if let Some(e) = ways.iter().find_map(|dirs| dirs.image(&kind.image).err()) {
                report.warnings.push(format!("the picture of {}: {e}", kind.id));
            }
        }
    }
    Ok(report)
}

/// The sets of pictures in a map's asset directory `dir`, if it has a file
/// of them: each said, and a warning if the file cannot be read, a set's
/// directory is not there or a set lacks a unit's picture (as the game,
/// which draws on without them).
fn check_sets(dir: &Path, map: &Map, report: &mut Report) {
    let sets = match scenario::unit_sets(dir) {
        Ok(Some(sets)) => sets,
        Ok(None) => return,
        Err(e) => {
            report.warnings.push(format!("{e}: the units are drawn as if there were no sets"));
            return;
        }
    };
    let file = dir.join(scenario::UNIT_PICTURES);
    for set in &sets {
        let opunits = set.opunits.as_ref().map_or(String::new(), |o| format!(", opunits {o}/"));
        report.sets.push(format!("\"{}\": units {}/{opunits}", set.name, set.units));
        let pictures = PictureSet::new(dir, set);
        let theirs = set.opunits.as_ref().map(|o| (o, pictures.opunits()));
        for (key, (named, found)) in
            [("units", (&set.units, pictures.units()))].into_iter().chain(theirs.map(|t| ("opunits", t)))
        {
            if !found.is_dir() {
                report.warnings.push(format!(
                    "{} line {}: {}: the {key} directory {named}/ is not there: drawn as without it",
                    file.display(),
                    set.line,
                    set.name
                ));
            }
        }
        for kind in map.units().kinds() {
            let Some(name) = kind.image.strip_prefix("units/") else { continue };
            if !pictures.units().join(name).is_file() {
                report.warnings.push(format!(
                    "the set \"{}\" has no picture of {} ({}/{name}): it is drawn as without the set",
                    set.name, kind.id, set.units
                ));
            }
            if let Some(opunits) = set.opunits.as_ref().filter(|_| !pictures.opunits().join(name).is_file()) {
                report.warnings.push(format!(
                    "the set \"{}\" has no picture of another side's {} ({opunits}/{name}): it is drawn as ours",
                    set.name, kind.id
                ));
            }
        }
    }
}

impl std::fmt::Display for Report {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "{} rows x {} columns", self.rows, self.cols)?;
        for (kind, count) in TileType::ALL.iter().zip(self.counts) {
            if count > 0 {
                writeln!(f, "  {:<9}{} {count}", kind.name(), kind.to_char())?;
            }
        }
        if self.roads > 0 {
            writeln!(f, "  roads {} (of them {} bridges, {} passes)", self.roads, self.bridges, self.passes)?;
        }
        for unit in &self.units {
            writeln!(f, "  unit {unit}")?;
        }
        for city in &self.cities {
            writeln!(f, "  city {city}")?;
        }
        for set in &self.sets {
            writeln!(f, "  set {set}")?;
        }
        for warning in &self.warnings {
            writeln!(f, "warning: {warning}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(rows: usize, row: &str) -> String {
        let mut text = format!("{rows}\n{}\n", row.len());
        for _ in 0..rows {
            text.push_str(row);
            text.push('\n');
        }
        text
    }

    #[test]
    fn a_good_file_has_counts_and_no_warnings() {
        let report = check(&grid(20, "ggggggggggwwwwwwwwwwffff")).unwrap();
        assert_eq!((report.rows, report.cols), (20, 24));
        assert_eq!(report.counts[0], 200, "grass");
        assert_eq!(report.counts[1], 80, "forest");
        assert_eq!(report.counts[6], 200, "water");
        assert_eq!(report.counts.iter().sum::<usize>(), 20 * 24);
        assert_eq!(report.warnings, Vec::<String>::new());
        let shown = report.to_string();
        assert!(shown.starts_with("20 rows x 24 columns\n"), "{shown}");
        assert!(shown.contains("  grass    g 200\n") && shown.contains("  water    w 200\n"), "{shown}");
        assert!(!shown.contains("swamp"), "{shown}");
    }

    #[test]
    fn what_the_reader_forgives_is_a_warning() {
        // Two rows are missing, and the first one is short.
        let text = grid(18, "wwwwwwwwwwwwwwwwwwww").replacen("18\n", "20\n", 1).replacen(
            "wwwwwwwwwwwwwwwwwwww\n",
            "wwwww\n",
            1,
        );
        let report = check(&text).unwrap();
        assert_eq!(
            report.warnings,
            [
                "line 3: row 0 has 5 tiles, 15 short of 20 (the rest is grass)".to_string(),
                "2 of 20 rows are missing (they are grass)".to_string()
            ]
        );
        assert_eq!(report.counts[0], 15 + 40);

        let mut text = grid(20, "gggggggggggggggggggg");
        text.push_str("\ncity 3 4 Somewhere\n");
        assert_eq!(check(&text).unwrap().warnings, ["1 lines after the last row are ignored".to_string()]);
    }

    #[test]
    fn what_the_reader_refuses_is_an_error() {
        let text = grid(20, "ggggggggggggggggggxg");
        assert_eq!(check(&text).unwrap_err().to_string(), "map file line 3: unknown terrain 'x' at column 19");
        assert!(check("5\n5\n").is_err(), "too small");
    }

    #[test]
    fn roads_are_counted() {
        let report = check(&grid(20, "ggggGGGWWMgggggggggg")).unwrap();
        assert_eq!((report.roads, report.bridges, report.passes), (20 * 6, 20 * 2, 20));
        assert_eq!(report.counts[0], 20 * 17, "grass, with or without a road");
        assert!(report.to_string().contains("  roads 120 (of them 40 bridges, 20 passes)\n"), "{report}");
        assert!(!check(&grid(20, "gggggggggggggggggggg")).unwrap().to_string().contains("roads"));
    }

    #[test]
    fn a_kinds_bonus_and_siege_are_reported() {
        let dir = std::env::temp_dir().join(format!("mapeditor-check-knack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("terrain.map"), grid(20, "gggggggggggggggggggg")).unwrap();
        std::fs::write(
            dir.join("units.txt"),
            "unit rangers\nname Rangers\nmoves 9\nbonus forest 2, city 1\nenter grass 2\n\
             unit ram\nname Ram\nmoves 6\nsiege 1\nenter grass 2\n",
        )
        .unwrap();
        let report = check_path(&dir, None).unwrap();
        assert_eq!(
            report.units,
            [
                "rangers \"Rangers\": strength 1, moves 9, upkeep 0, price 0, +2 on forest, +1 on city, units/default_unit.png"
                    .to_string(),
                "ram \"Ram\": strength 1, moves 6, upkeep 0, price 0, siege 1, units/default_unit.png".to_string()
            ]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_map_directory_is_checked_as_a_whole() {
        let dir = std::env::temp_dir().join(format!("mapeditor-check-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let game_assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let mut rows = vec!["g".repeat(20); 20];
        rows[4] = "ggggcGGcgggggggggggg".to_string();
        std::fs::write(dir.join("terrain.map"), format!("20\n20\n{}\n", rows.join("\n"))).unwrap();
        std::fs::write(
            dir.join("units.txt"),
            "unit riders\nname Riders\nimage units/lightcavalry.png\nmoves 9\nenter grass 2\n\
             unit ghosts\nimage units/ghosts.png\nmoves 3\nenter grass 1\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("cities.txt"),
            "city 4 4\nname Wrenfold\nside red\nwalls 1\nproduce riders 2\ngarrison riders 2\n",
        )
        .unwrap();

        let report = check_path(&dir, Some(&game_assets)).unwrap();
        assert_eq!((report.rows, report.cols, report.roads), (20, 20, 2));
        assert_eq!(
            report.units,
            [
                "riders \"Riders\": strength 1, moves 9, upkeep 0, price 0, units/lightcavalry.png".to_string(),
                "ghosts \"ghosts\": strength 1, moves 3, upkeep 0, price 0, units/ghosts.png".to_string()
            ]
        );
        assert_eq!(
            report.cities,
            ["Wrenfold at (4, 4): red, walls 1, income 10, builds riders (2), garrison 2".to_string()]
        );
        // The city nobody named, and the picture that is nowhere.
        assert_eq!(report.warnings.len(), 2, "{:?}", report.warnings);
        assert_eq!(report.warnings[0], "the city tile at (4, 7) has no entry in cities.txt");
        assert!(report.warnings[1].starts_with("the picture of ghosts: units/ghosts.png: no such file"));
        let shown = report.to_string();
        assert!(shown.contains("  unit riders \"Riders\"") && shown.contains("  city Wrenfold at (4, 4)"), "{shown}");

        // The map brings the picture itself: no warning for it.
        std::fs::create_dir_all(dir.join("assets/units")).unwrap();
        std::fs::copy(game_assets.join("units/lightcavalry.png"), dir.join("assets/units/ghosts.png")).unwrap();
        assert_eq!(check_path(&dir, Some(&game_assets)).unwrap().warnings.len(), 1);
        // Without knowing the game's assets, pictures are not looked for.
        std::fs::remove_dir_all(dir.join("assets")).unwrap();
        assert_eq!(check_path(&dir, None).unwrap().warnings.len(), 1);

        // A mistake in one of the files is an error that names it.
        std::fs::write(dir.join("cities.txt"), "city 4 5\nname Wrenfold\n").unwrap();
        let e = check_path(&dir, None).unwrap_err();
        assert!(e.contains("cities.txt line 1: Wrenfold is at (4, 5), which is grass"), "{e}");
        // The terrain file alone is checked as a file: no word about its cities.
        let alone = check_path(&dir.join("terrain.map"), None).unwrap();
        assert!(alone.warnings.is_empty() && alone.cities.is_empty());
        assert!(check_path(&dir.join("none.map"), None).unwrap_err().contains("none.map"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_maps_sets_of_pictures_are_checked() {
        let dir = std::env::temp_dir().join(format!("mapeditor-check-sets-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game_assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        for sub in ["assets/signs", "assets/nato/ours", "assets/nato/theirs"] {
            std::fs::create_dir_all(dir.join(sub)).unwrap();
        }
        std::fs::write(dir.join("terrain.map"), grid(20, "gggggggggggggggggggg")).unwrap();
        std::fs::write(
            dir.join("units.txt"),
            "unit riders\nimage units/riders.png\nmoves 9\nenter grass 2\n\
             unit ghosts\nimage units/ghosts.png\nmoves 3\nenter grass 1\n\
             unit plain\nimage extra/plain.png\nmoves 3\nenter grass 1\n",
        )
        .unwrap();
        let picture = game_assets.join("units/riders.png");
        for to in ["signs/riders.png", "signs/ghosts.png", "nato/ours/riders.png", "nato/ours/ghosts.png"] {
            std::fs::copy(&picture, dir.join("assets").join(to)).unwrap();
        }
        std::fs::write(dir.join("assets/nato/theirs/riders.png"), std::fs::read(&picture).unwrap()).unwrap();
        let sets = "set Signs\nunits signs/\n\nset NATO Icons\nunits nato/ours/\nopunits nato/theirs\n";
        std::fs::write(dir.join("assets/units"), sets).unwrap();

        let report = check_path(&dir, Some(&game_assets)).unwrap();
        assert_eq!(
            report.sets,
            [
                "\"Signs\": units signs/".to_string(),
                "\"NATO Icons\": units nato/ours/, opunits nato/theirs/".to_string()
            ]
        );
        // The others' ghosts are not in NATO's; a plain picture is nobody's
        // set's, and is not anywhere.
        assert_eq!(report.warnings.len(), 2, "{:?}", report.warnings);
        assert_eq!(
            report.warnings[0],
            "the set \"NATO Icons\" has no picture of another side's ghosts (nato/theirs/ghosts.png): it is drawn as ours"
        );
        assert!(report.warnings[1].starts_with("the picture of plain: extra/plain.png: no such file"), "{report:?}");
        assert!(report.to_string().contains("  set \"NATO Icons\": units nato/ours/, opunits nato/theirs/\n"));

        // A set without one of ours: drawn as without the set (the game's
        // ghosts are not there either).
        std::fs::remove_file(dir.join("assets/signs/ghosts.png")).unwrap();
        let report = check_path(&dir, Some(&game_assets)).unwrap();
        assert!(
            report.warnings.contains(
                &"the set \"Signs\" has no picture of ghosts (signs/ghosts.png): it is drawn as without the set"
                    .to_string()
            ),
            "{:?}",
            report.warnings
        );
        assert!(report.warnings.iter().any(|w| w.starts_with("the picture of ghosts: units/ghosts.png: no such file")));

        // A directory that is not there, and a file that cannot be read, are
        // warnings, the rest of the report given: the game forgives both
        // (`PictureSet::for_map`), drawing as without them.
        std::fs::remove_dir_all(dir.join("assets/nato/theirs")).unwrap();
        let report = check_path(&dir, Some(&game_assets)).expect("not an error");
        let missing = "units line 4: NATO Icons: the opunits directory nato/theirs/ is not there: drawn as without it";
        assert!(report.warnings.iter().any(|w| w.ends_with(missing)), "{:?}", report.warnings);
        assert_eq!(report.units.len(), 3, "the rest of the report");
        std::fs::write(dir.join("assets/units"), "set Signs\n").unwrap();
        let report = check_path(&dir, Some(&game_assets)).expect("not an error");
        let bad = "units line 1: Signs has no \"units\": the units are drawn as if there were no sets";
        assert!(report.warnings.iter().any(|w| w.ends_with(bad)), "{:?}", report.warnings);
        assert!(report.sets.is_empty() && report.units.len() == 3, "{report:?}");
        assert!(report.to_string().contains(&format!("warning: {}", dir.join("assets/units").display())));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
