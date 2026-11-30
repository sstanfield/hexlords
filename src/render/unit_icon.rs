//! The panels' small pictures: a coin for the treasury ([`coin_icon`]), a
//! city by the count of the side's cities ([`city_icon`]), and
//! a unit's icon: its kind's picture as large as the icon is, a ribbon
//! across its corner for a veteran or an elite (the owner's word,
//! 2026-11-29: "ditch the circle and give all the space possible to the unit
//! icon ... For veteran and elite use a small silver ribbon in corner for vet
//! and/or a gold for elite"); a stack is of one side, which the panels say
//! once, not on each icon. Drawn on
//! the CPU into the pixels of the size the panel shows, so the UI only copies
//! it (Turbo Ferret's images are not scaled smoothly).
//!
//! Not a port: the C++ had no panels.

use turbo_ferret::{Image, Size};

use super::map_renderer::{DISC_RADIUS, DISC_RING, ELITE_RING, RING_COLOR, VETERAN_RING, side_color};
use crate::state::Side;

/// How much of the icon the drawn part of the picture spans, across its
/// longer side (a sliver of room, so that it does not touch the box).
const PICTURE_FILL: f32 = 0.96;
/// A pixel of the picture with less alpha than this is not part of what is drawn.
const DRAWN: u8 = 8;
/// Samples taken across and down each pixel of the icon.
const SAMPLES: usize = 4;

/// A pixel of the icon, color premultiplied by alpha.
type Premul = [f32; 4];

/// The part of a picture that is drawn (its pixels that are not nearly
/// transparent): the middle of the box around them, and that box's half
/// width and half height, in pixels. `None` for a picture that is all
/// transparent, or has fewer bytes than its size.
fn drawn_part(picture: &Image) -> Option<([f32; 2], [f32; 2])> {
    let (w, h) = (picture.size.w.max(0) as usize, picture.size.h.max(0) as usize);
    if picture.rgba.len() < w * h * 4 {
        return None;
    }
    let drawn = |x: usize, y: usize| picture.rgba[(y * w + x) * 4 + 3] >= DRAWN;
    let pixels = || (0..h).flat_map(move |y| (0..w).map(move |x| (x, y))).filter(|&(x, y)| drawn(x, y));
    let [left, top, right, bottom] = pixels().fold(None, |b: Option<[usize; 4]>, (x, y)| {
        Some(b.map_or([x, y, x, y], |[l, t, r, b]| [l.min(x), t.min(y), r.max(x), b.max(y)]))
    })?;
    let middle = [(left + right + 1) as f32 / 2.0, (top + bottom + 1) as f32 / 2.0];
    Some((middle, [(right + 1 - left) as f32 / 2.0, (bottom + 1 - top) as f32 / 2.0]))
}

/// The picture at a point (in pixels, from its top left corner), mixed from
/// the four pixels around it; transparent outside it.
fn sample(picture: &Image, x: f32, y: f32) -> Premul {
    let (w, h) = (picture.size.w, picture.size.h);
    let pixel = |px: i32, py: i32| -> Premul {
        if px < 0 || py < 0 || px >= w || py >= h {
            return [0.0; 4];
        }
        let i = (py as usize * w as usize + px as usize) * 4;
        let Some(p) = picture.rgba.get(i..i + 4) else { return [0.0; 4] };
        let a = f32::from(p[3]) / 255.0;
        [f32::from(p[0]) / 255.0 * a, f32::from(p[1]) / 255.0 * a, f32::from(p[2]) / 255.0 * a, a]
    };
    // Pixel centers are at half pixels.
    let (fx, fy) = (x - 0.5, y - 0.5);
    let (x0, y0) = (fx.floor(), fy.floor());
    let (tx, ty) = (fx - x0, fy - y0);
    let (x0, y0) = (x0 as i32, y0 as i32);
    let mut out = [0.0; 4];
    for (dx, dy, weight) in
        [(0, 0, (1.0 - tx) * (1.0 - ty)), (1, 0, tx * (1.0 - ty)), (0, 1, (1.0 - tx) * ty), (1, 1, tx * ty)]
    {
        let p = pixel(x0 + dx, y0 + dy);
        for (o, v) in out.iter_mut().zip(p) {
            *o += v * weight;
        }
    }
    out
}

