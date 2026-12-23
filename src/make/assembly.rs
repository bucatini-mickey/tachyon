//! Assemblies: parts placed together, snapped on their sockets.
//!
//! A castle is not drawn cell by cell: it is a wall run, a tower, another wall run, a gatehouse,
//! each a [`Part`] built once. An [`Assembly`] is the list of those parts and where each sits
//! (its corner, and how it is turned and mirrored). Sockets say how they fit: a socket faces a
//! side of its cell, and another part's socket joins it when it faces back with a tag that
//! fits (see [`Socket::meets`]); the second part then fills the cell the first one faces.
//!
//! What an assembly can do:
//! - [`Assembly::snaps`]: every way a new part could be attached to the open sockets so far.
//! - [`Assembly::flatten`]: bake it into one new `Part` (joined sockets disappear, open ones stay),
//!   which can be stamped like any part or placed in a bigger assembly.
//! - [`Assembly::problems`]: parts that overlap.
//! - `text` / `from_text`: the recipe as a small text file (`.tasm`), naming the parts, so
//!   changing a part changes every assembly that uses it.
//!
//! Rust notes for the reader:
//! - `&mut dyn FnMut(&str) -> Result<Part, String>` is "any function or closure that can be
//!   called with a name and may change what it captured". `dyn` means the exact type is
//!   decided when the program runs, which keeps `from_text` from being generic.
//! - `sort_by_key` is stable: items with equal keys stay in the order they were found.

use crate::blueprint::{BpCell, StampReport};
use crate::geom::Pos;
use crate::library::{Meta, Part, Socket};
use crate::things::Things;
use crate::world::World;

/// One part placed in an assembly.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    /// The part's name (its file name in the project).
    pub name: String,
    /// The part as it was made.
    pub src: Part,
    /// `src` mirrored if `flip`, then turned `rot` quarters clockwise: what sits in the assembly.
    pub part: Part,
    /// Where `part`'s lowest corner is in the assembly.
    pub at: Pos,
    pub rot: u8,
    pub flip: bool,
}

impl Placed {
    pub fn new(name: &str, src: Part, at: Pos, rot: u8, flip: bool) -> Placed {
        let part = src.oriented(rot, flip);
        Placed { name: name.to_string(), src, part, at, rot: rot % 4, flip }
    }

    /// Sit another way up: mirrored if `flip`, then turned `rot` quarters. The corner stays.
    pub fn orient(&mut self, rot: u8, flip: bool) {
        self.rot = rot % 4;
        self.flip = flip;
        self.part = self.src.oriented(self.rot, flip);
    }

    /// The size in cells once turned: width, height, levels.
    pub fn size(&self) -> (i32, i32, i32) {
        (self.part.bp.w, self.part.bp.h, self.part.bp.d)
    }

    /// Whether the cell at assembly position `p` is inside this part's box.
    pub fn covers(&self, p: Pos) -> bool {
        let (w, h, d) = self.size();
        p.x >= self.at.x && p.y >= self.at.y && p.z >= self.at.z && p.x < self.at.x + w && p.y < self.at.y + h && p.z < self.at.z + d
    }

    /// What this part builds at assembly position `p`, if anything.
    pub fn content_at(&self, p: Pos) -> Option<&BpCell> {
        self.part.content(p.x - self.at.x, p.y - self.at.y, p.z - self.at.z)
    }

    /// Where socket `k` is in the assembly.
    pub fn socket_pos(&self, k: usize) -> Pos {
        let s = &self.part.sockets[k];
        Pos::new(self.at.x + s.x, self.at.y + s.y, self.at.z + s.z)
    }
}

/// A way to attach a new part: which open socket of which item it meets, and how the new part
/// must be turned and where it goes.
#[derive(Clone, Debug, PartialEq)]
pub struct Snap {
    /// The item already in the assembly, and its socket.
    pub item: usize,
    pub socket: usize,
    /// The new part's own socket that meets it, and how the new part is turned to face it.
    pub own: usize,
    pub rot: u8,
    pub flip: bool,
    /// Where the new part's corner goes.
    pub at: Pos,
    /// How many cells the new part would share with parts already there (0 is a clean fit).
    pub overlap: usize,
}

