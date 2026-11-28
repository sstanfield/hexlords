//! `mapgen`: make random maps, measure maps, check maps (`docs/mapgen.md`).
//!
//! ```text
//! mapgen gen   [--preset NAME] [--config FILE] [--units PATH] [--seed N] [--KNOB VALUE ...]
//!              --out DIR [--preview] [--layers]
//! mapgen batch [the same] --seeds A..B --out DIR [--sheet]
//! mapgen stats DIR
//! mapgen check DIR
//! ```
//!
//! Not a port: the C++ had no maps but one.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use hexlords::mapgen::config::Config;
use hexlords::mapgen::preview::{self, Image};
use hexlords::mapgen::stats::Stats;
use hexlords::mapgen::{Generated, check, generate, score};
use hexlords::state::scenario;

const USAGE: &str = "\
usage: mapgen gen   [--preset NAME] [--config FILE] [--units PATH] [--seed N] [--KNOB VALUE ...]
                    --out DIR [--preview] [--layers]
       mapgen batch [the same] --seeds A..B --out DIR [--sheet]
       mapgen stats DIR
       mapgen check DIR
The knobs are docs/mapgen.md's (--water 0.25, --sides 6, --sea-cities, ...).";

/// The units template unless told otherwise.
const UNITS: &str = "assets/mapgen/units.txt";
/// A hex's half width in a preview, in pixels.
const PREVIEW: f64 = 4.0;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("mapgen: {e}");
            ExitCode::from(2)
        }
    }
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    match args {
        [cmd, dir] if cmd == "stats" => {
            let map = scenario::load(&PathBuf::from(dir)).map_err(|e| e.to_string())?.map;
            print!("{}", Stats::of(&map).report());
            Ok(ExitCode::SUCCESS)
        }
        [cmd, dir] if cmd == "check" => {
            let scenario = scenario::load(&PathBuf::from(dir)).map_err(|e| e.to_string())?;
            for w in &scenario.warnings {
                println!("warning: {w}");
            }
            let c = check::check(&scenario.map, false);
            print!("{}", c.report());
            Ok(if c.problems.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE })
        }
        [cmd, rest @ ..] if cmd == "gen" || cmd == "batch" => make(cmd == "batch", rest),
        _ => Err(USAGE.to_string()),
    }
}