/// The icon of a unit of `level` whose kind is drawn with `picture`, `size`
/// pixels across: the drawn part of the picture in the middle, as large as
/// fits, nothing around it; with no picture (or one with nothing drawn on
/// it), a disc of `side`'s color in the dark ring. Straight-alpha RGBA, top
/// row first.
pub fn unit_icon(picture: Option<&Image>, side: Side, level: u8, size: i32) -> Image {
    let size = size.max(0);
    let outer = size as f32 / 2.0;
    let placed = picture.and_then(|p| {
        drawn_part(p).map(|(middle, [w, h])| (p, middle, outer * PICTURE_FILL / w.max(h).max(f32::MIN_POSITIVE)))
    });
    let icon = match placed {
        Some(placed) => picture_only(placed, size),
        None => disc(side, size),
    };
    ribbon(icon, level)
}

/// `picture` alone, `size` pixels across: its point `middle` on the icon's
/// middle, `scale` icon pixels to one of its own.
fn picture_only((picture, middle, scale): (&Image, [f32; 2], f32), size: i32) -> Image {
    let n = size.max(0) as usize;
    let outer = size as f32 / 2.0;
    let mut rgba = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let mut sum = [0.0f32; 4];
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let px = x as f32 + (sx as f32 + 0.5) / SAMPLES as f32;
                    let py = y as f32 + (sy as f32 + 0.5) / SAMPLES as f32;
                    let color = sample(picture, middle[0] + (px - outer) / scale, middle[1] + (py - outer) / scale);
                    for (s, c) in sum.iter_mut().zip(color) {
                        *s += c;
                    }
                }
            }
            let count = (SAMPLES * SAMPLES) as f32;
            let alpha = sum[3] / count;
            let straight = |c: f32| if alpha > 0.0 { (c / count / alpha).clamp(0.0, 1.0) } else { 0.0 };
            let byte = |v: f32| (v * 255.0).round() as u8;
            rgba.extend([byte(straight(sum[0])), byte(straight(sum[1])), byte(straight(sum[2])), byte(alpha)]);
        }
    }
    Image { size: Size::new(size.max(0), size.max(0)), rgba }
}

/// `icon` with a ribbon across its top left corner, outlined dark: silver
/// for a veteran (level 2), gold for an elite (3 and up); as it was below.
/// Its size is the icon's height's, however wide the icon is.
pub fn ribbon(icon: Image, level: u8) -> Image {
    ribbon_from(icon, level, 0.14)
}

/// `icon` with a level's ribbon across its top left corner, `near` of its
/// height from the corner (along the diagonal, the two sides together).
fn ribbon_from(mut icon: Image, level: u8, near: f32) -> Image {
    let color = match level {
        0 | 1 => return icon,
        2 => VETERAN_RING,
        _ => ELITE_RING,
    };
    let (fill, line) = ([color[0], color[1], color[2]], [RING_COLOR[0], RING_COLOR[1], RING_COLOR[2]]);
    let s = icon.size.h.max(1) as f32;
    // Across the corner, between two lines at right angles to its diagonal.
    lay_over(&mut icon, |x, y| {
        let along = (x + y) / s - near;
        (0.0..=0.28).contains(&along).then(|| if (0.04..=0.24).contains(&along) { fill } else { line })
    });
    icon
}