/// The most items a recipe may name (a corrupt file cannot ask for a million).
pub const MAX_ITEMS: usize = 4096;
/// The farthest from the board's origin a recipe may put a part, so a corrupt number cannot
/// overflow the arithmetic on positions.
pub const MAX_AT: i32 = 1 << 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Assembly {
    pub name: String,
    pub items: Vec<Placed>,
}

impl Assembly {
    pub fn new(name: &str) -> Assembly {
        Assembly { name: name.to_string(), items: Vec::new() }
    }

    /// Places a part and returns its index.
    pub fn add(&mut self, name: &str, src: Part, at: Pos, rot: u8, flip: bool) -> usize {
        self.items.push(Placed::new(name, src, at, rot, flip));
        self.items.len() - 1
    }

    /// The box all the parts fit in: lowest corner, and one past the highest. `None` when empty.
    pub fn bounds(&self) -> Option<(Pos, Pos)> {
        let mut it = self.items.iter();
        let first = it.next()?;
        let mut lo = first.at;
        let (w, h, d) = first.size();
        let mut hi = first.at.offset(w, h, d);
        for p in it {
            let (w, h, d) = p.size();
            lo = Pos::new(lo.x.min(p.at.x), lo.y.min(p.at.y), lo.z.min(p.at.z));
            hi = Pos::new(hi.x.max(p.at.x + w), hi.y.max(p.at.y + h), hi.z.max(p.at.z + d));
        }
        Some((lo, hi))
    }

    /// The item that shows at `p` (the last placed that builds anything there), and its cell.
    pub fn content_at(&self, p: Pos) -> Option<(usize, &BpCell)> {
        self.items.iter().enumerate().rev().find_map(|(i, it)| it.content_at(p).map(|c| (i, c)))
    }

    /// The item whose box holds `p` (the last placed), whether or not it builds anything there.
    pub fn item_at(&self, p: Pos) -> Option<usize> {
        self.content_at(p).map(|(i, _)| i).or_else(|| self.items.iter().rposition(|it| it.covers(p)))
    }

    /// The socket joined to socket `k` of item `i`, if there is one: another item's socket in
    /// the cell it faces, facing back with a tag that fits. `(item, socket)`.
    pub fn partner_of(&self, i: usize, k: usize) -> Option<(usize, usize)> {
        let a = &self.items[i];
        let s = &a.part.sockets[k];
        let (dx, dy, dz) = crate::library::dir_vec(s.dir);
        let beyond = a.socket_pos(k).offset(dx, dy, dz);
        for (j, b) in self.items.iter().enumerate() {
            if j == i {
                continue;
            }
            for (m, t) in b.part.sockets.iter().enumerate() {
                if s.meets(t) && b.socket_pos(m) == beyond {
                    return Some((j, m));
                }
            }
        }
        None
    }

