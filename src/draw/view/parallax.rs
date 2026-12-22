//! Terminal parallax: still one glyph per character cell, but each cell is a
//! ray from a camera above the view's level, Mickey's pick from the render lab
//! (`web/render-lab.html`, modes 5 and 6).
//!
//! A ray crosses each level's plane at the screen offset divided by
//! `1 + k × (height − camera level)`, rounded to a whole cell. Lower levels
//! shrink toward the centre and higher ones (roofs, canopies, cliff tops)
//! swell outward, so height reads without a colour code. Going down from the
//! highest level drawn, the cell shows the first thing its ray meets: a thing
//! standing on a level, the top of a wall, the side of a wall (sampled half a
//! level down, so walls get faces), or the ground (floor, stair, liquid, fire).
//! Gas the ray passes through and falling rain are drawn as in the slice.
//!
//! When something is overhead (a roof, a ceiling, the rock over a tunnel)
//! everything above the view's level is cut away, which gives back the slice.
//! Doors and stairs on the view's own level show through whatever stands over
//! them, highlighted, so a lintel or an upper storey never hides a way in.
//!
//! The camera glides after `center` (a share of the way each draw), so near
//! and far levels slide apart while you move and settle when you stop: motion
//! parallax made of character steps. With `glide` off it jumps, and the depth
//! is still there, radial from the centre.
//!
//! What each cell showed is kept ([`MapView::shown`]), so a game can name what
//! the player looks at or clicks on. The same projection serves whatever a game
//! draws over the view: [`MapView::project`] puts a point at a height on the
//! screen and [`MapView::meets`] says where a cell's ray crosses a height.

use super::{in_gas, rained_on, stain, Look, MapView, Stamp, HAZE, VOID};
use crate::color::Rgb;
use crate::frame::{Cell, Frame};
use crate::geom::{Pos, Rect};
use crate::material::WallStyle;
use crate::rng::hash3;
use crate::scene::Scene;
use crate::things::Layer;
use crate::tile::Tile;
use crate::world::World;

/// How many levels above the view's level are drawn when nothing is overhead.
pub const PARALLAX_UP: i32 = 4;

/// What a cell's ray met first.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Met {
    /// Nothing all the way down (or off the grid): the cell is empty.
    Nothing,
    /// Something out of the observer's sight: the cell is black.
    Unseen,
    /// A thing standing on a level: a creature, furniture, an item.
    Thing,
    /// The top of a wall.
    Top,
    /// The side of a wall.
    Side,
    /// Met at a level's floor: floor, stair, liquid, fire, or the foot of a wall.
    Ground,
}

/// What one cell of the last parallax draw showed.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shown {
    /// The cell on the view's level under it: what the cursor and `marks` light up.
    pub floor: Pos,
    /// The cell drawn there: the one the ray met, or `floor` when it met nothing.
    pub at: Pos,
    /// How far above the view's floor the ray met it, in levels.
    pub height: f32,
    pub met: Met,
}

/// How the last parallax draw looked at the world.
#[derive(Clone, Copy)]
pub(super) struct Lens {
    /// Where the camera was (it may still be gliding).
    cam: [f32; 3],
    k: f32,
    /// The level viewed, and the size of the view in cells.
    z: i32,
    cols: i32,
    rows: i32,
}

impl Lens {
    /// How far from the camera a ray one cell off centre reaches at grid height `h`.
    fn scale(&self, h: f32) -> f32 {
        1.0 / (1.0 + self.k * (h - self.cam[2])).max(0.3)
    }

    /// The grid column that the ray of cell (sx, sy) meets at grid height `h`.
    fn at(&self, sx: i32, sy: i32, h: f32) -> (i32, i32) {
        let s = self.scale(h);
        let (dx, dy) = ((sx - self.cols / 2) as f32, (sy - self.rows / 2) as f32);
        ((self.cam[0] + dx * s).round() as i32, (self.cam[1] + dy * s).round() as i32)
    }
}

/// What a ray met: the kind, the cell, and its height above the view's level.
struct RayHit {
    kind: Met,
    at: Pos,
    height: f32,
}

