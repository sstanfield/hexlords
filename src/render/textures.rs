//! PNG files to GPU textures: read through Turbo Ferret's resource loader, decoded
//! by Turbo Ferret's PNG decoder, uploaded clamped.
//!
//! C++: src/render/imageutils.cpp read_png_file (stb_image)

use miniquad::{
    FilterMode, MipmapFilterMode, RenderingBackend, TextureFormat, TextureId, TextureKind, TextureParams, TextureWrap,
};
use std::path::{Path, PathBuf};

use turbo_ferret::image::{Limits, png};
use turbo_ferret::{Image, ResourceLoader};

use crate::state::scenario::{self, UnitSet};

/// Read and decode a PNG file (a path relative to the asset directory) to
/// straight-alpha RGBA, top row first.
pub fn load_image(loader: &mut dyn ResourceLoader, path: &str) -> Result<Image, String> {
    let bytes = loader.load(path).map_err(|e| e.to_string())?;
    png::decode(&bytes, &Limits::DEFAULT).map_err(|e| format!("{path}: {e}"))
}

/// A set of pictures for the units, of a map's `assets/units` file
/// (`scenario::UnitSet`), its directories found: the viewer's own units are
/// drawn from `units`, the others' from `opunits` (or `units` too, if it has
/// none). Which set is the person's choice (the new game screen), and none
/// of the game's: no rule sees it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PictureSet {
    pub name: String,
    units: PathBuf,
    opunits: Option<PathBuf>,
}

/// A path inside a directory, `/` between its parts.
fn inside(dir: &Path, path: &str) -> PathBuf {
    path.split('/').fold(dir.to_path_buf(), |file, part| file.join(part))
}

impl PictureSet {
    /// The set `set` of the map whose asset directory is `map_assets`.
    pub fn new(map_assets: &Path, set: &UnitSet) -> PictureSet {
        let opunits = set.opunits.as_deref().map(|dir| inside(map_assets, dir));
        PictureSet { name: set.name.clone(), units: inside(map_assets, &set.units), opunits }
    }

    /// The directory of the viewer's own units' pictures, and of the others'.
    pub fn units(&self) -> &Path {
        &self.units
    }

    pub fn opunits(&self) -> &Path {
        self.opunits.as_deref().unwrap_or(&self.units)
    }

    /// The sets of a map's pictures (none: its `units` is a directory, or
    /// not there, or it has no assets), or what is wrong with the file.
    pub fn all_of(map_assets: Option<&Path>) -> Result<Vec<PictureSet>, String> {
        let Some(dir) = map_assets else { return Ok(Vec::new()) };
        let sets = scenario::unit_sets(dir).map_err(|e| e.to_string())?;
        Ok(sets.unwrap_or_default().iter().map(|set| PictureSet::new(dir, set)).collect())
    }

    /// Of `sets`, the one called `wanted`, else the first.
    pub fn choose(sets: &[PictureSet], wanted: Option<&str>) -> Option<PictureSet> {
        sets.iter().find(|s| Some(s.name.as_str()) == wanted).or(sets.first()).cloned()
    }

    /// The set a map's units are drawn with: the one called `wanted` if
    /// the map has it, else its first (none if it has no sets). A file of
    /// sets that cannot be read is said, and the units are drawn as if it
    /// were not there: the pictures are no reason not to play.
    pub fn for_map(map_assets: Option<&Path>, wanted: Option<&str>) -> Option<PictureSet> {
        match PictureSet::all_of(map_assets) {
            Ok(sets) => PictureSet::choose(&sets, wanted),
            Err(e) => {
                crate::platform::complain(&format!("the units' pictures: {e}"));
                None
            }
        }
    }
}

/// Where the map's pictures are looked for: a map's own asset directory first,
/// if it brought one, then the game's. So a map replaces a picture by having a
/// file of the same path (`docs/map-format.md`). With a set of the map's
/// pictures chosen ([`PictureSet`]), a unit's picture (a path in `units/`)
/// is looked for in the set's directory first.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AssetDirs {
    dirs: Vec<PathBuf>,
    set: Option<PictureSet>,
}