    /// Every socket no other item is joined to: `(item, socket)`.
    pub fn open_sockets(&self) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for (i, it) in self.items.iter().enumerate() {
            for k in 0..it.part.sockets.len() {
                if self.partner_of(i, k).is_none() {
                    out.push((i, k));
                }
            }
        }
        out
    }

    /// How many cells the part `p` (corner at `at`) would share with the items, leaving out
    /// the item `skip`.
    pub fn overlap_with(&self, p: &Part, at: Pos, skip: Option<usize>) -> usize {
        self.items.iter().enumerate().filter(|(i, _)| Some(*i) != skip).map(|(_, it)| it.part.overlap(p, Pos::new(at.x - it.at.x, at.y - it.at.y, at.z - it.at.z))).sum()
    }

    /// The ways `src` can be turned and mirrored (just as it is when it is `fixed`), without
    /// the ones that come out the same: a symmetrical tower sits one way.
    pub fn orientations(src: &Part) -> Vec<(u8, bool, Part)> {
        let mut out: Vec<(u8, bool, Part)> = Vec::new();
        let flips: &[bool] = if src.meta.fixed { &[false] } else { &[false, true] };
        let turns: u8 = if src.meta.fixed { 1 } else { 4 };
        for &flip in flips {
            for rot in 0..turns {
                let p = src.oriented(rot, flip);
                if !out.iter().any(|(_, _, q)| q.same_as(&p)) {
                    out.push((rot, flip, p));
                }
            }
        }
        out
    }

    /// Every way to attach `src` so one of its sockets meets an open socket of an item, in any
    /// orientation it may take. Clean fits come first, then the ones with `prefer` (an item, the
    /// one being worked on), then by item, socket and orientation.
    pub fn snaps(&self, src: &Part, prefer: Option<usize>) -> Vec<Snap> {
        let orient = Assembly::orientations(src);
        let mut out: Vec<Snap> = Vec::new();
        for (i, k) in self.open_sockets() {
            let it = &self.items[i];
            let s = &it.part.sockets[k];
            for (rot, flip, p) in &orient {
                for (m, own) in p.sockets.iter().enumerate() {
                    if !s.meets(own) {
                        continue;
                    }
                    let off = s.join_at(own);
                    let at = Pos::new(it.at.x + off.x, it.at.y + off.y, it.at.z + off.z);
                    let snap = Snap { item: i, socket: k, own: m, rot: *rot, flip: *flip, at, overlap: self.overlap_with(p, at, None) };
                    // The same place and turn reached from two sockets counts once (a part closing
                    // a gap meets both ends): the one on the preferred item is the one kept.
                    match out.iter().position(|o| o.at == at && o.rot == *rot && o.flip == *flip) {
                        Some(j) => {
                            if prefer == Some(i) && prefer != Some(out[j].item) {
                                out[j] = snap;
                            }
                        }
                        None => out.push(snap),
                    }
                }
            }
        }
        out.sort_by_key(|s| (s.overlap > 0, prefer != Some(s.item)));
        out
    }

    /// One line each for the pairs of parts that share cells.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (j, b) in self.items.iter().enumerate() {
            for (i, a) in self.items[..j].iter().enumerate() {
                let n = a.part.overlap(&b.part, Pos::new(b.at.x - a.at.x, b.at.y - a.at.y, b.at.z - a.at.z));
                if n > 0 {
                    out.push(format!("{} #{} and {} #{} share {} cell(s)", a.name, i + 1, b.name, j + 1, n));
                }
            }
        }
        out
    }

    /// The whole assembly as one part: every cell where it is built, the sockets nothing is joined
    /// to (moved to where they now are), and the box trimmed to the parts' boxes. Where parts
    /// overlap the one placed last wins. Role, tags and weight are left empty for the author to
    /// say; it is `fixed` if any part in it is.
    pub fn flatten(&self, name: &str) -> Part {
        let Some((lo, hi)) = self.bounds() else { return Part::new(name, 1, 1, 1) };
        let (w, h, d) = (hi.x - lo.x, hi.y - lo.y, hi.z - lo.z);
        let mut out = Part::new(name, w, h, d);
        for it in &self.items {
            let (iw, ih, id) = it.size();
            for z in 0..id {
                for y in 0..ih {
                    for x in 0..iw {
                        let Some(c) = &it.part.bp.cells[it.part.idx(x, y, z)] else { continue };
                        let at = out.idx(it.at.x + x - lo.x, it.at.y + y - lo.y, it.at.z + z - lo.z);
                        // Open air with nothing in it only fills an empty cell; it never wipes a built one.
                        if c.has_content() || out.bp.cells[at].is_none() {
                            out.bp.cells[at] = Some(c.clone());
                        }
                    }
                }
            }
        }
        for (i, k) in self.open_sockets() {
            let p = self.items[i].socket_pos(k);
            let s = &self.items[i].part.sockets[k];
            let (x, y, z) = (p.x - lo.x, p.y - lo.y, p.z - lo.z);
            if out.socket_at(x, y, z).is_none() {
                out.sockets.push(Socket { x, y, z, dir: s.dir, tag: s.tag.clone() });
            }
        }
        out.meta = Meta { fixed: self.items.iter().any(|it| it.src.meta.fixed), ..Meta::default() };
        out
    }

    /// Builds the assembly into a world with its lowest corner at `origin`.
    pub fn stamp(&self, world: &mut World, things: &mut Things, origin: Pos) -> StampReport {
        self.flatten(&self.name).bp.stamp(world, things, origin)
    }

    // ---- the recipe as text -----------------------------------------------------------------

    /// `tachyon-assembly 1`, a name, a `part <name> x y z turns mirrored` line for each part,
    /// and `end`. Parts are named, not copied: the recipe stays small and follows the parts.
    pub fn text(&self) -> String {
        let mut s = format!("tachyon-assembly 1\nname {}\n", self.name);
        for it in &self.items {
            s += &format!("part {} {} {} {} {} {}\n", it.name, it.at.x, it.at.y, it.at.z, it.rot, if it.flip { "yes" } else { "no" });
        }
        s + "end\n"
    }

    /// Reads a recipe. `load` fetches a part by name (from the project's parts folder, say); a
    /// part it cannot give is an error naming the line. Every error names its line.
    pub fn from_text(text: &str, load: &mut dyn FnMut(&str) -> Result<Part, String>) -> Result<Assembly, String> {
        let mut lines = text.lines().enumerate().map(|(i, l)| (i + 1, l.trim_end_matches('\r')));
        if !lines.next().map_or(false, |l| l.1.starts_with("tachyon-assembly")) {
            return Err("line 1: not an assembly (no 'tachyon-assembly' header)".into());
        }
        let mut asm = Assembly::new("assembly");
        let mut last = 1;
        let mut ended = false;
        for (n, line) in lines {
            last = n;
            let v: Vec<&str> = line.split_whitespace().collect();
            if v.is_empty() || v[0].starts_with('#') {
                continue;
            }
            match v[0] {
                "name" => asm.name = line.trim_start().strip_prefix("name").unwrap_or("").trim().to_string(),
                "part" => {
                    if v.len() != 7 {
                        return Err(format!("line {n}: part needs name x y z turns mirrored(yes/no), found {} field(s)", v.len() - 1));
                    }
                    if asm.items.len() >= MAX_ITEMS {
                        return Err(format!("line {n}: more than {MAX_ITEMS} parts"));
                    }
                    let num = |s: &str| s.parse::<i32>().map_err(|e| format!("line {n}: bad number '{s}': {e}"));
                    let (x, y, z) = (num(v[2])?, num(v[3])?, num(v[4])?);
                    if [x, y, z].iter().any(|c| c.unsigned_abs() > MAX_AT as u32) {
                        return Err(format!("line {n}: position {x} {y} {z} is too far out (at most {MAX_AT} either way)"));
                    }
                    let rot = num(v[5])?;
                    if !(0..4).contains(&rot) {
                        return Err(format!("line {n}: turns is 0 to 3 quarter turns, not {rot}"));
                    }
                    let flip = match v[6] {
                        "yes" => true,
                        "no" => false,
                        other => return Err(format!("line {n}: mirrored is yes or no, not '{other}'")),
                    };
                    let part = load(v[1]).map_err(|e| format!("line {n}: part '{}': {e}", v[1]))?;
                    asm.items.push(Placed::new(v[1], part, Pos::new(x, y, z), rot as u8, flip));
                }
                "end" => {
                    ended = true;
                    break;
                }
                other => return Err(format!("line {n}: unknown line '{other}'")),
            }
        }
        if !ended {
            return Err(format!("line {}: the file stops before 'end' (cut short?)", last + 1));
        }
        Ok(asm)
    }
}