impl MapView {
    /// Something solid just over `p`, or over most of the cells around it
    /// (a stair shaft, a crypt): then the levels above are cut away.
    pub fn covered(world: &World, p: Pos) -> bool {
        let roofed = |x: i32, y: i32, n: i32| (1..=n).any(|k| world.index(Pos::new(x, y, p.z + k)).is_some_and(|i| world.tile[i].seals_below()));
        if roofed(p.x, p.y, 4) {
            return true;
        }
        let mut c = 0;
        for dy in -1..=1 {
            for dx in -1..=1 {
                c += roofed(p.x + dx, p.y + dy, 6) as i32;
            }
        }
        c >= 5
    }

    /// Has the gliding camera caught up with `center`? (Redraw until it has.)
    pub fn settled(&self) -> bool {
        self.parallax <= 0.0 || self.cam.is_none_or(|c| c[0] == self.center.x as f32 && c[1] == self.center.y as f32 && c[2] == self.center.z as f32)
    }

    /// What the last draw showed at (sx, sy), a cell of the view: a column and
    /// row of the area drawn into, a `wide` cell counting as one. `None` outside
    /// it, or when the last draw was the slice (where cell (sx, sy) is simply
    /// `center` less half the view, plus (sx, sy)).
    pub fn shown(&self, sx: i32, sy: i32) -> Option<Shown> {
        let l = self.lens?;
        if sx < 0 || sy < 0 || sx >= l.cols || sy >= l.rows {
            return None;
        }
        self.shown.get((sy * l.cols + sx) as usize).copied()
    }

    /// The grid column (x, y) where the ray of view cell (sx, sy) crosses the
    /// height `h` levels above the view's floor, as of the last parallax draw.
    pub fn meets(&self, sx: i32, sy: i32, h: f32) -> Option<(i32, i32)> {
        let l = self.lens?;
        Some(l.at(sx, sy, l.z as f32 + h))
    }

    /// The view cell where a point `h` levels above the view's floor at grid
    /// (x, y) lands, as of the last parallax draw: `meets` the other way round.
    /// Whole numbers are cell centres. It may be off the view.
    pub fn project(&self, x: f32, y: f32, h: f32) -> Option<(i32, i32)> {
        let l = self.lens?;
        let s = l.scale(l.z as f32 + h);
        Some((l.cols / 2 + ((x - l.cam[0]) / s).round() as i32, l.rows / 2 + ((y - l.cam[1]) / s).round() as i32))
    }

    /// Something drawn after the view (the sea under a ship) has covered cell (sx, sy): what the
    /// view showed there is no longer to be seen.
    pub(crate) fn painted_over(&mut self, sx: i32, sy: i32) {
        let Some(l) = self.lens else { return };
        if sx >= 0 && sy >= 0 && sx < l.cols && sy < l.rows {
            if let Some(s) = self.shown.get_mut((sy * l.cols + sx) as usize) {
                *s = Shown { floor: s.floor, at: s.floor, height: 0.0, met: Met::Nothing };
            }
        }
    }

