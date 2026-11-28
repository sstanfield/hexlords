//! The person's settings that are no game's own, kept in a small text file
//! beside the saved games (`platform::saves_dir`; a browser has no files,
//! and keeps them for the page's life only): a line each, a key and its
//! value. The interface's size (`ui-scale 150`, the Options window's; the
//! owner's word, 2026-11-24, small high resolution screens under Linux);
//! and the name of the set of a map's pictures last chosen on the new game
//! screen (`pictures NATO Icons`: the rest of the line), for the next map
//! that has a set of that name. A line this version does not know is passed
//! over.

use std::path::Path;

use crate::files;

/// The file's name, in the directory of saved games.
pub const FILE: &str = "settings.txt";

/// The value of `key` kept in `dir`'s settings (the rest of its line), if
/// it is there.
fn value(dir: &Path, key: &str) -> Option<String> {
    let text = files::read_to_string(&dir.join(FILE)).ok()?;
    text.lines().find_map(|line| {
        let (k, v) = line.trim().split_once(char::is_whitespace)?;
        (k == key).then(|| v.trim().to_string()).filter(|v| !v.is_empty())
    })
}

/// Keep `value` as `key`'s in `dir`'s settings (the file made, or its line
/// written again; the lines it does not know are kept, for the version that
/// does).
fn keep(dir: &Path, key: &str, value: &str) -> Result<(), String> {
    let path = dir.join(FILE);
    let old = files::read_to_string(&path).unwrap_or_default();
    let mut text: String = old
        .lines()
        .filter(|line| line.split_whitespace().next() != Some(key))
        .map(|line| format!("{line}\n"))
        .collect();
    text.push_str(&format!("{key} {value}\n"));
    files::write_whole(&path, text.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))
}

/// The interface's size kept in `dir`'s settings, if it is there and a
/// size (`app::parse_ui_scale`).
pub fn ui_scale(dir: &Path) -> Option<u32> {
    value(dir, "ui-scale").and_then(|value| crate::app::parse_ui_scale(&value).ok())
}

/// Keep the interface's size in `dir`'s settings.
pub fn set_ui_scale(dir: &Path, percent: u32) -> Result<(), String> {
    keep(dir, "ui-scale", &percent.to_string())
}

/// The name of the set of pictures last chosen, kept in `dir`'s settings.
pub fn pictures(dir: &Path) -> Option<String> {
    value(dir, "pictures")
}

/// Keep the name of the set of pictures chosen in `dir`'s settings (one
/// line: a name is the rest of it).
pub fn set_pictures(dir: &Path, name: &str) -> Result<(), String> {
    let name = name.lines().next().unwrap_or("").trim();
    keep(dir, "pictures", name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_interface_size_is_kept_and_read_back() {
        let dir = std::env::temp_dir().join(format!("hexlords-settings-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(ui_scale(&dir), None, "no file: none");
        set_ui_scale(&dir, 150).unwrap();
        assert_eq!(ui_scale(&dir), Some(150));
        std::fs::write(dir.join(FILE), "colour blue\nui-scale 175\n").unwrap();
        assert_eq!(ui_scale(&dir), Some(175), "a line it does not know is passed over");
        set_ui_scale(&dir, 125).unwrap();
        let text = std::fs::read_to_string(dir.join(FILE)).unwrap();
        assert_eq!(text, "colour blue\nui-scale 125\n", "and kept");
        std::fs::write(dir.join(FILE), "ui-scale big\n").unwrap();
        assert_eq!(ui_scale(&dir), None, "no size: none");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_pictures_chosen_are_kept_by_name_and_read_back() {
        let dir = std::env::temp_dir().join(format!("hexlords-settings-pictures-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(pictures(&dir), None, "no file: none");
        set_ui_scale(&dir, 150).unwrap();
        set_pictures(&dir, "NATO Icons").unwrap();
        assert_eq!(pictures(&dir).as_deref(), Some("NATO Icons"), "a name with a space");
        assert_eq!(ui_scale(&dir), Some(150), "and the size stays");
        set_pictures(&dir, "Pictures").unwrap();
        let text = std::fs::read_to_string(dir.join(FILE)).unwrap();
        assert_eq!(text, "ui-scale 150\npictures Pictures\n", "one line each");
        std::fs::write(dir.join(FILE), "pictures   \nui-scale 100\n").unwrap();
        assert_eq!(pictures(&dir), None, "no name: none");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