/// The picture of a stack's box: `icon` (a unit's, of no level: no ribbon
/// on it) in the middle of an image `width` pixels wide (as wide as the
/// icon, if that is less), as tall as the icon, and the ribbon of `level`
/// across that image's top left corner: in the box's corner, clear of the
/// picture (the owner's word, 2026-11-30: "move them to the corner of the
/// button so they are less likely to overwrite the picture").
pub fn in_box(icon: Image, width: i32, level: u8) -> Image {
    let (w, h) = (icon.size.w.max(0), icon.size.h.max(0));
    let wide = width.max(w);
    if icon.rgba.len() < (w * h * 4) as usize {
        return icon;
    }
    let left = ((wide - w) / 2) as usize;
    let mut rgba = vec![0; (wide * h * 4) as usize];
    for (y, row) in icon.rgba.chunks_exact(w.max(1) as usize * 4).enumerate().take(h as usize) {
        let at = (y * wide as usize + left) * 4;
        rgba[at..at + row.len()].copy_from_slice(row);
    }
    // (Nearer the corner than on a square icon: the picture starts only a
    // few pixels in when the box is narrow.)
    ribbon_from(Image { size: Size::new(wide, h), rgba }, level, 0.06)
}

/// A disc of `side`'s color in the dark ring, `size` pixels across.
fn disc(side: Side, size: i32) -> Image {
    let size = size.max(0);
    let n = size as usize;
    let outer = size as f32 / 2.0;
    let (ring, width) = (RING_COLOR, DISC_RING);
    let inner = outer * DISC_RADIUS / (DISC_RADIUS + width);
    let [r, g, b] = side_color(side);

    let mut rgba = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let mut sum = [0.0f32; 4];
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let px = x as f32 + (sx as f32 + 0.5) / SAMPLES as f32;
                    let py = y as f32 + (sy as f32 + 0.5) / SAMPLES as f32;
                    let d = ((px - outer).powi(2) + (py - outer).powi(2)).sqrt();
                    if d > outer {
                        continue;
                    }
                    let color = if d > inner { [ring[0], ring[1], ring[2], 1.0] } else { [r, g, b, 1.0] };
                    for (s, c) in sum.iter_mut().zip(color) {
                        *s += c;
                    }
                }
            }
            let count = (SAMPLES * SAMPLES) as f32;
            let alpha = sum[3] / count;
            let straight = |c: f32| if alpha > 0.0 { (c / count / alpha).clamp(0.0, 1.0) } else { 0.0 };
            let byte = |v: f32| (v * 255.0).round() as u8;
            rgba.extend([byte(straight(sum[0])), byte(straight(sum[1])), byte(straight(sum[2])), byte(alpha)]);
        }
    }
    Image { size: Size::new(size, size), rgba }
}

/// `icon` with a small bronze shield in its lower right: the unit defends
/// (`Order::Defend`). The shield is flat on top and round below, outlined
/// dark, two fifths of the icon high.
pub fn defender_badge(mut icon: Image) -> Image {
    const FILL: [f32; 3] = [0.80, 0.64, 0.32];
    const LINE: [f32; 3] = [0.12, 0.10, 0.08];
    let s = icon.size.w.max(0) as f32;
    // In the badge's own units: its middle at (0, 0), 1 its half width.
    let (cx, cy, half) = (s * 0.78, s * 0.76, s * 0.19);
    let inside = |x: f32, y: f32, grow: f32| {
        let (u, v) = ((x - cx) / half, (y - cy) / half);
        let top = v >= -1.0 - grow && u.abs() <= 1.0 + grow && v <= 0.2;
        let round = u * u + (v - 0.2) * (v - 0.2) <= (1.0 + grow) * (1.0 + grow) && v > 0.2;
        top || round
    };
    lay_over(&mut icon, |x, y| inside(x, y, 0.0).then(|| if inside(x, y, -0.28) { FILL } else { LINE }));
    icon
}

