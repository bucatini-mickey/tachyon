//! The World tab: parts and assemblies put on an authored world map, and seen at 1 m as the
//! engine will build them, with its terrain, lighting and line of sight.
//!
//! A world is an atlas (`tokamak/<project>/worlds/<name>.atlas`), the engine's own map format:
//! the land in 32 m regions, and features saying what stands where. Placing a part adds a
//! `bp:<name>` feature (an assembly, `asm:<name>`), so a game that generates from the atlas builds
//! the same things in the same places with [`tachyon::place`]; the picture here is that call.
//! The land itself is painted in the atlas editor (`cargo run --example editor`); an atlas made
//! there can be opened here (Ctrl+O).

use super::*;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use tachyon::atlas::{Feature, GROUND, REGION};
use tachyon::clock::Clock;
use tachyon::geom::Pos;
use tachyon::material::{Material, Materials, WallStyle};
use tachyon::place::{self, Placement};
use tachyon::scene::Scene;
use tachyon::things::{Layer, ThingKind, Things};
use tachyon::view::MapView;
use tachyon::worldgen;

/// The atlas editor's seed, so a world looks the same in both tools.
const SEED: u32 = 1805;
/// The largest world that will be opened, in regions on a side (8 km).
pub const MAX_WORLD: i32 = 256;
const HOURS: [(f64, &str); 3] = [(12.0, "noon"), (18.6, "dusk"), (23.0, "night")];
/// Marks an assembly in the picker.
pub const ASSEMBLY_MARK: &str = "  (assembly)";
/// Marks an atlas in the working folder in the picker.
pub const IMPORT_MARK: &str = "  (import from this folder)";

/// A part or assembly being put down: it follows the cursor, which is its corner.
pub struct Ghost {
    pub what: Placement,
    /// The part (or the baked assembly) before turning.
    pub src: Part,
    /// Levels above the ground at its corner.
    pub lift: i32,
    /// Picked up to be moved: where it was in the list, to put back on Esc.
    pub from: Option<(usize, Feature)>,
    /// Whether the world was unsaved before it was picked up.
    pub was_dirty: bool,
    /// A click put it where it is, so another on the same cell puts it down.
    pub clicked: bool,
}

/// The land generated round the cursor, with everything placed there built on it.
pub(super) struct Built {
    pub(super) scene: Scene,
    pub(super) origin: (i32, i32),
    pub(super) sea_z: i32,
    ground: Vec<i32>,
    pub(super) problems: Vec<String>,
    version: u64,
}

impl Built {
    /// Whether a view from (x0, y0) lies inside what was built, or runs off the atlas there.
    fn covers(&self, atlas: &Atlas, x0: i32, y0: i32, cols: i32, rows: i32) -> bool {
        let side = |lo: i32, len: i32, at: i32, size: i32, all: i32| (lo >= at || at == 0) && (lo + len <= at + size || at + size >= all);
        side(x0, cols, self.origin.0, self.scene.world.w, atlas.w * REGION) && side(y0, rows, self.origin.1, self.scene.world.h, atlas.h * REGION)
    }
    /// The ground at world metres (x, y), in metres above the sea.
    pub(super) fn ground_at(&self, x: i32, y: i32) -> i32 {
        let w = &self.scene.world;
        let (x, y) = ((x - self.origin.0).clamp(0, w.w - 1), (y - self.origin.1).clamp(0, w.h - 1));
        self.ground[(y * w.w + x) as usize] - self.sea_z
    }
}

pub struct WorldTab {
    pub atlas: Atlas,
    /// Whether a world is open (a new project has none until Ctrl+N).
    pub loaded: bool,
    /// The cursor, in world metres.
    pub cx: i32,
    pub cy: i32,
    /// The level looked at, above the ground under the cursor.
    pub up: i32,
    pub ghost: Option<Ghost>,
    /// Two characters a cell (squarer).
    pub wide: bool,
    /// See as someone standing at the cursor would.
    pub eyes: bool,
    pub hour: usize,
    /// Bumped by every change to the atlas, the library or a part: the picture is built again.
    version: u64,
    pub(super) built: Option<Built>,
    view: MapView,
    /// The parts read for the picture, by placement. (Rust note: `Rc` is a shared pointer, so
    /// handing a part out again each frame copies a pointer, not the part.)
    parts: HashMap<Placement, Result<Rc<Part>, String>>,
}