/// The directory a unit's `image` is in, which a set of pictures stands for.
const UNITS_PREFIX: &str = "units/";

impl AssetDirs {
    pub fn new(game: &Path, map: Option<&Path>) -> AssetDirs {
        AssetDirs { dirs: map.into_iter().chain([game]).map(Path::to_path_buf).collect(), set: None }
    }

    /// The same, the units drawn with `set` (none: as the directories have
    /// them).
    pub fn with_set(self, set: Option<&PictureSet>) -> AssetDirs {
        AssetDirs { set: set.cloned(), ..self }
    }

    /// The set of pictures the units are drawn with, if one is chosen.
    pub fn set(&self) -> Option<&PictureSet> {
        self.set.as_ref()
    }

    /// The file a path (relative to an asset directory, `/` between its
    /// parts) names: in the first directory that has it. A unit's picture
    /// is the viewer's own (`find_as`).
    pub fn find(&self, path: &str) -> Option<PathBuf> {
        self.find_as(path, false)
    }

    /// The file of a picture, for a unit of the viewer's (`enemy` false) or
    /// of another side's. With a set chosen, a unit's picture
    /// (`units/<name>`) is the set's: `<opunits>/<name>` for another side's
    /// (or, if that is not there, `<units>/<name>`), `<units>/<name>` for
    /// the viewer's; one the set does not have is looked for as without a
    /// set.
    pub fn find_as(&self, path: &str, enemy: bool) -> Option<PathBuf> {
        if let (Some(set), Some(name)) = (&self.set, path.strip_prefix(UNITS_PREFIX)) {
            let dirs = if enemy { vec![set.opunits(), set.units()] } else { vec![set.units()] };
            if let Some(file) = dirs.into_iter().map(|dir| inside(dir, name)).find(|f| crate::files::is_file(f)) {
                return Some(file);
            }
        }
        self.dirs.iter().map(|dir| inside(dir, path)).find(|f| crate::files::is_file(f))
    }

    /// Read and decode a PNG file to straight-alpha RGBA, top row first (a
    /// unit's picture: the viewer's own).
    pub fn image(&self, path: &str) -> Result<Image, String> {
        self.image_as(path, false).map(|(image, _)| image)
    }

    /// Read and decode a picture for a unit of the viewer's or of another
    /// side's (`find_as`), and say which file it is.
    pub fn image_as(&self, path: &str, enemy: bool) -> Result<(Image, PathBuf), String> {
        let file = self.find_as(path, enemy).ok_or_else(|| {
            let dirs: Vec<String> = self.dirs.iter().map(|d| d.display().to_string()).collect();
            format!("{path}: no such file (assets: {})", dirs.join(", "))
        })?;
        let bytes = crate::files::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let image = png::decode(&bytes, &Limits::DEFAULT).map_err(|e| format!("{}: {e}", file.display()))?;
        if image.size.w <= 0 || image.size.h <= 0 {
            return Err(format!("{}: an empty image", file.display()));
        }
        Ok((image, file))
    }

    /// Load a PNG file as a texture.
    pub fn texture(&self, ctx: &mut dyn RenderingBackend, path: &str, sampling: Sampling) -> Result<TextureId, String> {
        Ok(upload(ctx, &self.image(path)?, sampling))
    }

    /// Load a PNG file as a texture, a picture for a unit of the viewer's
    /// or of another side's (`find_as`).
    pub fn texture_as(
        &self,
        ctx: &mut dyn RenderingBackend,
        path: &str,
        sampling: Sampling,
        enemy: bool,
    ) -> Result<TextureId, String> {
        Ok(upload(ctx, &self.image_as(path, enemy)?.0, sampling))
    }
}

