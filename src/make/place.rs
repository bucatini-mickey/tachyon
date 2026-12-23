//! Putting the Tokamak's parts and assemblies into a generated world.
//!
//! An atlas marks what stands where with features: `bp:<part>` or `asm:<assembly>`, at world
//! metres (the corner of the part with the lowest x and y) and a height above the sea (or
//! [`GROUND`]). A turn and a mirroring are written in the feature's label as `turn1` ... `turn3`
//! and `mirrored`, so a reader that ignores the label still builds the part, just unturned.
//!
//! A game reads the same project folder the Tokamak writes: [`load`] fetches one placement's
//! part, and [`stamp_all`] builds every placement that reaches into an area just generated. The
//! Tokamak's World tab shows the result of the same call, so what it shows is what a game gets.
//!
//! Rust notes for the reader:
//! - `Option<Placement>` from [`Placement::of`] is how "this feature places nothing" (a town
//!   marker, a cave) is said; `let Some(p) = ... else { continue }` skips those.
//! - `&mut dyn FnMut(..)` is any closure that may change what it captured, so the Tokamak can pass
//!   one that keeps the parts it has already read.

use crate::assembly::Assembly;
use crate::atlas::{Feature, GROUND};
use crate::blueprint::StampReport;
use crate::geom::Pos;
use crate::library::Part;
use crate::material::{MatId, AIR};
use crate::things::Things;
use crate::tile::Tile;
use crate::world::World;
use crate::worldgen::Generated;
use std::path::Path;

/// The label word for a mirrored placement.
pub const MIRRORED: &str = "mirrored";
const TURNS: [&str; 3] = ["turn1", "turn2", "turn3"];

/// One thing put on the atlas: which part or assembly, and which way round.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Placement {
    /// `true`: an assembly (`assemblies/<name>.tasm`); `false`: a part (`parts/<name>.tpart`).
    pub assembly: bool,
    pub name: String,
    /// Quarter turns clockwise, 0 to 3, after mirroring left to right if `flip`.
    pub rot: u8,
    pub flip: bool,
}

impl Placement {
    /// What a feature places, if it places anything (`bp:hut`, `asm:castle`).
    pub fn of(f: &Feature) -> Option<Placement> {
        let (assembly, name) = match f.kind.split_once(':')? {
            ("bp", n) => (false, n),
            ("asm", n) => (true, n),
            _ => return None,
        };
        if name.is_empty() {
            return None;
        }
        let (mut rot, mut flip) = (0, false);
        for word in f.label.split_whitespace() {
            if let Some(i) = TURNS.iter().position(|t| *t == word) {
                rot = i as u8 + 1;
            }
            flip |= word == MIRRORED;
        }
        Some(Placement { assembly, name: name.to_string(), rot, flip })
    }

    /// The feature kind: `bp:hut` or `asm:castle`.
    pub fn kind(&self) -> String {
        format!("{}:{}", if self.assembly { "asm" } else { "bp" }, self.name)
    }

    /// A feature label saying this turn and mirroring, keeping the other words of `old`.
    pub fn label(&self, old: &str) -> String {
        let mut words: Vec<&str> = old.split_whitespace().filter(|w| !TURNS.contains(w) && *w != MIRRORED).collect();
        if self.rot % 4 > 0 {
            words.push(TURNS[(self.rot % 4) as usize - 1]);
        }
        if self.flip {
            words.push(MIRRORED);
        }
        words.join(" ")
    }

    /// The feature that places this at world metres (x, y), `z` metres above the sea or `GROUND`.
    pub fn feature(&self, x: i32, y: i32, z: i32) -> Feature {
        Feature { x, y, z, kind: self.kind(), label: self.label("") }
    }
}

/// Reads `parts/<name>.tpart` from a project folder.
pub fn load_part(dir: &Path, name: &str) -> Result<Part, String> {
    let path = dir.join("parts").join(format!("{name}.tpart"));
    std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display())).and_then(|t| Part::from_text(&t))
}

/// Reads `assemblies/<name>.tasm` from a project folder, with the parts it names.
pub fn load_assembly(dir: &Path, name: &str) -> Result<Assembly, String> {
    let path = dir.join("assemblies").join(format!("{name}.tasm"));
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    Assembly::from_text(&text, &mut |n| load_part(dir, n))
}

/// The part a placement builds, read from a project folder and turned as it says. An assembly is
/// baked into one part first.
pub fn load(dir: &Path, p: &Placement) -> Result<Part, String> {
    let part = if p.assembly { load_assembly(dir, &p.name)?.flatten(&p.name) } else { load_part(dir, &p.name)? };
    Ok(part.oriented(p.rot, p.flip))
}

/// Takes the trees (cells of the `trees` materials) off the columns a part builds on, from its
/// lowest level up, so a house does not have a tree growing through its floor, then builds it.
pub fn build(world: &mut World, things: &mut Things, part: &Part, origin: Pos, trees: &[MatId]) -> StampReport {
    for y in 0..part.bp.h {
        for x in 0..part.bp.w {
            if !(0..part.bp.d).any(|z| part.content(x, y, z).is_some()) {
                continue;
            }
            for z in origin.z.max(0)..world.d {
                let p = Pos::new(origin.x + x, origin.y + y, z);
                let Some(i) = world.index(p) else { continue };
                if world.tile[i] != Tile::Open && trees.contains(&world.mat[i]) {
                    world.set_tile(p, Tile::Open, AIR);
                }
            }
        }
    }
    part.bp.stamp(world, things, origin)
}

/// What [`stamp_all`] did.
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// How many placements were built.
    pub built: usize,
    /// Parts that would not load, and materials or things the world lacks, one sentence each.
    pub problems: Vec<String>,
}

/// Builds every placement among `features` that reaches into the generated area `g`, in the order
/// given (a later one is built over an earlier one). `load` answers with the part as it should
/// stand, already turned (see [`load`]); `trees` are cleared from under each. A placement on
/// `GROUND` takes the ground's level at its corner.
pub fn stamp_all(
    g: &mut Generated,
    things: &mut Things,
    features: &[Feature],
    trees: &[MatId],
    load: &mut dyn FnMut(&Placement) -> Result<Part, String>,
) -> Report {
    let mut report = Report::default();
    let note = |report: &mut Report, s: String| {
        if !report.problems.contains(&s) {
            report.problems.push(s);
        }
    };
    for f in features {
        let Some(p) = Placement::of(f) else { continue };
        let part = match load(&p) {
            Ok(part) => part,
            Err(e) => {
                note(&mut report, format!("{}: {e}", p.name));
                continue;
            }
        };
        let (x, y) = (f.x - g.origin.0, f.y - g.origin.1);
        if x >= g.world.w || y >= g.world.h || x + part.bp.w <= 0 || y + part.bp.h <= 0 {
            continue;
        }
        let z = if f.z == GROUND { g.ground_at(x, y) } else { g.sea_z + f.z };
        let r = build(&mut g.world, things, &part, Pos::new(x, y, z), trees);
        for m in r.unknown_materials {
            note(&mut report, format!("{}: the world has no material '{m}'", p.name));
        }
        for k in r.unknown_kinds {
            note(&mut report, format!("{}: the world has no thing '{k}'", p.name));
        }
        report.built += 1;
    }
    crate::sim::light::compute_sky(&mut g.world, &mut std::collections::VecDeque::new());
    report
}