/// A new world: flat grassland 1 m above the sea, so buildings stand level.
pub fn flat_world(name: &str, w: i32, h: i32) -> Atlas {
    let biomes = atlas_palette::BIOMES.map(|b| b.name);
    let mut a = Atlas::new(name, w, h, &atlas_palette::ROCKS, &biomes, 0);
    a.elevation.fill(1);
    a.biome.fill(biomes.iter().position(|&b| b == "grassland").unwrap_or(0) as u8);
    a
}

/// An atlas file, refused if it is cut short, too big or lists no biomes.
pub fn parse_world(text: &str) -> Result<Atlas, String> {
    if !text.lines().any(|l| l.trim() == "end") {
        return Err("the file stops before 'end' (cut short?)".into());
    }
    if let Some(size) = text.lines().find_map(|l| l.strip_prefix("size ")) {
        let v: Vec<i64> = size.split_whitespace().filter_map(|n| n.parse().ok()).collect();
        if v.len() != 2 || v.iter().any(|&n| n < 1 || n > MAX_WORLD as i64) {
            return Err(format!("a world is 1 to {MAX_WORLD} regions on a side, not '{size}'"));
        }
    }
    let a = Atlas::from_text(text)?;
    if a.biomes.is_empty() {
        return Err("it lists no biomes".into());
    }
    let far = 4 * MAX_WORLD * REGION;
    if let Some(f) = a.features.iter().find(|f| f.x.unsigned_abs() > far as u32 || f.y.unsigned_abs() > far as u32 || (f.z != GROUND && f.z.unsigned_abs() > far as u32)) {
        return Err(format!("a {} is placed far off the map, at {} {} {}", f.kind, f.x, f.y, f.z));
    }
    Ok(a)
}

/// The library's material as the engine needs it: the look from the library, the physics from the
/// standard material of the same name, or one like it going by the tags.
fn material_for(mats: &Materials, e: &Entry) -> Material {
    let like = if mats.find(&e.name).is_some() {
        e.name.as_str()
    } else {
        let has = |words: &[&str]| e.tags.iter().any(|t| words.contains(&t.as_str()));
        if has(&["wood", "timber"]) {
            "wood"
        } else if has(&["liquid"]) {
            "water"
        } else if has(&["glass", "window", "clear"]) {
            "glass"
        } else if has(&["soil", "plant"]) {
            "soil"
        } else {
            "stone block"
        }
    };
    let base = mats.find(like).map(|id| mats.get(id).clone()).unwrap_or_default();
    // `Built`, so its walls show the glyph chosen for them.
    Material { name: format!("lib:{}", e.name), wall_glyph: e.glyph, floor_glyphs: vec![e.floor], fg: e.fg, bg: e.bg, style: WallStyle::Built, ..base }
}

impl WorldTab {
    pub fn new() -> WorldTab {
        WorldTab {
            atlas: flat_world("world", 1, 1),
            loaded: false,
            cx: 0,
            cy: 0,
            up: 0,
            ghost: None,
            wide: false,
            eyes: false,
            hour: 0,
            version: 0,
            built: None,
            view: MapView::new(),
            parts: HashMap::new(),
        }
    }

    /// Shows another atlas: the cursor goes to the first thing placed, or the middle.
    pub fn set(&mut self, atlas: Atlas) {
        let first = atlas.features.iter().find(|f| Placement::of(f).is_some()).map(|f| (f.x, f.y));
        (self.cx, self.cy) = first.unwrap_or((atlas.w * REGION / 2, atlas.h * REGION / 2));
        self.atlas = atlas;
        self.loaded = true;
        self.up = 0;
        self.ghost = None;
        self.built = None;
        self.clamp();
        self.touch();
    }

    /// Something the picture is made of changed.
    pub fn touch(&mut self) {
        self.version += 1;
        self.parts.clear();
    }

    fn clamp(&mut self) {
        self.cx = self.cx.clamp(0, self.atlas.w * REGION - 1);
        self.cy = self.cy.clamp(0, self.atlas.h * REGION - 1);
    }

    /// The atlas as it is saved: one picked up to be moved is still where it was.
    pub fn recipe(&self) -> Atlas {
        let mut a = self.atlas.clone();
        if let Some((i, f)) = self.ghost.as_ref().and_then(|g| g.from.as_ref()) {
            a.features.insert((*i).min(a.features.len()), f.clone());
        }
        a
    }