/// How a texture is read when it is drawn at another size than its own.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Sampling {
    /// The one nearest pixel: for pictures drawn a pixel for a pixel, and for
    /// render targets.
    Nearest,
    /// A mix of the pixels around the point, from a smaller copy of the
    /// picture when it is drawn small (mipmaps). The terrain tiles: a hex is
    /// anything from 16 to 215 pixels wide, and a 256 pixel tile read one
    /// pixel at a time shimmers when it is drawn small.
    ///
    /// A picture read this way should have no transparency next to what is
    /// drawn of it: the mix would take the nothing in.
    Smooth,
}

/// The parameters of a texture: RGBA, clamped, read as `sampling` says.
pub fn sampled_params(width: u32, height: u32, sampling: Sampling) -> TextureParams {
    let (filter, mipmap_filter) = match sampling {
        Sampling::Nearest => (FilterMode::Nearest, MipmapFilterMode::None),
        Sampling::Smooth => (FilterMode::Linear, MipmapFilterMode::Linear),
    };
    TextureParams {
        kind: TextureKind::Texture2D,
        format: TextureFormat::RGBA8,
        wrap: TextureWrap::Clamp,
        min_filter: filter,
        mag_filter: filter,
        mipmap_filter,
        width,
        height,
        allocate_mipmaps: sampling == Sampling::Smooth,
        sample_count: 1,
    }
}

/// The parameters of a texture without mipmaps, read by the nearest pixel:
/// what the render targets are made with.
pub fn texture_params(width: u32, height: u32) -> TextureParams {
    sampled_params(width, height, Sampling::Nearest)
}

