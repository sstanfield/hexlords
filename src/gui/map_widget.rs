//! The main map's widget: layout, focus and input. It draws nothing (the host
//! draws the map into its rectangle before the UI is painted) and holds no game
//! state: it records what the player did, and the session applies it.
//!
//! C++: src/gui/mapwidget.cpp MapWidget, src/gui/glwidget.cpp GLWidget

use turbo_ferret::{Ctx, Event, EventKind, Modifiers, Point, Size, SpecialKey, Widget};

/// A key the map acts on.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum MapKey {
    Left,
    Right,
    Up,
    Down,
    /// Enter: choose the hex under the cursor.
    Enter,
    /// Shift+Enter: the same, as Shift+click (a stop on a route, in the game).
    ShiftEnter,
    /// Esc: close what is open over the map (the help).
    Esc,
    /// `-` (the digits are the game's rally points: the owner's word,
    /// 2026-11-24; before, 1 and 2 zoomed)
    ZoomOut,
    /// `=`, or `+`
    ZoomIn,
    /// Tab and Shift+Tab, Delete (or Backspace): the map does nothing with
    /// them; a panel over it does (the production panel's areas, its
    /// queue's item out).
    Tab,
    BackTab,
    Delete,
}

/// Something the player did on the map. Points are in pixels from the top left
/// corner of the map area (the widget inside its padding), whose size comes
/// along, so that the receiver can turn them into hexes.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum MapCommand {
    /// The pointer moved over the map, or anywhere while the button that went
    /// down on the map is held (the point may then be outside the area).
    Hover(Point, Size),
    /// The button went down on the map. Until `Release`, the `Hover`s are a drag.
    Press(Point, Size),
    /// The button came up again, or the press ended some other way.
    Release,
    /// A click (press and release) on the map. It comes after its `Release`.
    /// True if Shift was held (in the game, a stop on a route).
    Click(Point, Size, bool),
    Key(MapKey),
    /// Move the main map by so many pixels, with the pointer: a drag, made
    /// of the `Hover`s by `MapScreen` where a drag moves the map
    /// (`MapScreen::set_drag_pans`). The widget never records one.
    Pan(i32, i32),
}

#[derive(Default)]
pub struct MapWidget {
    commands: Vec<MapCommand>,
    /// The button is down on the map.
    pressed: bool,
}

impl MapWidget {
    /// The commands recorded since the last call, oldest first.
    pub fn take_commands(&mut self) -> Vec<MapCommand> {
        std::mem::take(&mut self.commands)
    }

    /// The button is no longer down: a `Release`, if it was.
    fn release(&mut self) {
        if std::mem::take(&mut self.pressed) {
            self.commands.push(MapCommand::Release);
        }
    }

    /// An event's position relative to the map area, and that area's size.
    fn map_point(cx: &Ctx, ev: &Event) -> (Point, Size) {
        let area = cx.padding_rect(cx.this());
        (ev.pos - area.origin(), area.size())
    }
}

impl Widget for MapWidget {
    fn type_name(&self) -> &'static str {
        "MapWidget"
    }

    /// It consumes the keys it acts on, down and up. C++: MapWidget::OnEvent
    fn on_event(&mut self, cx: &mut Ctx, ev: &Event) -> bool {
        match ev.kind {
            EventKind::PointerMove => {
                let (p, size) = Self::map_point(cx, ev);
                self.commands.push(MapCommand::Hover(p, size));
                false
            }
            EventKind::PointerDown => {
                let (p, size) = Self::map_point(cx, ev);
                self.pressed = true;
                self.commands.push(MapCommand::Press(p, size));
                false
            }
            EventKind::PointerUp => {
                self.release();
                false
            }
            EventKind::Click => {
                let (p, size) = Self::map_point(cx, ev);
                self.commands.push(MapCommand::Click(p, size, ev.mods.contains(Modifiers::SHIFT)));
                true
            }
            EventKind::KeyDown => {
                let key = match (ev.special, ev.key) {
                    (SpecialKey::Left, _) => MapKey::Left,
                    (SpecialKey::Right, _) => MapKey::Right,
                    (SpecialKey::Up, _) => MapKey::Up,
                    (SpecialKey::Down, _) => MapKey::Down,
                    (SpecialKey::Enter, _) if ev.mods.contains(Modifiers::SHIFT) => MapKey::ShiftEnter,
                    (SpecialKey::Enter, _) => MapKey::Enter,
                    (SpecialKey::Esc, _) => MapKey::Esc,
                    (SpecialKey::None, Some('-')) => MapKey::ZoomOut,
                    (SpecialKey::None, Some('=' | '+')) => MapKey::ZoomIn,
                    (SpecialKey::Tab, _) if ev.mods.contains(Modifiers::SHIFT) => MapKey::BackTab,
                    (SpecialKey::Tab, _) => MapKey::Tab,
                    (SpecialKey::Delete | SpecialKey::Backspace, _) => MapKey::Delete,
                    _ => return false,
                };
                self.commands.push(MapCommand::Key(key));
                true
            }
            // The releases of the keys used on the way down.
            EventKind::KeyUp => is_map_key(ev.special),
            _ => false,
        }
    }

    /// The press ended some other way (the window lost the focus, say).
    fn on_capture_changed(&mut self, _cx: &mut Ctx, captured: bool) {
        if !captured {
            self.release();
        }
    }
}

/// The special keys the map takes: the arrows, Esc and Enter, Tab and
/// Delete.
fn is_map_key(key: SpecialKey) -> bool {
    use SpecialKey as S;
    matches!(key, S::Left | S::Up | S::Right | S::Down | S::Esc | S::Enter | S::Tab | S::Delete | S::Backspace)
}