    /// A part or assembly was renamed: what is placed, or being placed, follows.
    pub fn retarget(&mut self, old_kind: &str, new_kind: &str, new_name: &str) {
        for f in self.atlas.features.iter_mut().filter(|f| f.kind == old_kind) {
            f.kind = new_kind.to_string();
        }
        if let Some(g) = &mut self.ghost {
            if g.what.kind() == old_kind {
                g.what.name = new_name.to_string();
            }
            if let Some((_, f)) = &mut g.from {
                if f.kind == old_kind {
                    f.kind = new_kind.to_string();
                }
            }
        }
        self.touch();
    }
}

impl Tokamak {
    // ---- documents -----------------------------------------------------------------------------

    pub fn new_world(&mut self, name: &str, w: i32, h: i32) {
        self.world.set(flat_world(name, w, h));
        self.reset(Mode::World);
        self.origin[Mode::World.i()] = None;
        self.note = format!("New world {name}, {} x {} m of flat grass: a places a part; Ctrl+S saves it", w * REGION, h * REGION);
    }

    pub fn open_world(&mut self, name: &str) -> bool {
        let path = self.dir.join("worlds").join(format!("{name}.atlas"));
        match fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| parse_world(&t)) {
            Ok(mut a) => {
                a.name = name.to_string();
                self.world.set(a);
                self.reset(Mode::World);
                self.origin[Mode::World.i()] = Some(name.to_string());
                self.note = format!("Opened world {name}");
                true
            }
            Err(e) => {
                self.note = format!("Could not open {name}: {e}");
                false
            }
        }
    }

    /// Reads an atlas from the working folder (the atlas editor's `world.atlas`) into the tab,
    /// unsaved: Ctrl+S puts a copy in the project, and the original is left alone.
    pub fn import_world(&mut self, stem: &str) {
        let path = self.import_from.join(format!("{stem}.atlas"));
        match fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| parse_world(&t)) {
            Ok(mut a) => {
                let (name, _) = clean_file_name(stem);
                a.name = name.clone();
                self.world.set(a);
                self.reset(Mode::World);
                self.origin[Mode::World.i()] = None;
                self.dirty[Mode::World.i()] = true;
                self.note = format!("Brought in {stem}.atlas as world {name}; Ctrl+S saves a copy in the project");
            }
            Err(e) => self.note = format!("Could not read {}: {e}", path.display()),
        }
    }

    // ---- what is placed ------------------------------------------------------------------------

    /// The part a placement builds, turned as it says; read once per change.
    fn placed_part(&mut self, p: &Placement) -> Result<Rc<Part>, String> {
        let dir = &self.dir;
        self.world.parts.entry(p.clone()).or_insert_with(|| place::load(dir, p).map(Rc::new)).clone()
    }

    /// The placement (an index into the atlas's features) that builds something at world (x, y):
    /// the last placed wins. One whose part is gone is found by its corner, so it can be removed.
    pub fn placement_at(&mut self, x: i32, y: i32) -> Option<usize> {
        for i in (0..self.world.atlas.features.len()).rev() {
            let f = &self.world.atlas.features[i];
            let (lx, ly) = (x - f.x, y - f.y);
            let Some(p) = Placement::of(f) else { continue };
            match self.placed_part(&p) {
                Ok(part) if part.inside(lx, ly) && (0..part.bp.d).any(|z| part.content(lx, ly, z).is_some()) => return Some(i),
                Err(_) if (lx, ly) == (0, 0) => return Some(i),
                _ => {}
            }
        }
        None
    }

    /// The ground at world (x, y), in metres above the sea (from the picture; 1 before it is made).
    fn ground(&self, x: i32, y: i32) -> i32 {
        self.world.built.as_ref().map_or(1, |b| b.ground_at(x, y))
    }

    /// The height a feature stands at, in metres above the sea.
    fn height_of(&self, f: &Feature) -> i32 {
        if f.z == GROUND { self.ground(f.x, f.y) } else { f.z }
    }

    /// Starts putting down a part or assembly from the project.
    pub fn world_add(&mut self, item: &str) {
        let (name, assembly) = match item.strip_suffix(ASSEMBLY_MARK) {
            Some(n) => (n, true),
            None => (item, false),
        };
        if name.contains(char::is_whitespace) {
            self.note = format!("'{name}' has a space in its name: rename it first (Assets tab, r)");
            return;
        }
        let what = Placement { assembly, name: name.to_string(), rot: 0, flip: false };
        match place::load(&self.dir, &what) {
            Ok(src) => {
                self.world.ghost = Some(Ghost { what, src, lift: 0, from: None, was_dirty: self.dirty[Mode::World.i()], clicked: false });
                self.world.up = 0;
                self.note = format!("Placing {name}: arrows move it, r turns, f mirrors, Enter puts it down, Esc cancels");
            }
            Err(e) => self.note = format!("Could not read {name}: {e}"),
        }
    }

    /// Picks up (`copy` false) or copies what is under the cursor.
    fn world_pick_up(&mut self, copy: bool) {
        let Some(i) = self.placement_at(self.world.cx, self.world.cy) else {
            self.note = "Nothing placed under the cursor ([ ] jumps to what is)".into();
            return;
        };
        let f = self.world.atlas.features[i].clone();
        let Some(what) = Placement::of(&f) else { return };
        let src = match place::load(&self.dir, &Placement { rot: 0, flip: false, ..what.clone() }) {
            Ok(p) => p,
            Err(e) => {
                self.note = format!("Cannot read {}: {e} (Del removes it)", what.name);
                return;
            }
        };
        let lift = self.height_of(&f) - self.ground(f.x, f.y);
        let was_dirty = self.dirty[Mode::World.i()];
        let name = what.name.clone();
        if copy {
            let width = src.oriented(what.rot, what.flip).bp.w;
            (self.world.cx, self.world.cy) = (f.x + width + 1, f.y);
            self.world.clamp();
            self.world.ghost = Some(Ghost { what, src, lift, from: None, was_dirty, clicked: false });
            self.note = format!("A copy of {name}: move it, then Enter");
        } else {
            self.checkpoint_in(Mode::World);
            self.world.atlas.features.remove(i);
            self.world.touch();
            (self.world.cx, self.world.cy) = (f.x, f.y);
            self.world.ghost = Some(Ghost { what, src, lift, from: Some((i, f)), was_dirty, clicked: false });
            self.note = format!("Moving {name}: Enter puts it down, Esc puts it back");
        }
        self.world.up = lift;
    }

    pub fn world_put_down(&mut self) {
        let Some(g) = self.world.ghost.take() else { return };
        let (x, y) = (self.world.cx, self.world.cy);
        // On the ground it follows the ground if the land is repainted; raised or sunk, it keeps
        // its height above the sea.
        let z = if g.lift == 0 { GROUND } else { self.ground(x, y) + g.lift };
        let old = g.from.as_ref().map_or("", |(_, f)| f.label.as_str());
        let feature = Feature { x, y, z, kind: g.what.kind(), label: g.what.label(old) };
        if g.from.is_none() {
            self.checkpoint_in(Mode::World);
        }
        let at = g.from.as_ref().map_or(self.world.atlas.features.len(), |(i, _)| (*i).min(self.world.atlas.features.len()));
        self.world.atlas.features.insert(at, feature);
        self.world.touch();
        self.note = format!("{} {} at {x},{y}; Ctrl+S saves the world", if g.from.is_some() { "Moved" } else { "Placed" }, g.what.name);
    }

    pub fn world_cancel(&mut self) {
        let Some(g) = self.world.ghost.take() else { return };
        if let Some((i, f)) = g.from {
            let i = i.min(self.world.atlas.features.len());
            (self.world.cx, self.world.cy) = (f.x, f.y);
            self.world.atlas.features.insert(i, f);
            self.drop_checkpoint(Mode::World, g.was_dirty);
            self.world.touch();
            self.note = "Put back".into();
        } else {
            self.note = "Not placed".into();
        }
    }

    fn world_remove(&mut self) {
        let Some(i) = self.placement_at(self.world.cx, self.world.cy) else {
            self.note = "Nothing placed under the cursor".into();
            return;
        };
        self.checkpoint_in(Mode::World);
        let f = self.world.atlas.features.remove(i);
        self.world.touch();
        self.note = format!("Removed {} (Ctrl+Z brings it back)", Placement::of(&f).map_or(f.kind, |p| p.name));
    }

    /// The cursor to the next (or previous) thing placed.
    fn world_jump(&mut self, back: bool) {
        let all: Vec<usize> = (0..self.world.atlas.features.len()).filter(|&i| Placement::of(&self.world.atlas.features[i]).is_some()).collect();
        if all.is_empty() {
            self.note = "Nothing placed yet: a places a part".into();
            return;
        }
        let here = self.placement_at(self.world.cx, self.world.cy).and_then(|i| all.iter().position(|&j| j == i));
        let next = match here {
            Some(k) => all[(k + if back { all.len() - 1 } else { 1 }) % all.len()],
            None => all[if back { all.len() - 1 } else { 0 }],
        };
        // To its corner, or (for one that builds nothing there) the middle of its box.
        let f = self.world.atlas.features[next].clone();
        (self.world.cx, self.world.cy) = (f.x, f.y);
        if let Some(Ok(part)) = Placement::of(&f).map(|p| self.placed_part(&p)) {
            if self.placement_at(f.x, f.y) != Some(next) {
                (self.world.cx, self.world.cy) = (f.x + part.bp.w / 2, f.y + part.bp.h / 2);
            }
        }
        self.world.clamp();
        self.world.up = self.height_of(&f) - self.ground(f.x, f.y);
    }

    // ---- input ---------------------------------------------------------------------------------

    pub fn world_key(&mut self, k: KeyEvent) {
        if !self.world.loaded {
            self.note = "No world open: Ctrl+N makes a flat one, Ctrl+O opens or imports one".into();
            return;
        }
        let big = if k.shift { 8 } else { 1 };
        if let Some(g) = &mut self.world.ghost {
            g.clicked = false; // the mouse no longer has it where it is
        }
        match k.key {
            Key::Left => self.world.cx -= big,
            Key::Right => self.world.cx += big,
            Key::Up => self.world.cy -= big,
            Key::Down => self.world.cy += big,
            Key::Char('o') => {
                self.world.eyes = !self.world.eyes;
                self.note = if self.world.eyes { "Seeing as someone standing at the cursor would (o: see everything)".into() } else { "Seeing everything".into() };
            }
            Key::Char('t') => {
                self.world.hour = (self.world.hour + 1) % HOURS.len();
                if let Some(b) = &mut self.world.built {
                    b.scene.clock = Clock::new(1.0, HOURS[self.world.hour].0);
                }
                self.note = format!("It is {}", HOURS[self.world.hour].1);
            }
            Key::Char('v') => self.world.wide = !self.world.wide,
            _ if self.world.ghost.is_some() => {
                let Some(g) = &mut self.world.ghost else { return };
                match k.key {
                    Key::Enter => return self.world_put_down(),
                    Key::Esc => return self.world_cancel(),
                    Key::Char('r') => g.what.rot = (g.what.rot + 1) % 4,
                    Key::Char('f') => g.what.flip = !g.what.flip,
                    Key::PageUp => g.lift += 1,
                    Key::PageDown => g.lift -= 1,
                    _ => {}
                }
                // The level looked at is the floor of what is being placed.
                if matches!(k.key, Key::PageUp | Key::PageDown) {
                    self.world.up = g.lift;
                }
            }
            Key::PageUp => self.world.up += 1,
            Key::PageDown => self.world.up -= 1,
            Key::Home => (self.world.cx, self.world.cy) = (self.world.atlas.w * REGION / 2, self.world.atlas.h * REGION / 2),
            Key::Char('a') => self.open_picker(Listing::PlaceInWorld),
            Key::Char('m') => self.world_pick_up(false),
            Key::Char('d') => self.world_pick_up(true),
            Key::Delete => self.world_remove(),
            Key::Char('[') => self.world_jump(true),
            Key::Char(']') => self.world_jump(false),
            _ => {}
        }
        self.world.up = self.world.up.clamp(-8, 40);
        self.world.clamp();
    }

    pub fn world_click(&mut self, m: MouseEvent, right: bool) {
        if !self.world.loaded {
            return;
        }
        let (vx, vy, vw, vh) = self.view;
        let cw = if self.world.wide { 2 } else { 1 };
        let (x, y) = (self.world.cx - vw / cw / 2 + (m.x - vx) / cw, self.world.cy - vh / 2 + (m.y - vy));
        let same = (x, y) == (self.world.cx, self.world.cy);
        match &mut self.world.ghost {
            Some(_) if right => self.world_cancel(),
            Some(g) if same && g.clicked => self.world_put_down(),
            Some(g) => {
                g.clicked = true;
                (self.world.cx, self.world.cy) = (x, y);
            }
            None => (self.world.cx, self.world.cy) = (x, y),
        }
        self.world.clamp();
    }

    // ---- the picture ---------------------------------------------------------------------------

    /// Makes sure the picture covers the view: generates the land round the cursor and builds what
    /// is placed there.
    fn build_world(&mut self, cols: i32, rows: i32) {
        let (x0, y0) = (self.world.cx - cols / 2, self.world.cy - rows / 2);
        let version = self.world.version;
        if self.world.built.as_ref().is_some_and(|b| b.version == version && b.covers(&self.world.atlas, x0, y0, cols, rows)) {
            return;
        }
        let atlas = &self.world.atlas;
        let span = |view: i32, size: i32| ((view + REGION - 1) / REGION + 2).min(size);
        let (aw, ah) = (span(cols, atlas.w), span(rows, atlas.h));
        let ax0 = (self.world.cx.div_euclid(REGION) - aw / 2).clamp(0, atlas.w - aw);
        let ay0 = (self.world.cy.div_euclid(REGION) - ah / 2).clamp(0, atlas.h - ah);
        let features = atlas.features.clone();
        // Levels enough for the tallest thing placed.
        let tallest = features.iter().filter_map(Placement::of).filter_map(|p| self.placed_part(&p).ok()).map(|p| p.bp.d).max().unwrap_or(0);
        let mut set = atlas_palette::gen_settings(SEED);
        set.headroom = set.headroom.max(tallest + 4);
        // The library's materials go in under "lib:" names, so the land keeps the engine's looks
        // while what is built shows the project's.
        for e in self.lib.iter().filter(|e| !e.kind) {
            let m = material_for(&set.materials, e);
            set.materials.add(m);
        }
        let mut things = Things::new();
        for e in self.lib.iter().filter(|e| e.kind) {
            let mut k = ThingKind::new(&e.name, e.glyph, e.fg, Layer::Furniture);
            if e.tags.iter().any(|t| t == "light") {
                k = k.light(e.fg, true);
            }
            things.add_kind(k);
        }
        let ours: HashSet<String> = self.lib.iter().filter(|e| !e.kind).map(|e| e.name.clone()).collect();
        let mut g = worldgen::generate(&self.world.atlas, &set, ax0, ay0, aw, ah);
        let trees = [set.trunk, set.leaves];
        let report = place::stamp_all(&mut g, &mut things, &features, &trees, &mut |p| {
            self.placed_part(p).map(|shared| {
                let mut part = (*shared).clone();
                for c in part.bp.cells.iter_mut().flatten() {
                    if ours.contains(&c.mat) {
                        c.mat = format!("lib:{}", c.mat);
                    }
                }
                part
            })
        });
        let scene = Scene::new(g.world, things, Clock::new(1.0, HOURS[self.world.hour].0), SEED as u64);
        self.world.built = Some(Built { scene, origin: g.origin, sea_z: g.sea_z, ground: g.ground, problems: report.problems, version });
        self.world.view = MapView::new();
    }

    /// What the cell under the cursor is, in words: the placement, or the land.
    fn here(&mut self) -> String {
        if let Some(i) = self.placement_at(self.world.cx, self.world.cy) {
            let p = Placement::of(&self.world.atlas.features[i]);
            return p.map_or_else(String::new, |p| {
                let turned = if p.rot > 0 || p.flip { format!(" (turned {}{})", p.rot, if p.flip { ", mirrored" } else { "" }) } else { String::new() };
                format!("{}{}{turned}", p.name, if p.assembly { " (assembly)" } else { "" })
            });
        }
        let Some(b) = &self.world.built else { return String::new() };
        let w = &b.scene.world;
        let at = Pos::new(self.world.cx - b.origin.0, self.world.cy - b.origin.1, b.sea_z + b.ground_at(self.world.cx, self.world.cy) + self.world.up);
        match w.index(at) {
            Some(i) if w.fluid[i] > 0 => "water".into(),
            Some(i) if w.tile[i] == Tile::Open => "open air".into(),
            Some(i) => format!("{} {}", w.mats.get(w.mat[i]).name.trim_start_matches("lib:"), if w.tile[i].is_wall() { "wall" } else { "floor" }),
            None => "nothing".into(),
        }
    }

    /// The part being placed, over the picture: green where it is clear, red where it lands on
    /// something already placed.
    fn draw_ghost(&mut self, f: &mut Frame, inner: Rect, cols: i32, rows: i32) -> Vec<String> {
        let Some(g) = &self.world.ghost else { return Vec::new() };
        let part = g.src.oriented(g.what.rot, g.what.flip);
        let level = self.world.up - g.lift;
        let (cx, cy) = (self.world.cx, self.world.cy);
        let base = self.ground(cx, cy) + g.lift;
        // Which other placements it shares cells with.
        let mut hit_cells = HashSet::new();
        let mut hits = Vec::new();
        for i in 0..self.world.atlas.features.len() {
            let other = self.world.atlas.features[i].clone();
            let Some(p) = Placement::of(&other) else { continue };
            let Ok(q) = self.placed_part(&p) else { continue };
            let off = Pos::new(cx - other.x, cy - other.y, base - self.height_of(&other));
            if off.x >= q.bp.w || off.y >= q.bp.h || off.x + part.bp.w <= 0 || off.y + part.bp.h <= 0 {
                continue; // too far off to share a cell
            }
            for z in 0..part.bp.d {
                for y in 0..part.bp.h {
                    for x in 0..part.bp.w {
                        if part.content(x, y, z).is_some() && q.content(x + off.x, y + off.y, z + off.z).is_some() {
                            hit_cells.insert((x, y, z));
                            if !hits.contains(&p.name) {
                                hits.push(p.name.clone());
                            }
                        }
                    }
                }
            }
        }
        let cw = if self.world.wide { 2 } else { 1 };
        for y in 0..part.bp.h {
            for x in 0..part.bp.w {
                let Some(c) = part.content(x, y, level) else { continue };
                let (sx, sy) = (cx + x - (cx - cols / 2), cy + y - (cy - rows / 2));
                if sx < 0 || sy < 0 || sx >= cols || sy >= rows {
                    continue;
                }
                let cell = self.look(c);
                let tint = if hit_cells.contains(&(x, y, level)) { RED } else { Rgb(120, 220, 120) };
                let shown = Cell::new(cell.ch, cell.fg, cell.bg.lerp(tint, 0.45));
                f.set(inner.x + sx * cw, inner.y + sy, shown);
                if self.world.wide {
                    let second = if c.tile == Tile::Wall && c.things.is_empty() { shown.ch } else { ' ' };
                    f.set(inner.x + sx * cw + 1, inner.y + sy, Cell::new(second, shown.fg, shown.bg));
                }
            }
        }
        // The corner, which is the cursor.
        let (sx, sy) = (cols / 2, rows / 2);
        let under = f.get(inner.x + sx * cw, inner.y + sy);
        f.set(inner.x + sx * cw, inner.y + sy, Cell::new(if under.ch == ' ' { '+' } else { under.ch }, BG, INK));
        hits
    }

    pub fn draw_world(&mut self, f: &mut Frame, r: Rect) {
        let mut y = r.y;
        if !self.world.loaded {
            self.view = (0, 0, 0, 0);
            for (i, line) in ["No world open yet.", "", "Ctrl+N  a new one: flat grass, any size", "Ctrl+O  open one, or bring in an atlas painted with the atlas editor"].iter().enumerate() {
                f.text_clip(r.x + 2, r.y + 2 + i as i32, r.w - 3, line, if i == 0 { GOLD } else { DIM }, BG);
            }
            self.panel_text(f, &mut y, "World", GOLD);
            for help in ["^N new world   ^O open", "? every key"] {
                self.panel_text(f, &mut y, help, DIM);
            }
            return;
        }
        let inner = Rect::new(r.x + 1, r.y + 1, (r.w - 2).max(1), (r.h - 2).max(1));
        let cols = if self.world.wide { inner.w / 2 } else { inner.w }.max(1);
        let rows = inner.h;
        self.build_world(cols, rows);
        self.view = (inner.x, inner.y, inner.w, inner.h);
        let here = self.here();
        let (cx, cy, up) = (self.world.cx, self.world.cy, self.world.up);
        let ground = self.ground(cx, cy);
        {
            let (wide, eyes) = (self.world.wide, self.world.eyes);
            let WorldTab { view, built, .. } = &mut self.world;
            let Some(b) = built else { return };
            let z = (b.sea_z + ground + up).clamp(0, b.scene.world.d - 1);
            let at = Pos::new(cx - b.origin.0, cy - b.origin.1, z);
            (view.center, view.cursor, view.wide) = (at, Some(at), wide);
            view.observer = eyes.then_some(at);
            view.draw(&b.scene, f, inner);
        }
        let hits = self.draw_ghost(f, inner, cols, rows);
        let a = &self.world.atlas;
        let level = if up == 0 { "ground level".to_string() } else { format!("level {up:+}") };
        f.border(r, DIM, BG, &format!(" {} · {level} · {} ", a.name, HOURS[self.world.hour].1));

        // The panel.
        let placed: Vec<Feature> = a.features.iter().filter(|f| Placement::of(f).is_some()).cloned().collect();
        self.panel_text(f, &mut y, &format!("World {}  {} x {} m", a.name, a.w * REGION, a.h * REGION), GOLD);
        self.panel_text(f, &mut y, &format!("At {cx},{cy}  ground {ground} m"), INK);
        self.panel_text(f, &mut y, &format!("Here: {here}"), DIM);
        if let Some(b) = &self.world.built {
            for line in b.problems.iter().take(3) {
                for part in tachyon::ui::wrap(line, (PANEL_W - 2) as usize).iter().take(2) {
                    self.panel_text(f, &mut y, part, RED);
                }
            }
        }
        y += 1;
        if let Some(g) = &self.world.ghost {
            self.panel_text(f, &mut y, &format!("Placing {}", g.what.name), GOLD);
            let turned = format!("turned {}{}{}", g.what.rot, if g.what.flip { ", mirrored" } else { "" }, if g.lift != 0 { format!(", {:+} m", g.lift) } else { String::new() });
            self.panel_text(f, &mut y, &turned, DIM);
            if !hits.is_empty() {
                self.panel_text(f, &mut y, &format!("overlaps {}", hits.join(", ")), RED);
            }
            for help in ["arrows move  r turn  f mirror", "PgUp PgDn raise or lower", "Enter put down  Esc cancel"] {
                self.panel_text(f, &mut y, help, DIM);
            }
        } else {
            self.panel_text(f, &mut y, &format!("Placed ({})", placed.len()), GOLD);
            let under = self.placement_at(cx, cy).map(|i| self.world.atlas.features[i].clone());
            let room = ((r.bottom() - y - 16).clamp(2, 8)) as usize;
            let at = under.as_ref().and_then(|u| placed.iter().position(|p| p == u)).unwrap_or(0);
            let first = at.saturating_sub(room - 1);
            if placed.is_empty() {
                self.panel_text(f, &mut y, "none yet: a places one", DIM);
            }
            for (i, ft) in placed.iter().enumerate().skip(first).take(room) {
                let on = Some(ft) == under.as_ref();
                let name = Placement::of(ft).map_or_else(|| ft.kind.clone(), |p| p.name);
                self.hits.push((f.width() - PANEL_W + 1, y, PANEL_W - 2, Hit::Placement(i)));
                self.panel_text(f, &mut y, &format!("{}{name} {},{}", if on { "> " } else { "  " }, ft.x, ft.y), if on { INK } else { DIM });
            }
        }
        y += 1;
        self.draw_minimap(f, &mut y, r.bottom() - 6);
        y += 1;
        for help in ["a place  m move  d copy  Del", "[ ] next  PgUp PgDn level", "o eyes  t time  v square cells", "^S save ^N new ^O open  ? keys"] {
            self.panel_text(f, &mut y, help, DIM);
        }
    }

    /// The atlas, a region a character: biomes, what has something placed, and where you are.
    fn draw_minimap(&mut self, f: &mut Frame, y: &mut i32, bottom: i32) {
        let a = &self.world.atlas;
        let room = (bottom - *y - 1).min(10);
        if room < 2 {
            return;
        }
        let (w, h) = (a.w.min(PANEL_W - 2), a.h.min(room));
        let here = (self.world.cx / REGION, self.world.cy / REGION);
        let x0 = (here.0 - w / 2).clamp(0, a.w - w);
        let y0 = (here.1 - h / 2).clamp(0, a.h - h);
        let used: HashSet<(i32, i32)> = a.features.iter().filter(|f| Placement::of(f).is_some()).map(|f| f.cell()).collect();
        let px = f.width() - PANEL_W + 1;
        for row in 0..h {
            for col in 0..w {
                let (rx, ry) = (x0 + col, y0 + row);
                let name = a.biomes.get(a.biome[a.idx(rx, ry)] as usize).map_or("", |s| s.as_str());
                let b = atlas_palette::biome(name);
                let (glyph, colour) = if used.contains(&(rx, ry)) { ('■', GOLD) } else { (b.glyph, b.color) };
                let cell = if (rx, ry) == here { Cell::new(glyph, BG, INK) } else { Cell::new(glyph, colour, BG) };
                f.set(px + col, *y + row, cell);
            }
        }
        *y += h;
        self.panel_text(f, y, &format!("region {},{} of {} x {}", here.0, here.1, a.w, a.h), FAINT.lerp(INK, 0.4));
    }
}
