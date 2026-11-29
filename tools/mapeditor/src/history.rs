//! What the editor did to the terrain and the roads, and to the units and the
//! cities, so that it can be undone. A step is everything one gesture
//! changed: a drag of the brush, a fill, a key; or an edit of the records
//! (`records`), kept as the texts of `units.txt` and `cities.txt` before and
//! after it.

use hexlords::state::{Hex, Map, TileType};

/// How many steps are remembered. Older ones are forgotten.
pub const MAX_STEPS: usize = 200;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
struct Change {
    hex: Hex,
    /// The tile's terrain, and whether it has a road.
    before: (TileType, bool),
    after: (TileType, bool),
}

/// The texts of `units.txt` and `cities.txt`.
pub type Texts = (String, String);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    Tiles(Vec<Change>),
    /// An edit of the records, and the tiles it changed with it (a city
    /// moved: its old hex and its new one).
    Records {
        before: Texts,
        after: Texts,
        tiles: Vec<Change>,
    },
}

/// What an undo or a redo did: so many tiles changed, or the records are
/// these texts now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Undone {
    Tiles(usize),
    Records(Texts),
}

#[derive(Default)]
pub struct History {
    /// The steps that can be undone, oldest first, each with when it was
    /// done (`stamp`).
    done: Vec<(u64, Step)>,
    /// The steps that were undone and can be done again, oldest undo first.
    undone: Vec<Step>,
    /// The step in the making.
    open: Vec<Change>,
    /// The next stamp: what was done later has a greater one.
    next: u64,
}

impl History {
    pub fn new() -> History {
        History::default()
    }

    /// Change a tile's terrain as part of the step in the making; a road on it
    /// stays. False if the tile has that terrain already, or the hex is off the
    /// map.
    pub fn set(&mut self, map: &mut Map, hex: Hex, kind: TileType) -> bool {
        let Some(road) = map.tile(hex).map(|t| t.road) else { return false };
        self.put(map, hex, (kind, road))
    }

    /// Lay a road on a tile or take it away, as part of the step in the
    /// making. False if nothing changed.
    pub fn set_road(&mut self, map: &mut Map, hex: Hex, road: bool) -> bool {
        let Some(kind) = map.tile(hex).map(|t| t.kind) else { return false };
        self.put(map, hex, (kind, road))
    }

    fn put(&mut self, map: &mut Map, hex: Hex, after: (TileType, bool)) -> bool {
        let Some(before) = map.tile(hex).map(|t| (t.kind, t.road)) else { return false };
        if before == after {
            return false;
        }
        write(map, hex, after);
        self.open.push(Change { hex, before, after });
        true
    }

    /// The gesture is over: what it changed becomes one step. Returns how many
    /// tiles that is; a gesture that changed nothing leaves no step.
    pub fn commit(&mut self) -> usize {
        let step = std::mem::take(&mut self.open);
        let tiles = step.len();
        if tiles > 0 {
            self.push(Step::Tiles(step));
        }
        tiles
    }

    /// The records were edited: from the texts `before` to `after`, a step
    /// of its own (after the one in the making).
    pub fn records(&mut self, before: Texts, after: Texts) {
        self.commit();
        if before != after {
            self.push(Step::Records { before, after, tiles: Vec::new() });
        }
    }

    /// The records were edited, and the tiles changed since the last step
    /// (`set`) with them: one step of the two.
    pub fn records_with_tiles(&mut self, before: Texts, after: Texts) {
        let tiles = std::mem::take(&mut self.open);
        if before != after || !tiles.is_empty() {
            self.push(Step::Records { before, after, tiles });
        }
    }

    /// Take back the tiles changed since the last step, and forget them (an
    /// edit that was not kept).
    pub fn discard(&mut self, map: &mut Map) {
        for change in std::mem::take(&mut self.open).iter().rev() {
            write(map, change.hex, change.before);
        }
    }

