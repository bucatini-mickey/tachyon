//! Building templates for generators: a set of parts a game can choose among.
//!
//! The Tokamak saves every part with what it is for (`role`, `tags`, `weight`, see
//! [`crate::library::Meta`]) and where it joins others (sockets). [`Templates`] reads a project's
//! parts and answers a generator's questions: which roles exist, which part to use for a house
//! (weighted by `weight`, filtered by tags), and [`scatter`] shows the idea end to end: fill a
//! plot with parts of one role, each turned some way, none touching another.
//!
//! Everything here takes an [`Rng`], so the same seed gives the same village.
//!
//! Rust notes for the reader:
//! - `fn pick<'a>(&'a self, ...) -> Option<&'a Part>` says the part handed back is borrowed from
//!   the `Templates`, so it cannot outlive it. The compiler checks that, which is why a game can
//!   hold the reference without copying the part.

use crate::geom::Pos;
use crate::library::Part;
use crate::rng::Rng;
use std::path::Path;

use crate::assembly::Assembly;

#[derive(Clone, Debug, Default)]
pub struct Templates {
    pub parts: Vec<Part>,
}

impl Templates {
    pub fn new(parts: Vec<Part>) -> Templates {
        Templates { parts }
    }

    /// Reads every `.tpart` in `dir`, in name order. A file that will not read is left out and
    /// named in the second part of the answer (with its error), so one bad file does not hide
    /// the rest. A missing folder is an empty set.
    pub fn load_dir(dir: &Path) -> (Templates, Vec<String>) {
        let mut names: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().map_or(false, |e| e == "tpart"))
            .collect();
        names.sort();
        let (mut parts, mut errors) = (Vec::new(), Vec::new());
        for p in names {
            let shown = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| Part::from_text(&t)) {
                Ok(part) => parts.push(part),
                Err(e) => errors.push(format!("{shown}: {e}")),
            }
        }
        (Templates { parts }, errors)
    }

    pub fn find(&self, name: &str) -> Option<&Part> {
        self.parts.iter().find(|p| p.bp.name == name)
    }

    /// The roles in use, sorted, each once. Parts with no role are not listed.
    pub fn roles(&self) -> Vec<String> {
        let mut v: Vec<String> = self.parts.iter().map(|p| p.meta.role.clone()).filter(|r| !r.is_empty()).collect();
        v.sort();
        v.dedup();
        v
    }

    /// The parts with this role.
    pub fn with_role(&self, role: &str) -> Vec<&Part> {
        self.parts.iter().filter(|p| p.meta.role == role).collect()
    }

    /// One part of `role` that has every tag in `tags`, chosen with chances in proportion to
    /// `weight` (a weight of 0 is never chosen). `None` when nothing fits.
    pub fn pick<'a>(&'a self, role: &str, tags: &[&str], rng: &mut Rng) -> Option<&'a Part> {
        let fits: Vec<&Part> = self
            .parts
            .iter()
            .filter(|p| p.meta.role == role && p.meta.weight > 0 && tags.iter().all(|t| p.meta.tags.iter().any(|x| x == t)))
            .collect();
        let total: u32 = fits.iter().map(|p| p.meta.weight).sum();
        if total == 0 {
            return None;
        }
        let mut roll = rng.below(total);
        for p in fits {
            if roll < p.meta.weight {
                return Some(p);
            }
            roll -= p.meta.weight;
        }
        None
    }
}

/// Fills a plot `size` wide and deep (level 0) with up to `count` parts of `role`: each picked by
/// weight, turned and mirrored some way it may be (not at all if `fixed`), put at a random spot
/// that keeps `gap` free cells round it. A part that finds no room after a number of tries is
/// skipped, so the answer may hold fewer than `count`. The same seed always gives the same plot.
pub fn scatter(templates: &Templates, role: &str, count: usize, size: (i32, i32), gap: i32, rng: &mut Rng) -> Assembly {
    let mut asm = Assembly::new(role);
    let gap = gap.max(0);
    for _ in 0..count {
        let Some(src) = templates.pick(role, &[], rng) else { break };
        let orient = Assembly::orientations(src);
        for _ in 0..60 {
            let (rot, flip, placed) = &orient[rng.below(orient.len() as u32) as usize];
            let (w, h) = (placed.bp.w, placed.bp.h);
            if w > size.0 || h > size.1 {
                continue;
            }
            let at = Pos::new(rng.range(0, size.0 - w + 1), rng.range(0, size.1 - h + 1), 0);
            // Boxes grown by the gap must not touch: a gap each side of each box is `gap` between them.
            let clear = asm.items.iter().all(|o| {
                let (ow, oh, _) = o.size();
                at.x + w + gap <= o.at.x || o.at.x + ow + gap <= at.x || at.y + h + gap <= o.at.y || o.at.y + oh + gap <= at.y
            });
            if clear {
                asm.add(&src.bp.name, src.clone(), at, *rot, *flip);
                break;
            }
        }
    }
    asm
}