    /// How far out the lowest level drawn is sampled, as a factor of the screen offset.
    pub(super) fn parallax_reach(&self) -> f32 {
        1.0 / (1.0 - self.parallax * (self.depth.max(0) as f32 + 1.0)).max(0.3)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_parallax(&mut self, scene: &Scene, frame: &mut Frame, area: Rect, cols: i32, rows: i32, z: i32, day: [f32; 3], tick: u64) {
        let world = &scene.world;
        let things = &scene.things;

        // The camera eases after the centre, or jumps to it.
        let target = [self.center.x as f32, self.center.y as f32, z as f32];
        let cam = match self.cam {
            Some(mut c) if self.glide => {
                for i in 0..3 {
                    c[i] += (target[i] - c[i]) * 0.45;
                    if (target[i] - c[i]).abs() < 0.03 {
                        c[i] = target[i];
                    }
                }
                c
            }
            _ => target,
        };
        self.cam = Some(cam);
        let lens = Lens { cam, k: self.parallax, z, cols, rows };
        self.lens = Some(lens);
        // Taken out while drawing and put back after, so the sight test below can borrow the view.
        let mut record = std::mem::take(&mut self.shown);
        record.clear();
        record.reserve((cols * rows) as usize);

        let covered = Self::covered(world, Pos::new(self.center.x, self.center.y, z));
        let z_top = if covered { z } else { (z + PARALLAX_UP).min(world.d - 1) };
        let z_bot = (z - self.depth.max(0)).max(0);

        // Things, stamped into a window wide enough for the lowest level's rays.
        let reach = lens.scale(z_bot as f32) + 0.05;
        let (wx0, wy0) = ((cam[0] - (cols / 2 + 2) as f32 * reach).floor() as i32, (cam[1] - (rows / 2 + 2) as f32 * reach).floor() as i32);
        let (ww, wh) = (((cols + 4) as f32 * reach).ceil() as i32 + 2, ((rows + 4) as f32 * reach).ceil() as i32 + 2);
        let levels = (z_top - z_bot + 1).max(0);
        self.pstamp.clear();
        self.pstamp.resize((ww * wh * levels) as usize, Stamp::default());
        let slot = move |x: i32, y: i32, zz: i32| -> Option<usize> {
            let (sx, sy, l) = (x - wx0, y - wy0, zz - z_bot);
            (sx >= 0 && sy >= 0 && sx < ww && sy < wh && l >= 0 && l < levels).then(|| ((l * wh + sy) * ww + sx) as usize)
        };
        for (_, t) in things.iter() {
            let p = t.pos();
            let Some(si) = slot(p.x, p.y, p.z) else { continue };
            let kind = things.kind_of(t);
            let s = &mut self.pstamp[si];
            let lit = things.shines(t) || kind.light.is_none();
            let color = if lit { t.color.unwrap_or(kind.fg) } else { Rgb(96, 80, 68) };
            if kind.layer == Layer::Item && s.item.is_none() {
                s.item = Some(color);
            }
            if s.top.is_none_or(|(_, _, l, _)| kind.layer > l) {
                let glyph = if kind.door && t.open { kind.open_glyph } else { kind.glyph };
                s.top = Some((glyph, color, kind.layer, kind.light.is_some() && lit));
            }
        }

        // Is a cell in sight now, or remembered? Sight is cast on the
        // observer's level, so a ray's hit is judged by its column there.
        let sight = |p: Pos| -> (bool, bool) {
            match self.observer {
                None => (true, false),
                Some(o) => {
                    let vis = self.fov.visible(p.x, p.y) || (p.z > o.z && self.visible_up(p));
                    let seen = |q: Pos| world.index(q).is_some_and(|i| self.seen.get(i).copied().unwrap_or(false));
                    (vis, !vis && (seen(p) || seen(Pos::new(p.x, p.y, o.z))))
                }
            }
        };
        let blank = Cell::new(' ', Rgb::BLACK, Rgb::BLACK);

        for sy in 0..rows {
            for sx in 0..cols {
                let (fx, fy) = lens.at(sx, sy, z as f32);
                let floor_at = Pos::new(fx, fy, z);
                let shown = |at: Pos, height: f32, met: Met| Shown { floor: floor_at, at, height, met };

                // Walk the ray down from the highest level drawn.
                let mut hit: Option<RayHit> = None;
                // The thickest gas it passes through on the way.
                let mut fumes: Option<usize> = None;
                for zz in (z_bot..=z_top).rev() {
                    let zf = zz as f32;
                    let (x, y) = lens.at(sx, sy, zf + 0.5);
                    if world.contains(x, y, zz) {
                        let i = world.idx(x, y, zz);
                        if world.gas[i] > fumes.map_or(0, |j| world.gas[j]) {
                            fumes = Some(i);
                        }
                    }
                    let (x, y) = lens.at(sx, sy, zf + 0.6);
                    if let Some(s) = slot(x, y, zz).map(|i| self.pstamp[i]) {
                        if let Some((_, _, layer, _)) = s.top {
                            let p = Pos::new(x, y, zz);
                            let (v, m) = sight(p);
                            if v || (m && layer == Layer::Furniture) {
                                hit = Some(RayHit { kind: Met::Thing, at: p, height: zf + 0.6 - z as f32 });
                                break;
                            }
                        }
                    }
                    let (x, y) = lens.at(sx, sy, zf + 1.0);
                    if world.contains(x, y, zz) && world.tile[world.idx(x, y, zz)].is_wall() {
                        hit = Some(RayHit { kind: Met::Top, at: Pos::new(x, y, zz), height: zf + 1.0 - z as f32 });
                        break;
                    }
                    let (x, y) = lens.at(sx, sy, zf + 0.5);
                    if world.contains(x, y, zz) && world.tile[world.idx(x, y, zz)].is_wall() {
                        hit = Some(RayHit { kind: Met::Side, at: Pos::new(x, y, zz), height: zf + 0.5 - z as f32 });
                        break;
                    }
                    let (x, y) = lens.at(sx, sy, zf);
                    if world.contains(x, y, zz) {
                        let i = world.idx(x, y, zz);
                        if world.tile[i] != Tile::Open || world.fluid[i] > 0 || world.fire[i] > 0 {
                            hit = Some(RayHit { kind: Met::Ground, at: Pos::new(x, y, zz), height: zf - z as f32 });
                            break;
                        }
                    }
                }

                // A door or stair on the view's own level shows through whatever is over it.
                if hit.as_ref().is_none_or(|h| h.height > 0.55 && !(h.kind == Met::Thing && h.at.z == z)) && world.contains(fx, fy, z) {
                    let tile = world.tile(floor_at);
                    let stair = matches!(tile, Tile::StairUp | Tile::StairDown | Tile::StairUpDown);
                    let door = things.at(floor_at).map(|(_, t)| (t, things.kind_of(t))).find(|(_, kd)| kd.door);
                    let (v, m) = sight(floor_at);
                    if (stair || door.is_some()) && (v || m) {
                        let base = Look { ch: ' ', ch2: ' ', fg: Rgb::BLACK, bg: Rgb::BLACK, emissive: false, k: 0, light_at: floor_at, face: false, at: floor_at };
                        let mut look = self.terrain(world, things, fx, fy, z, tick, base);
                        if let Some((t, kd)) = door {
                            look.ch = if t.open { kd.open_glyph } else { kd.glyph };
                            look.ch2 = ' ';
                            look.fg = t.color.unwrap_or(kd.fg);
                        }
                        look.fg = look.fg.lerp(Rgb::WHITE, 0.25);
                        look.bg = Rgb(70, 50, 20);
                        look = self.lit(world, look, v, day);
                        let (c1, c2) = self.finish(look, floor_at);
                        self.put(frame, area, sx, sy, c1, c2);
                        record.push(shown(floor_at, 0.0, Met::Ground));
                        continue;
                    }
                }

                let Some(h) = hit else {
                    // Open air all the way down, or off the grid.
                    let inside = world.contains(fx, fy, z);
                    let mut look = Look { ch: ' ', ch2: ' ', fg: if inside { Rgb::BLACK } else { VOID }, bg: if inside { Rgb(4, 5, 10) } else { VOID }, emissive: false, k: 0, light_at: floor_at, face: false, at: floor_at };
                    if inside && sight(floor_at).0 {
                        if let Some(i) = fumes {
                            in_gas(world, i, &mut look);
                            look = self.lit(world, look, true, day);
                        }
                        rained_on(world, world.idx(fx, fy, z), floor_at, tick, &mut look);
                    }
                    let (c1, c2) = self.finish(look, floor_at);
                    self.put(frame, area, sx, sy, c1, c2);
                    record.push(shown(floor_at, 0.0, Met::Nothing));
                    continue;
                };
                let (v, m) = sight(h.at);
                if !v && !m {
                    self.put(frame, area, sx, sy, blank, blank);
                    record.push(shown(floor_at, 0.0, Met::Unseen));
                    continue;
                }
                let at = h.at;
                let (x, y, zz) = (at.x, at.y, at.z);
                let i = world.idx(x, y, zz);
                let mut look = Look { ch: ' ', ch2: ' ', fg: Rgb::BLACK, bg: Rgb::BLACK, emissive: false, k: (z - zz).max(0), light_at: at, face: false, at };
                match h.kind {
                    Met::Thing => {
                        let s = slot(x, y, zz).map(|i| self.pstamp[i]).unwrap_or_default();
                        let (glyph, fg, layer, emits) = s.top.unwrap_or((' ', Rgb::BLACK, Layer::Item, false));
                        let mut under = self.terrain(world, things, x, y, zz, tick, look);
                        stain(scene, at, &mut under);
                        look.ch = glyph;
                        look.fg = fg;
                        look.bg = under.bg;
                        look.emissive = emits;
                        if layer == Layer::Furniture {
                            if let Some(item) = s.item {
                                look.bg = look.bg.lerp(item, 0.35);
                            }
                        }
                    }
                    Met::Top => {
                        let mat = world.mats.get(world.mat[i]);
                        let cut = covered && zz == z_top && world.index(at.up()).is_some_and(|j| world.tile[j].is_wall());
                        look = self.terrain(world, things, x, y, zz, tick, look);
                        if cut {
                            look.face = true; // the slice at the cut: walls as walls
                        } else {
                            look.light_at = at.up();
                            look.k = (z - zz - 1).max(0);
                            if mat.style == WallStyle::Solid {
                                look.ch = mat.floor_glyphs[(hash3(x, y, zz, 7) as usize) % mat.floor_glyphs.len().max(1)];
                                look.ch2 = ' ';
                            }
                            if zz >= z {
                                // Higher ground and roofs are a little brighter, as if nearer the sky.
                                look.fg = look.fg.lerp(Rgb::WHITE, 0.1 * (zz + 1 - z) as f32);
                            }
                        }
                    }
                    Met::Side => {
                        look = self.terrain(world, things, x, y, zz, tick, look);
                        let mat = world.mats.get(world.mat[i]);
                        if mat.style == WallStyle::Solid {
                            look.ch = mat.wall_glyph;
                            look.ch2 = mat.wall_glyph;
                        }
                        look.fg = look.fg.scale(0.55);
                        look.face = true;
                    }
                    // (The ground: a ray that met nothing went another way above.)
                    Met::Ground | Met::Nothing | Met::Unseen => {
                        if world.fire[i] > 0 && v && !world.tile[i].is_wall() {
                            let hh = hash3(x, y, zz, (tick / 2) as u32);
                            let flames = [Rgb(255, 232, 100), Rgb(255, 150, 40), Rgb(232, 72, 20)];
                            look.fg = flames[(hh % 3) as usize];
                            look.bg = Rgb(96, 22, 0);
                            look.emissive = true;
                            look.ch = ['^', '"', '*', '\''][(hh >> 4) as usize % 4];
                        } else {
                            look = self.terrain(world, things, x, y, zz, tick, look);
                            stain(scene, at, &mut look);
                            // A wall met at its foot is its face turned to the camera: shaded as
                            // a side, and lit from the open cells beside it (inside it there is
                            // no light at all).
                            if world.tile[i].is_wall() {
                                look.fg = look.fg.scale(0.55);
                                look.face = true;
                            }
                        }
                    }
                }
                // A burning wall keeps its shape and takes the colours of the flames.
                if h.kind != Met::Thing && world.tile[i].is_wall() && world.fire[i] > 0 && v {
                    let hh = hash3(x, y, zz, (tick / 2) as u32);
                    look.fg = [Rgb(255, 232, 100), Rgb(255, 150, 40), Rgb(232, 72, 20)][(hh % 3) as usize];
                    look.bg = Rgb(96, 22, 0);
                    look.emissive = true;
                }
                if v {
                    if let Some(j) = fumes {
                        in_gas(world, j, &mut look);
                    }
                    if look.k > 0 {
                        let f = (1.0 - 0.17 * look.k as f32).max(0.2);
                        look.fg = look.fg.scale(f).lerp(HAZE, 0.14 * look.k as f32);
                        look.bg = look.bg.scale(f);
                    }
                    look = self.lit(world, look, true, day);
                    // Rain is judged where it falls: the air over a wall's top, else the cell itself.
                    let air = if h.kind == Met::Top { at.up() } else { at };
                    if let Some(j) = world.index(air) {
                        rained_on(world, j, floor_at, tick, &mut look);
                    }
                    if self.overlay != super::Overlay::None {
                        self.apply_overlay(world, &mut look, i, day);
                    }
                } else {
                    look = Self::remembered(look);
                }
                let (c1, c2) = self.finish(look, floor_at);
                self.put(frame, area, sx, sy, c1, c2);
                record.push(shown(at, h.height, h.kind));
            }
        }
        self.shown = record;
    }

    /// Light a visible look (emissive ones light themselves); grey it if only remembered.
    fn lit(&self, world: &World, mut look: Look, visible: bool, day: [f32; 3]) -> Look {
        if !visible {
            return Self::remembered(look);
        }
        if self.lighting && !look.emissive {
            let l = self.light_level(world, look.light_at, look.face, day);
            look.fg = look.fg.mul3(l);
            look.bg = look.bg.mul3(l);
        }
        look
    }

    fn put(&self, frame: &mut Frame, area: Rect, sx: i32, sy: i32, c1: Cell, c2: Cell) {
        let px = area.x + if self.wide { sx * 2 } else { sx };
        frame.set(px, area.y + sy, c1);
        if self.wide {
            frame.set(px + 1, area.y + sy, c2);
        }
    }
}