    /// A stamp for something done now, which is newer than every step done
    /// before (the editor's drafts, which are not steps, are ordered among
    /// them by it).
    pub fn stamp(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// The stamp of the newest step that Undo would take back: the one in
    /// the making is newer than anything.
    pub fn newest(&self) -> Option<u64> {
        if !self.open.is_empty() {
            return Some(u64::MAX);
        }
        self.done.last().map(|(stamp, _)| *stamp)
    }

    fn push(&mut self, step: Step) {
        let stamp = self.stamp();
        self.done.push((stamp, step));
        if self.done.len() > MAX_STEPS {
            self.done.remove(0);
        }
        // A new step leaves nothing to do again.
        self.undone.clear();
    }

    /// Take back the last step (the one in the making first, if there is one).
    /// Says what it did, or `None` if there is nothing to undo.
    pub fn undo(&mut self, map: &mut Map) -> Option<Undone> {
        self.commit();
        let (_, step) = self.done.pop()?;
        let undone = match &step {
            Step::Tiles(changes) => {
                // Backwards: a gesture may have changed a tile more than once.
                for change in changes.iter().rev() {
                    write(map, change.hex, change.before);
                }
                Undone::Tiles(changes.len())
            }
            Step::Records { before, tiles, .. } => {
                for change in tiles.iter().rev() {
                    write(map, change.hex, change.before);
                }
                Undone::Records(before.clone())
            }
        };
        self.undone.push(step);
        Some(undone)
    }

    /// Do the step that was last undone again.
    pub fn redo(&mut self, map: &mut Map) -> Option<Undone> {
        if !self.open.is_empty() {
            return None; // a step in the making is a new step
        }
        let step = self.undone.pop()?;
        let redone = match &step {
            Step::Tiles(changes) => {
                for change in changes {
                    write(map, change.hex, change.after);
                }
                Undone::Tiles(changes.len())
            }
            Step::Records { after, tiles, .. } => {
                for change in tiles {
                    write(map, change.hex, change.after);
                }
                Undone::Records(after.clone())
            }
        };
        // (Done again now: newer than what was done since it was undone.)
        let stamp = self.stamp();
        self.done.push((stamp, step));
        Some(redone)
    }

    /// Forget everything (another map was opened).
    pub fn clear(&mut self) {
        *self = History::default();
    }

    pub fn can_undo(&self) -> bool {
        !self.done.is_empty() || !self.open.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty() && self.open.is_empty()
    }
}

/// Give a tile a terrain and a road, or none.
fn write(map: &mut Map, hex: Hex, (kind, road): (TileType, bool)) {
    if let Some(tile) = map.tile_mut(hex) {
        (tile.kind, tile.road) = (kind, road);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map() -> Map {
        Map::new(20, 20, TileType::Grass).unwrap()
    }

    fn kind(map: &Map, row: u16, col: u16) -> TileType {
        map.tile(Hex::new(row, col)).unwrap().kind
    }

    #[test]
    fn a_step_is_undone_and_redone_as_a_whole() {
        let (mut m, mut h) = (map(), History::new());
        assert!(h.set(&mut m, Hex::new(1, 1), TileType::Water));
        assert!(h.set(&mut m, Hex::new(1, 2), TileType::Water));
        assert!(!h.set(&mut m, Hex::new(1, 2), TileType::Water), "no change, nothing recorded");
        assert!(!h.set(&mut m, Hex::new(20, 0), TileType::Water), "off the map");
        assert_eq!(h.commit(), 2);
        assert!(h.set(&mut m, Hex::new(5, 5), TileType::Hill));
        assert_eq!(h.commit(), 1);

        assert_eq!(h.undo(&mut m), Some(Undone::Tiles(1)));
        assert_eq!(kind(&m, 5, 5), TileType::Grass);
        assert_eq!(kind(&m, 1, 1), TileType::Water);
        assert_eq!(h.undo(&mut m), Some(Undone::Tiles(2)));
        assert_eq!((kind(&m, 1, 1), kind(&m, 1, 2)), (TileType::Grass, TileType::Grass));
        assert_eq!(h.undo(&mut m), None);
        assert!(!h.can_undo() && h.can_redo());

        assert_eq!(h.redo(&mut m), Some(Undone::Tiles(2)));
        assert_eq!(h.redo(&mut m), Some(Undone::Tiles(1)));
        assert_eq!(h.redo(&mut m), None);
        assert_eq!((kind(&m, 1, 1), kind(&m, 5, 5)), (TileType::Water, TileType::Hill));
    }

    #[test]
    fn a_tile_changed_twice_in_a_step_goes_back_to_what_it_was() {
        let (mut m, mut h) = (map(), History::new());
        h.set(&mut m, Hex::new(3, 3), TileType::Forest);
        h.set(&mut m, Hex::new(3, 3), TileType::Swamp);
        h.commit();
        h.undo(&mut m);
        assert_eq!(kind(&m, 3, 3), TileType::Grass);
        h.redo(&mut m);
        assert_eq!(kind(&m, 3, 3), TileType::Swamp);
    }

    #[test]
    fn a_new_step_forgets_what_was_undone() {
        let (mut m, mut h) = (map(), History::new());
        h.set(&mut m, Hex::new(1, 1), TileType::Water);
        h.commit();
        h.undo(&mut m);
        h.set(&mut m, Hex::new(2, 2), TileType::Hill);
        assert_eq!(h.redo(&mut m), None, "not while a step is in the making");
        h.commit();
        assert_eq!(h.redo(&mut m), None);
        assert_eq!(kind(&m, 1, 1), TileType::Grass);
    }

    #[test]
    fn undo_takes_the_step_in_the_making_too() {
        let (mut m, mut h) = (map(), History::new());
        h.set(&mut m, Hex::new(1, 1), TileType::Water);
        assert!(h.can_undo());
        assert_eq!(h.undo(&mut m), Some(Undone::Tiles(1)));
        assert_eq!(kind(&m, 1, 1), TileType::Grass);
    }

    #[test]
    fn an_empty_gesture_leaves_no_step_and_old_steps_are_forgotten() {
        let (mut m, mut h) = (map(), History::new());
        assert_eq!(h.commit(), 0);
        assert!(!h.can_undo());
        for i in 0..(MAX_STEPS + 5) {
            let kind = if i % 2 == 0 { TileType::Water } else { TileType::Grass };
            h.set(&mut m, Hex::new(0, 0), kind);
            h.commit();
        }
        let mut undone = 0;
        while h.undo(&mut m).is_some() {
            undone += 1;
        }
        assert_eq!(undone, MAX_STEPS);
        h.clear();
        assert!(!h.can_undo() && !h.can_redo());
    }

    #[test]
    fn stamps_order_what_was_done() {
        let (mut m, mut h) = (map(), History::new());
        assert_eq!(h.newest(), None);
        h.set(&mut m, Hex::new(1, 1), TileType::Water);
        assert_eq!(h.newest(), Some(u64::MAX), "the step in the making is the newest");
        h.commit();
        let first = h.newest().unwrap();
        let other = h.stamp();
        assert!(other > first);
        h.undo(&mut m);
        assert_eq!(h.newest(), None);
        h.redo(&mut m);
        assert!(h.newest().unwrap() > other, "done again: newer than what came between");
    }

    #[test]
    fn roads_are_laid_taken_away_and_kept_under_new_terrain() {
        let (mut m, mut h) = (map(), History::new());
        let hex = Hex::new(4, 4);
        let tile = |m: &Map| (m.tile(hex).unwrap().kind, m.tile(hex).unwrap().road);
        assert!(h.set_road(&mut m, hex, true));
        assert!(!h.set_road(&mut m, hex, true), "it has one");
        assert!(!h.set_road(&mut m, Hex::new(40, 4), true), "off the map");
        h.commit();
        // New terrain under the road: the road stays.
        assert!(h.set(&mut m, hex, TileType::Water));
        h.commit();
        assert_eq!(tile(&m), (TileType::Water, true));
        assert!(h.set_road(&mut m, hex, false));
        h.commit();
        assert_eq!(tile(&m), (TileType::Water, false));
        // And back, a step at a time.
        h.undo(&mut m);
        assert_eq!(tile(&m), (TileType::Water, true));
        h.undo(&mut m);
        assert_eq!(tile(&m), (TileType::Grass, true));
        h.undo(&mut m);
        assert_eq!(tile(&m), (TileType::Grass, false));
        h.redo(&mut m);
        h.redo(&mut m);
        assert_eq!(tile(&m), (TileType::Water, true));
    }
}