/// A side's disc, `size` pixels across, for the lists of sides: its color in
/// the dark ring, as under its units on the map. Once the side is `out`,
/// dimmed and crossed out: a red cross in a dark line over it (dark, so
/// that it shows over red too).
pub fn side_disc(side: Side, out: bool, size: i32) -> Image {
    const CROSS: [f32; 3] = [0.92, 0.12, 0.10];
    const LINE: [f32; 3] = [0.08, 0.06, 0.06];
    let mut disc = disc(side, size);
    if !out {
        return disc;
    }
    for pixel in disc.rgba.chunks_mut(4) {
        pixel[3] = (f32::from(pixel[3]) * 0.45).round() as u8;
    }
    let s = disc.size.w.max(0) as f32;
    // Each stroke along a diagonal, from the middle: how far along it
    // reaches, and its half width; the dark line around it.
    let (reach, half, line) = (s * 0.40, s * 0.10, s * 0.07);
    let diagonals = [(1.0f32, 1.0f32), (1.0, -1.0)].map(|(x, y)| (x / 2f32.sqrt(), y / 2f32.sqrt()));
    lay_over(&mut disc, |x, y| {
        let (px, py) = (x - s / 2.0, y - s / 2.0);
        let mut found = None;
        for (dx, dy) in diagonals {
            let (along, across) = ((px * dx + py * dy).abs(), (px * dy - py * dx).abs());
            if along <= reach && across <= half {
                return Some(CROSS);
            }
            if along <= reach + line && across <= half + line {
                found = Some(LINE);
            }
        }
        found
    });
    disc
}

/// Lay a picture over `icon`: what `at` says is at a point (in pixels from
/// the top left corner; `None`: nothing), smoothed at its edges.
fn lay_over(icon: &mut Image, at: impl Fn(f32, f32) -> Option<[f32; 3]>) {
    let n = icon.size.w.max(0) as usize;
    if icon.rgba.len() < n * icon.size.h.max(0) as usize * 4 {
        return;
    }
    for y in 0..icon.size.h.max(0) as usize {
        for x in 0..n {
            let mut sum = [0.0f32; 4];
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let px = x as f32 + (sx as f32 + 0.5) / SAMPLES as f32;
                    let py = y as f32 + (sy as f32 + 0.5) / SAMPLES as f32;
                    if let Some(c) = at(px, py) {
                        sum = [sum[0] + c[0], sum[1] + c[1], sum[2] + c[2], sum[3] + 1.0];
                    }
                }
            }
            let count = (SAMPLES * SAMPLES) as f32;
            let a = sum[3] / count;
            if a <= 0.0 {
                continue;
            }
            let o = (y * n + x) * 4;
            let under: [u8; 4] = [icon.rgba[o], icon.rgba[o + 1], icon.rgba[o + 2], icon.rgba[o + 3]];
            let ua = f32::from(under[3]) / 255.0;
            let out_a = a + ua * (1.0 - a);
            for i in 0..3 {
                let top = sum[i] / sum[3];
                let bottom = f32::from(under[i]) / 255.0;
                let v = (top * a + bottom * ua * (1.0 - a)) / out_a.max(1e-6);
                icon.rgba[o + i] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
            icon.rgba[o + 3] = (out_a.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
}

/// A gold coin, `size` pixels across, for the treasury: a disc of gold with a
/// darker rim and a lighter face, lit from the top left. Straight-alpha RGBA.
pub fn coin_icon(size: i32) -> Image {
    const RIM: [f32; 3] = [0.62, 0.45, 0.10];
    const FACE: [f32; 3] = [0.96, 0.78, 0.25];
    const SHINE: [f32; 3] = [1.0, 0.94, 0.62];
    let size = size.max(0);
    let n = size as usize;
    let outer = size as f32 / 2.0;
    let face = outer * 0.74;
    let mut rgba = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let (mut color, mut cover) = ([0.0f32; 3], 0.0f32);
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let px = x as f32 + (sx as f32 + 0.5) / SAMPLES as f32 - outer;
                    let py = y as f32 + (sy as f32 + 0.5) / SAMPLES as f32 - outer;
                    let d = (px * px + py * py).sqrt();
                    if d > outer {
                        continue;
                    }
                    // The face, lighter toward the top left.
                    let c = if d > face {
                        RIM
                    } else {
                        let light = ((-px - py) / (2.0 * face) + 0.5).clamp(0.0, 1.0) * 0.6;
                        std::array::from_fn(|i| FACE[i] + (SHINE[i] - FACE[i]) * light)
                    };
                    for (s, v) in color.iter_mut().zip(c) {
                        *s += v;
                    }
                    cover += 1.0;
                }
            }
            let alpha = cover / (SAMPLES * SAMPLES) as f32;
            let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            let c = |i: usize| if cover > 0.0 { color[i] / cover } else { 0.0 };
            rgba.extend([byte(c(0)), byte(c(1)), byte(c(2)), byte(alpha)]);
        }
    }
    Image { size: Size::new(size, size), rgba }
}