/// What `gen` and `batch` were asked.
#[derive(Debug)]
struct Ask {
    config: Config,
    seeded: bool,
    units: PathBuf,
    out: Option<PathBuf>,
    preview: bool,
    layers: bool,
    sheet: bool,
    seeds: Option<(u64, u64)>,
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// True if a config's text sets the seed (a `seed` line, not a comment).
fn sets_seed(text: &str) -> bool {
    text.lines().any(|l| l.split('#').next().unwrap_or("").split_whitespace().next() == Some("seed"))
}

fn parse(args: &[String]) -> Result<Ask, String> {
    let mut ask = Ask {
        config: Config::default(),
        seeded: false,
        units: PathBuf::from(UNITS),
        out: None,
        preview: false,
        layers: false,
        sheet: false,
        seeds: None,
    };
    let mut i = 0;
    let value = |i: usize, flag: &str| args.get(i + 1).cloned().ok_or(format!("{flag} needs a value"));
    while i < args.len() {
        let flag = args[i].as_str();
        match flag {
            "--preset" => {
                let name = value(i, flag)?;
                // (It starts the knobs afresh: a seed given before is gone,
                // and one in its file is the seed.)
                (ask.config, ask.seeded) = if Path::new(&name).is_file() {
                    let text = read(Path::new(&name))?;
                    (Config::default().with_text(&text).map_err(|e| format!("{name}: {e}"))?, sets_seed(&text))
                } else {
                    (Config::preset(&name)?, false)
                };
                i += 2;
            }
            "--config" => {
                let path = PathBuf::from(value(i, flag)?);
                let text = read(&path)?;
                ask.config = ask.config.with_text(&text).map_err(|e| format!("{}: {e}", path.display()))?;
                ask.seeded |= sets_seed(&text);
                i += 2;
            }
            "--units" => {
                ask.units = PathBuf::from(value(i, flag)?);
                i += 2;
            }
            "--out" => {
                ask.out = Some(PathBuf::from(value(i, flag)?));
                i += 2;
            }
            "--seeds" => {
                let v = value(i, flag)?;
                let (a, b) = v.split_once("..").ok_or(format!("--seeds: \"{v}\" is not A..B"))?;
                let n = |s: &str| s.parse::<u64>().map_err(|_| format!("--seeds: \"{v}\" is not A..B"));
                let (a, b) = (n(a)?, n(b)?);
                if b < a {
                    return Err(format!("--seeds: \"{v}\": B is less than A"));
                }
                ask.seeds = Some((a, b));
                i += 2;
            }
            "--preview" => (ask.preview, i) = (true, i + 1),
            "--layers" => (ask.layers, i) = (true, i + 1),
            "--sheet" => (ask.sheet, i) = (true, i + 1),
            // A checkbox: on.
            "--sea-cities" | "--fly-cities" => {
                ask.config.set(&flag[2..], "on")?;
                i += 1;
            }
            knob if knob.starts_with("--") => {
                let v = value(i, flag)?;
                ask.config.set(&knob[2..], &v).map_err(|e| format!("{knob}: {e}"))?;
                ask.seeded |= knob == "--seed";
                i += 2;
            }
            other => return Err(format!("\"{other}\"?\n{USAGE}")),
        }
    }
    Ok(ask)
}

fn make(batch: bool, args: &[String]) -> Result<ExitCode, String> {
    let mut ask = parse(args)?;
    let out = ask.out.clone().ok_or("--out DIR is needed")?;
    let units = read(&ask.units)?;
    let template = ask.units.display().to_string();
    if !batch {
        if !ask.seeded {
            // A seed from the clock, said, so the map can be made again.
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos());
            ask.config.seed = (now % 1_000_000_007) as u64;
        }
        println!("seed {}", ask.config.seed);
        let made = generate(&ask.config, &units, &template)?;
        let (_, summary) = write(&made, &out, ask.preview, ask.layers)?;
        println!("{summary}");
        println!("wrote {}", out.display());
        // A map no try made pass: written all the same, to look at, and
        // what it fails said.
        for f in &made.failures {
            println!("FAILS: {f}");
        }
        return Ok(if made.failures.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE });
    }
    let (a, b) = ask.seeds.ok_or("--seeds A..B is needed")?;
    let mut sheet: Vec<(u64, Image)> = Vec::new();
    let mut lines = String::new();
    let (mut failing, mut tries, started) = (0, 0, std::time::Instant::now());
    for seed in a..=b {
        let mut cfg = ask.config.clone();
        cfg.seed = seed;
        let made = generate(&cfg, &units, &template)?;
        let dir = out.join(format!("seed-{seed}"));
        let (img, summary) = write(&made, &dir, true, ask.layers)?;
        lines.push_str(&format!("seed {seed}: {summary}\n"));
        for f in &made.failures {
            lines.push_str(&format!("  FAILS: {f}\n"));
        }
        failing += usize::from(!made.failures.is_empty());
        tries += made.attempts;
        sheet.push((seed, img));
    }
    let n = (b - a).saturating_add(1);
    lines.push_str(&format!(
        "{n} maps, {failing} failing; {:.1} tries and {:.2} s a map\n",
        f64::from(tries) / n as f64,
        started.elapsed().as_secs_f64() / n as f64
    ));
    if ask.sheet {
        let columns = (sheet.len() as f64).sqrt().ceil() as usize;
        let img = preview::sheet(&sheet, columns, 400);
        std::fs::write(out.join("sheet.png"), img.png()).map_err(|e| e.to_string())?;
        std::fs::write(out.join("sheet.txt"), &lines).map_err(|e| e.to_string())?;
    }
    print!("{lines}");
    Ok(if failing == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

/// Write a map's directory; its preview and a line about it.
fn write(made: &Generated, dir: &Path, picture: bool, layers: bool) -> Result<(Image, String), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let put = |name: &str, bytes: &[u8]| std::fs::write(dir.join(name), bytes).map_err(|e| format!("{name}: {e}"));
    put("terrain.map", made.terrain_text().as_bytes())?;
    put("cities.txt", made.cities_text().as_bytes())?;
    put("units.txt", made.units.as_bytes())?;
    put("mapgen.txt", made.config_text().as_bytes())?;
    let map = made.map()?;
    let stats = Stats::of(&map);
    let metrics = score::all(&made.config, &made.plan, &stats);
    let misses: Vec<&str> = metrics.iter().filter(|m| !m.ok()).map(|m| m.name.as_str()).collect();
    let tries = if made.attempts > 1 {
        format!(" (made from seed {}, try {})", made.config.seed, made.attempts)
    } else {
        String::new()
    };
    let summary = format!(
        "score {:.2}{tries}{}",
        score::score(&metrics),
        if misses.is_empty() { String::new() } else { format!("; misses {}", misses.join(", ")) }
    );
    let fair: Vec<String> = made
        .state
        .fairness
        .iter()
        .map(|f| {
            format!("  {:<56} {:>6.2}  (at most {})  {}", f.name, f.value, f.limit, if f.ok() { "ok" } else { "MISS" })
        })
        .collect();
    let unfair: Vec<&str> = made.state.fairness.iter().filter(|f| !f.ok()).map(|f| f.name.as_str()).collect();
    let summary = if unfair.is_empty() { summary } else { format!("{summary}; unfair: {}", unfair.join(", ")) };
    let fails = if made.failures.is_empty() {
        "  none\n".to_string()
    } else {
        made.failures.iter().map(|f| format!("  {f}\n")).collect()
    };
    let text = format!(
        "{}\nthe targets:\n{}\nfairness:\n{}\n\nside by side:\n{}\nthe hard checks failed:\n{fails}",
        stats.report(),
        score::table(&metrics),
        fair.join("\n"),
        made.sides_table()
    );
    put("stats.txt", text.as_bytes())?;
    let img = preview::preview(&map, PREVIEW, &made.city_marks(), Some(&made.cells()));
    if picture {
        put("preview.png", &img.png())?;
    }
    if layers {
        let dir = dir.join("layers");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let g = &made.state;
        for (name, grid) in [("elevation", &g.elevation), ("moisture", &g.moisture), ("ridge", &g.ridge)] {
            let png = preview::layer(grid, PREVIEW).png();
            std::fs::write(dir.join(format!("{name}.png")), png).map_err(|e| e.to_string())?;
        }
    }
    Ok((img, summary))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(args: &[&str]) -> Result<Ask, String> {
        parse(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    /// A seed is the map's when a flag, a config or a preset's file gives
    /// one; else the clock's. A preset starts the knobs afresh, its seed too.
    #[test]
    fn the_seed_given_is_the_one_used() {
        let dir = std::env::temp_dir().join(format!("mapgen-args-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (with, without) = (dir.join("with.txt"), dir.join("without.txt"));
        std::fs::write(&with, "# my preset\nseed 77   # this one\nsides 2\n").unwrap();
        std::fs::write(&without, "# seed 5, once\nsides 3\n").unwrap();
        let path = |p: &PathBuf| p.display().to_string();
        let a = ask(&["--preset", &path(&with)]).unwrap();
        assert!(a.seeded && a.config.seed == 77 && a.config.sides == 2);
        let a = ask(&["--seed", "9", "--preset", &path(&without)]).unwrap();
        assert!(!a.seeded, "the seed before the preset is gone with the knobs");
        let a = ask(&["--seed", "9", "--preset", "classic"]).unwrap();
        assert!(!a.seeded);
        let a = ask(&["--preset", "classic", "--config", &path(&with)]).unwrap();
        assert!(a.seeded && a.config.seed == 77);
        let a = ask(&["--config", &path(&without)]).unwrap();
        assert!(!a.seeded, "a seed in a comment is none");
        let a = ask(&["--preset", "classic", "--seed", "4"]).unwrap();
        assert!(a.seeded && a.config.seed == 4);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_batch_of_seeds_runs_up() {
        assert_eq!(ask(&["--seeds", "3..5"]).unwrap().seeds, Some((3, 5)));
        assert_eq!(ask(&["--seeds", "4..4"]).unwrap().seeds, Some((4, 4)));
        assert!(ask(&["--seeds", "5..2"]).unwrap_err().contains("B is less than A"));
        assert!(ask(&["--seeds", "5"]).is_err());
    }
}