/// Upload an image. Its first row is the texture's v = 0, as in the C++.
pub fn upload(ctx: &mut dyn RenderingBackend, image: &Image, sampling: Sampling) -> TextureId {
    let params = sampled_params(image.size.w as u32, image.size.h as u32, sampling);
    let texture = ctx.new_texture_from_data_and_format(&image.rgba, params);
    if sampling == Sampling::Smooth {
        ctx.texture_generate_mipmaps(texture);
    }
    texture
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::tile_image;
    use crate::state::TileType;
    use turbo_ferret::FsLoader;

    fn loader() -> FsLoader {
        FsLoader::new(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets"))
    }

    /// The others' stacks' pictures are the game's unless the map, or the
    /// set of its pictures chosen, has its own (a set's others' first).
    #[test]
    fn a_map_or_its_set_has_its_own_banners() {
        let game = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        let map = std::env::temp_dir().join(format!("hexlords-banners-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&map);
        for dir in ["units", "ours", "theirs"] {
            std::fs::create_dir_all(map.join(dir)).unwrap();
        }
        let banner = "units/banner_blue.png";
        let dirs = AssetDirs::new(&game, Some(&map));
        assert_eq!(dirs.find_as(banner, true), Some(game.join("units").join("banner_blue.png")), "the game's");
        std::fs::write(map.join("units/banner_blue.png"), b"x").unwrap();
        assert_eq!(dirs.find_as(banner, true), Some(map.join("units").join("banner_blue.png")), "the map's");
        let set = UnitSet {
            line: 1,
            name: "Mine".to_string(),
            units: "ours".to_string(),
            opunits: Some("theirs".to_string()),
        };
        let dirs = dirs.with_set(Some(&PictureSet::new(&map, &set)));
        assert_eq!(dirs.find_as(banner, true), Some(map.join("units").join("banner_blue.png")), "not in the set");
        std::fs::write(map.join("ours/banner_blue.png"), b"x").unwrap();
        assert_eq!(dirs.find_as(banner, true), Some(map.join("ours").join("banner_blue.png")), "the set's");
        std::fs::write(map.join("theirs/banner_blue.png"), b"x").unwrap();
        assert_eq!(dirs.find_as(banner, true), Some(map.join("theirs").join("banner_blue.png")), "its others' first");
        let _ = std::fs::remove_dir_all(&map);
    }

    #[test]
    fn every_tile_and_the_unit_decode() {
        let mut loader = loader();
        let tiles = TileType::ALL.into_iter().map(|kind| (tile_image(kind), 256));
        for (path, size) in tiles.chain([("units/default_unit.png".to_string(), 64)]) {
            let image = load_image(&mut loader, &path).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!((image.size.w, image.size.h), (size, size), "{path}");
            assert_eq!(image.rgba.len(), (size * size * 4) as usize, "{path}");
        }
    }

    #[test]
    fn the_unit_image_is_partly_transparent_and_tiles_are_not() {
        let mut loader = loader();
        let unit = load_image(&mut loader, "units/default_unit.png").unwrap();
        let alphas = |image: &Image| image.rgba.chunks(4).map(|p| p[3]).collect::<Vec<u8>>();
        assert!(alphas(&unit).contains(&0), "the unit is drawn over the terrain");
        assert!(alphas(&unit).contains(&255));
        // The tiles are scaled smoothly, which mixes a pixel with its
        // neighbours: there must be no nothing among them, not even outside
        // the hex. And their smaller copies need sides that halve evenly.
        for kind in TileType::ALL {
            let tile = load_image(&mut loader, &tile_image(kind)).unwrap();
            assert!(alphas(&tile).iter().all(|&a| a == 255), "{kind:?} has transparent pixels");
            assert!((tile.size.w as u32).is_power_of_two() && tile.size.w == tile.size.h, "{kind:?}");
        }
    }

    #[test]
    fn tiles_are_scaled_smoothly_and_the_rest_by_the_nearest_pixel() {
        let smooth = sampled_params(256, 256, Sampling::Smooth);
        assert_eq!((smooth.min_filter, smooth.mag_filter), (FilterMode::Linear, FilterMode::Linear));
        assert_eq!(smooth.mipmap_filter, MipmapFilterMode::Linear);
        assert!(smooth.allocate_mipmaps);
        let nearest = texture_params(100, 60);
        assert_eq!((nearest.min_filter, nearest.mag_filter), (FilterMode::Nearest, FilterMode::Nearest));
        assert_eq!(nearest.mipmap_filter, MipmapFilterMode::None);
        assert!(!nearest.allocate_mipmaps);
        assert_eq!((nearest.width, nearest.height), (100, 60));
    }

    #[test]
    fn a_missing_or_broken_file_is_an_error_that_names_it() {
        let mut loader = loader();
        let err = load_image(&mut loader, "tiles/no_such_tile.png").unwrap_err();
        assert!(err.contains("no_such_tile.png"), "{err}");
        // Not a PNG.
        let err = load_image(&mut loader, "skin/skin.tb.txt").unwrap_err();
        assert!(err.contains("skin.tb.txt"), "{err}");
    }

    #[test]
    fn a_maps_own_pictures_come_before_the_games() {
        let game = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        let own = std::env::temp_dir().join(format!("hexlords-assets-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&own);
        std::fs::create_dir_all(own.join("units")).unwrap();
        // The map's "militia" is the game's water tile.
        std::fs::copy(game.join("tiles/water_tile.png"), own.join("units/militia.png")).unwrap();

        let plain = AssetDirs::new(&game, None);
        let with_map = AssetDirs::new(&game, Some(&own));
        assert_ne!(plain, with_map);
        assert_eq!(plain.find("units/militia.png"), Some(game.join("units/militia.png")));
        assert_eq!(with_map.find("units/militia.png"), Some(own.join("units/militia.png")));
        assert_eq!(plain.image("units/militia.png").unwrap().size.w, 128);
        assert_eq!(with_map.image("units/militia.png").unwrap().size.w, 256);
        // What the map does not have is the game's.
        assert_eq!(with_map.find("tiles/grass_tile.png"), Some(game.join("tiles/grass_tile.png")));
        assert_eq!(with_map.find("units/none.png"), None);
        let e = with_map.image("units/none.png").unwrap_err();
        assert!(e.starts_with("units/none.png: no such file"), "{e}");
        let e = plain.image("layouts/main.tb.txt").unwrap_err();
        assert!(e.contains("main.tb.txt"), "{e}");
        std::fs::remove_dir_all(&own).unwrap();
    }

    #[test]
    fn a_set_of_pictures_draws_the_viewers_units_and_the_others_apart() {
        let game = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        let own = std::env::temp_dir().join(format!("hexlords-picture-sets-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&own);
        for dir in ["signs", "nato/ours", "nato/theirs"] {
            std::fs::create_dir_all(own.join(dir)).unwrap();
        }
        let copy = |from: &str, to: &str| std::fs::copy(game.join(from), own.join(to)).unwrap();
        copy("units/militia.png", "signs/militia.png");
        copy("units/militia.png", "nato/ours/militia.png");
        copy("units/militia.png", "nato/theirs/militia.png");
        // (The cavalry only friendly, in the NATO set.)
        copy("units/cavalry.png", "nato/ours/cavalry.png");
        std::fs::write(
            own.join("units"),
            "set Signs\n  units signs/\nset NATO\n  units nato/ours/\n  opunits nato/theirs/\n",
        )
        .unwrap();

        let sets = PictureSet::all_of(Some(&own)).unwrap();
        assert_eq!(sets.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Signs", "NATO"]);
        assert_eq!(PictureSet::choose(&sets, Some("NATO")), Some(sets[1].clone()));
        assert_eq!(PictureSet::choose(&sets, Some("Gone")), Some(sets[0].clone()), "not there: the first");
        assert_eq!(PictureSet::choose(&sets, None), Some(sets[0].clone()));
        assert_eq!(PictureSet::choose(&[], Some("NATO")), None);
        assert_eq!(PictureSet::for_map(Some(&own), Some("NATO")).map(|s| s.name), Some("NATO".to_string()));

        let plain = AssetDirs::new(&game, Some(&own));
        let signs = plain.clone().with_set(Some(&sets[0]));
        let nato = plain.clone().with_set(Some(&sets[1]));
        assert_ne!(signs, nato, "a renderer takes its pictures again when the set changes");
        assert_eq!(nato.set().map(|s| s.name.as_str()), Some("NATO"));
        // Ours and theirs.
        assert_eq!(nato.find_as("units/militia.png", false), Some(own.join("nato/ours/militia.png")));
        assert_eq!(nato.find_as("units/militia.png", true), Some(own.join("nato/theirs/militia.png")));
        assert_eq!(nato.find("units/militia.png"), Some(own.join("nato/ours/militia.png")), "find: ours");
        let (_, file) = nato.image_as("units/militia.png", true).unwrap();
        assert_eq!(file, own.join("nato/theirs/militia.png"));
        // Theirs not in the set: ours; neither: the game's.
        assert_eq!(nato.find_as("units/cavalry.png", true), Some(own.join("nato/ours/cavalry.png")));
        assert_eq!(nato.find_as("units/archers.png", true), Some(game.join("units/archers.png")));
        // A set without opunits draws the others as ours.
        assert_eq!(signs.find_as("units/militia.png", true), Some(own.join("signs/militia.png")));
        // Only a unit's picture is the set's.
        assert_eq!(nato.find("tiles/grass_tile.png"), Some(game.join("tiles/grass_tile.png")));
        // No set: as ever (the map's units are a file, so the game's).
        assert_eq!(plain.find_as("units/militia.png", true), Some(game.join("units/militia.png")));
        assert_eq!(plain.set(), None);

        // A map whose units are a directory, or that has no assets, has no sets.
        std::fs::remove_file(own.join("units")).unwrap();
        std::fs::create_dir_all(own.join("units")).unwrap();
        assert_eq!(PictureSet::all_of(Some(&own)), Ok(Vec::new()));
        assert_eq!(PictureSet::all_of(None), Ok(Vec::new()));
        assert_eq!(PictureSet::for_map(Some(&own), Some("NATO")), None);
        std::fs::remove_dir_all(&own).unwrap();
        // A file that cannot be read is an error, and no set.
        std::fs::create_dir_all(&own).unwrap();
        std::fs::write(own.join("units"), "set NATO\n").unwrap();
        assert!(PictureSet::all_of(Some(&own)).unwrap_err().contains("NATO has no \"units\""));
        assert_eq!(PictureSet::for_map(Some(&own), None), None);
        std::fs::remove_dir_all(&own).unwrap();
    }
}