/// A small city, `size` pixels across, for the menu bar's count of the
/// side's cities (the owner's word, 2026-11-24): two towers and a wall
/// between them, each with its battlements, a dark gate, in stone lit from
/// the top left inside a dark line. Straight-alpha RGBA. (Drawn here, not
/// taken from anywhere: rectangles and an arch.)
pub fn city_icon(size: i32) -> Image {
    const STONE: [f32; 3] = [0.78, 0.74, 0.66];
    const LIGHT: [f32; 3] = [0.95, 0.92, 0.85];
    const WALL: [f32; 3] = [0.62, 0.58, 0.51];
    const LINE: [f32; 3] = [0.18, 0.15, 0.12];
    const DARK: [f32; 3] = [0.14, 0.11, 0.09];
    type Part = [f32; 4];
    // In shares of the picture, x right and y down: [left, top, right, bottom].
    // A tower: its body and its two merlons; the wall between them, lower.
    const TOWERS: [[Part; 3]; 2] = [
        [[0.06, 0.26, 0.36, 0.93], [0.06, 0.10, 0.15, 0.27], [0.27, 0.10, 0.36, 0.27]],
        [[0.64, 0.26, 0.94, 0.93], [0.64, 0.10, 0.73, 0.27], [0.85, 0.10, 0.94, 0.27]],
    ];
    const WALL_PARTS: [Part; 3] = [[0.30, 0.50, 0.70, 0.93], [0.38, 0.38, 0.46, 0.51], [0.54, 0.38, 0.62, 0.51]];
    // A window in each tower, and the gate's doorway (an arch on it).
    const WINDOWS: [Part; 2] = [[0.18, 0.42, 0.24, 0.58], [0.76, 0.42, 0.82, 0.58]];
    let line = 0.045;
    let within = |parts: &[Part], x: f32, y: f32, grow: f32| {
        parts.iter().any(|[l, t, r, b]| x >= l - grow && x <= r + grow && y >= t - grow && y <= b + grow)
    };
    let gate = |x: f32, y: f32| {
        let (cx, top, half) = (0.5, 0.72, 0.075);
        (x - cx).abs() <= half && y <= 0.93 && (y >= top || (x - cx).powi(2) + (y - top).powi(2) <= half * half)
    };
    // Lit from the top left.
    let shade = |base: [f32; 3], x: f32, y: f32| -> [f32; 3] {
        let light = ((1.0 - x - y) * 0.45).clamp(0.0, 1.0);
        std::array::from_fn(|i| base[i] + (LIGHT[i] - base[i]) * light)
    };
    // What is at a point: the towers over the wall, each inside its line.
    let at = |x: f32, y: f32| -> Option<[f32; 3]> {
        for tower in &TOWERS {
            if within(tower, x, y, 0.0) {
                return Some(if within(&WINDOWS, x, y, 0.0) { DARK } else { shade(STONE, x, y) });
            }
            if within(tower, x, y, line) {
                return Some(LINE);
            }
        }
        if gate(x, y) {
            return Some(DARK);
        }
        if within(&WALL_PARTS, x, y, 0.0) {
            return Some(shade(WALL, x, y));
        }
        within(&WALL_PARTS, x, y, line).then_some(LINE)
    };
    let size = size.max(0);
    let n = size as usize;
    let mut rgba = Vec::with_capacity(n * n * 4);
    for py in 0..n {
        for px in 0..n {
            let (mut color, mut cover) = ([0.0f32; 3], 0.0f32);
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let x = (px as f32 + (sx as f32 + 0.5) / SAMPLES as f32) / size as f32;
                    let y = (py as f32 + (sy as f32 + 0.5) / SAMPLES as f32) / size as f32;
                    let Some(c) = at(x, y) else { continue };
                    for (s, v) in color.iter_mut().zip(c) {
                        *s += v;
                    }
                    cover += 1.0;
                }
            }
            let alpha = cover / (SAMPLES * SAMPLES) as f32;
            let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            let c = |i: usize| if cover > 0.0 { color[i] / cover } else { 0.0 };
            rgba.extend([byte(c(0)), byte(c(1)), byte(c(2)), byte(alpha)]);
        }
    }
    Image { size: Size::new(size, size), rgba }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::AssetDirs;
    use std::path::Path;

    fn pixel(icon: &Image, x: i32, y: i32) -> [u8; 4] {
        let i = (y * icon.size.w + x) as usize * 4;
        icon.rgba[i..i + 4].try_into().unwrap()
    }

    fn byte(c: f32) -> u8 {
        (c * 255.0).round() as u8
    }

    fn assets() -> AssetDirs {
        AssetDirs::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("assets"), None)
    }

    #[test]
    fn with_no_picture_a_disc_of_the_sides_color_in_a_dark_ring() {
        let icon = unit_icon(None, Side::Blue, 1, 40);
        assert_eq!(icon.size, Size::new(40, 40));
        assert_eq!(icon.rgba.len(), 40 * 40 * 4);
        let [r, g, b] = side_color(Side::Blue);
        assert_eq!(pixel(&icon, 20, 20), [byte(r), byte(g), byte(b), 255]);
        // The ring, just inside the edge; outside the disc nothing.
        let [rr, rg, rb, _] = RING_COLOR;
        assert_eq!(pixel(&icon, 20, 0), [byte(rr), byte(rg), byte(rb), 255]);
        assert_eq!(pixel(&icon, 0, 0)[3], 0);
        assert_eq!(pixel(&icon, 39, 39)[3], 0);
        // The edge is smoothed: some pixels are partly covered.
        assert!(icon.rgba.chunks(4).any(|p| p[3] > 0 && p[3] < 255));
    }

    #[test]
    fn a_defenders_badge_is_a_bronze_shield_in_the_lower_right() {
        let plain = unit_icon(None, Side::Blue, 1, 40);
        let marked = defender_badge(plain.clone());
        assert_eq!(marked.size, plain.size);
        // In the badge's middle: bronze; in the upper left: the icon as it was.
        let at = |icon: &Image, x: i32, y: i32| pixel(icon, x, y);
        let bronze = at(&marked, 31, 31);
        assert!(bronze[0] > 180 && bronze[1] > 140 && bronze[2] < 120 && bronze[3] == 255, "{bronze:?}");
        assert_eq!(at(&marked, 10, 10), at(&plain, 10, 10));
        assert_ne!(marked.rgba, plain.rgba);
    }

    /// The owner's word, 2026-11-29: "ditch the circle and give all the
    /// space possible to the unit icon".
    #[test]
    fn the_kinds_picture_fills_the_icon_with_no_disc() {
        let sign = assets().image("units/lightcavalry.png").unwrap();
        let icon = unit_icon(Some(&sign), Side::Red, 1, 48);
        // The sign's light body shows, and nothing of the side's color.
        let light = |p: &[u8]| p[0] > 200 && p[1] > 200 && p[2] > 180 && p[3] == 255;
        let lights = icon.rgba.chunks(4).filter(|p| light(p)).count();
        assert!(lights > 48 * 48 / 12, "{lights} light pixels");
        let [r, g, b] = side_color(Side::Red);
        assert!(!icon.rgba.chunks(4).any(|p| p == [byte(r), byte(g), byte(b), 255]));
        // Its drawn part is as wide (or as tall) as the icon, near enough,
        // and centered.
        let drawn: Vec<(i32, i32)> =
            (0..48).flat_map(|y| (0..48).map(move |x| (x, y))).filter(|&(x, y)| pixel(&icon, x, y)[3] > 128).collect();
        let (left, right) = (drawn.iter().map(|p| p.0).min().unwrap(), drawn.iter().map(|p| p.0).max().unwrap());
        let (top, bottom) = (drawn.iter().map(|p| p.1).min().unwrap(), drawn.iter().map(|p| p.1).max().unwrap());
        assert!(right - left >= 43 || bottom - top >= 43, "{left}..{right}, {top}..{bottom}");
        assert!(
            (left - (47 - right)).abs() <= 2 && (top - (47 - bottom)).abs() <= 2,
            "{left}..{right}, {top}..{bottom}"
        );
        // At any size.
        for size in [1, 2, 17, 80] {
            let icon = unit_icon(Some(&sign), Side::Red, 1, size);
            assert_eq!(icon.rgba.len(), (size * size * 4) as usize);
        }
        assert!(unit_icon(Some(&sign), Side::Red, 1, 0).rgba.is_empty());
    }

    #[test]
    fn a_picture_that_fills_its_frame_is_drawn_to_the_icons_edges() {
        // The default unit's picture is a frame to its edges: it reaches
        // the icon's, all but its sliver of room.
        let picture = assets().image(crate::state::DEFAULT_UNIT_IMAGE).unwrap();
        let icon = unit_icon(Some(&picture), Side::Black, 1, 40);
        assert!(icon.rgba.chunks(4).any(|p| p[0] < 10 && p[3] == 255), "its black lines");
        assert!(pixel(&icon, 2, 20)[3] > 0 && pixel(&icon, 37, 20)[3] > 0, "{:?}", pixel(&icon, 2, 20));
        assert_eq!(pixel(&icon, 0, 0)[3], 0, "the sliver of room");
        // A picture with nothing drawn on it is the disc alone.
        let empty = Image { size: Size::new(8, 8), rgba: vec![0; 8 * 8 * 4] };
        assert_eq!(unit_icon(Some(&empty), Side::Black, 1, 30).rgba, unit_icon(None, Side::Black, 1, 30).rgba);
        // So is one whose bytes run short.
        let short = Image { size: Size::new(8, 8), rgba: vec![255; 10] };
        assert_eq!(unit_icon(Some(&short), Side::Black, 1, 30).rgba, unit_icon(None, Side::Black, 1, 30).rgba);
    }

    /// "For veteran and elite use a small silver ribbon in corner for vet
    /// and/or a gold for elite": across the top left corner, outlined
    /// dark; the rest of the icon as it was.
    #[test]
    fn a_veteran_has_a_silver_ribbon_and_an_elite_a_gold_one() {
        let sign = assets().image("units/lightcavalry.png").unwrap();
        let plain = unit_icon(Some(&sign), Side::Red, 1, 40);
        assert_eq!(unit_icon(Some(&sign), Side::Red, 0, 40).rgba, plain.rgba, "a recruit as a regular");
        let (veteran, elite) = (unit_icon(Some(&sign), Side::Red, 2, 40), unit_icon(Some(&sign), Side::Red, 3, 40));
        let rgb = |c: [f32; 4]| [byte(c[0]), byte(c[1]), byte(c[2]), 255];
        // On the ribbon (along the diagonal, 0.28 of the way).
        assert_eq!(pixel(&veteran, 5, 5), rgb(VETERAN_RING));
        assert_eq!(pixel(&elite, 5, 5), rgb(ELITE_RING));
        assert_eq!(pixel(&unit_icon(Some(&sign), Side::Red, 4, 40), 5, 5), rgb(ELITE_RING));
        // Its dark edge; the far corners and the middle, as they were.
        assert_eq!(pixel(&veteran, 7, 8), rgb(RING_COLOR));
        for (x, y) in [(20, 20), (39, 39), (39, 0), (0, 39)] {
            assert_eq!(pixel(&veteran, x, y), pixel(&plain, x, y), "{x}, {y}");
        }
    }

    /// In a stack's box the picture is in the middle of an image as wide as
    /// the box, and the ribbon in that image's corner, off the picture.
    #[test]
    fn in_a_box_the_ribbon_is_in_the_boxs_corner() {
        let sign = assets().image("units/lightcavalry.png").unwrap();
        let plain = unit_icon(Some(&sign), Side::Red, 1, 40);
        let boxed = in_box(plain.clone(), 70, 2);
        assert_eq!(boxed.size, Size::new(70, 40));
        assert_eq!(boxed.rgba.len(), 70 * 40 * 4);
        let rgb = |c: [f32; 4]| [byte(c[0]), byte(c[1]), byte(c[2]), 255];
        // The ribbon, at the image's corner, left of the picture.
        assert_eq!(pixel(&boxed, 4, 3), rgb(VETERAN_RING));
        // Its dark edge (thinner than a pixel there: partly seen through).
        let edge = pixel(&boxed, 6, 6);
        assert_eq!(edge[..3], rgb(RING_COLOR)[..3]);
        assert!(edge[3] > 200, "{edge:?}");
        // The picture, untouched, 15 pixels in: the ribbon ends before it.
        for y in 0..40 {
            for x in 0..40 {
                assert_eq!(pixel(&boxed, x + 15, y), pixel(&plain, x, y), "{x}, {y}");
            }
        }
        // Beside it, nothing.
        assert_eq!(pixel(&boxed, 69, 39)[3], 0);
        // A regular's: the picture alone; a box narrower than the icon: the icon.
        assert!(in_box(plain.clone(), 70, 1).rgba.chunks(4).take(15).all(|p| p[3] == 0));
        assert_eq!(in_box(plain.clone(), 30, 1).rgba, plain.rgba);
    }

    /// The sidebar's side in its color, crossed out in red once it is out
    /// (the owner's word, 2026-11-28: "Add a red X or similar to sides
    /// when they are out").
    #[test]
    fn a_side_out_is_crossed_out_in_red() {
        let disc = side_disc(Side::Green, false, 20);
        assert_eq!(disc.rgba, unit_icon(None, Side::Green, 1, 20).rgba, "in play: the disc of a unit with no picture");
        let [r, g, b] = side_color(Side::Green);
        assert_eq!(pixel(&disc, 10, 3), [byte(r), byte(g), byte(b), 255]);
        let out = side_disc(Side::Green, true, 20);
        assert_eq!(out.size, disc.size);
        // In the middle, where the strokes cross: red, whole.
        let middle = pixel(&out, 10, 10);
        assert!(middle[0] > 200 && middle[1] < 60 && middle[2] < 60 && middle[3] == 255, "{middle:?}");
        // Off the cross, the disc dimmed (seen through).
        let off = pixel(&out, 10, 2);
        assert!(off[3] > 0 && off[3] < 200, "{off:?}");
        // Over red too the cross shows: a dark line around it.
        let red = side_disc(Side::Red, true, 20);
        assert!(red.rgba.chunks(4).any(|p| p[0] < 40 && p[1] < 40 && p[3] > 200), "a dark line");
        assert!(side_disc(Side::Red, true, 0).rgba.is_empty());
    }

    /// The menu bar's city (the owner's word, 2026-11-24: "add a small city
    /// icon and have my city count/total cities on the menu bar").
    #[test]
    fn the_city_is_stone_with_a_dark_gate_and_clear_around() {
        let icon = city_icon(32);
        assert_eq!((icon.size, icon.rgba.len()), (Size::new(32, 32), 32 * 32 * 4));
        // The corners are clear; the gate is dark; a tower is stone.
        assert_eq!(pixel(&icon, 0, 0)[3], 0);
        assert_eq!(pixel(&icon, 31, 0)[3], 0);
        let gate = pixel(&icon, 16, 28);
        assert!(gate[3] == 255 && gate[0] < 60, "{gate:?}");
        let tower = pixel(&icon, 4, 26);
        assert!(tower[3] == 255 && tower[0] > 170, "{tower:?}");
        // Over the wall between the towers, the sky; a tower's window, dark.
        assert_eq!(pixel(&icon, 16, 6)[3], 0);
        let window = pixel(&icon, 6, 16);
        assert!(window[3] == 255 && window[0] < 60, "{window:?}");
        // No size, no pixels; and it is the same each time.
        assert!(city_icon(0).rgba.is_empty());
        assert_eq!(city_icon(16).rgba, city_icon(16).rgba);
    }
}
