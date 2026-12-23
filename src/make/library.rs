//! The Tokamak's file formats as a library any game can load: the project
//! library (`.tlib`: materials and kinds with glyphs, colours and tags), parts
//! (`.tpart`: a blueprint plus sockets where it joins other parts) and art
//! (`.tart`: glyph pictures). Each type parses from text and writes back to
//! the same text, so files round-trip byte for byte.
//!
//! Rust notes for the reader:
//! - Everything in a module is private to it by default. `pub` on a struct
//!   makes the type nameable from outside; its fields stay private unless each
//!   one is marked `pub` too. Same for `fn`, `const` and the methods in an `impl`.
//! - `pub mod library;` in `make/mod.rs` makes this file a module of the crate.
//!   `lib.rs` then re-exports it as `tachyon::library`, so a game (or the
//!   tokamak example) writes `use tachyon::library::{Part, Art};`.
//! - This file uses `crate::...` paths: `crate` is the root of this library.

use crate::blueprint::{Blueprint, BpCell, StampReport, MAX_CELLS, MAX_SIDE};
use crate::color::Rgb;
use crate::frame::Cell;
use crate::geom::Pos;
use crate::things::Things;
use crate::tile::Tile;
use crate::world::World;

/// Colours used when a file leaves one out (the Tokamak's ink and background).
pub const DEFAULT_INK: Rgb = Rgb(222, 214, 196);
pub const DEFAULT_BG: Rgb = Rgb(14, 13, 12);

// ---- the library: materials and kinds, as text ------------------------------------------------

/// One line of a `.tlib`: a material (`kind == false`, with a wall and a floor glyph) or a kind of thing.
#[derive(Clone, Debug)]
pub struct Entry {
    pub kind: bool,
    pub name: String,
    pub glyph: char,
    pub floor: char,
    pub fg: Rgb,
    pub bg: Rgb,
    pub tags: Vec<String>,
}

impl Entry {
    /// What is wrong with how this entry will look, one sentence each: a glyph that shows as `?`
    /// in pure ASCII mode (it has no fold, see [`crate::glyphs`]), or ink the same as the paper.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut glyphs = vec![("glyph", self.glyph)];
        if !self.kind {
            glyphs.push(("floor glyph", self.floor));
        }
        for (what, g) in glyphs {
            if !crate::glyphs::has_fold(g) {
                out.push(format!("{what} {g} has no ASCII form, so it shows as ? in ASCII mode"));
            }
        }
        if !self.kind && self.fg == self.bg {
            out.push("ink and paper are the same colour, so it cannot be seen".into());
        }
        out
    }
}

pub fn rgb(s: &str) -> Option<Rgb> {
    let v: Vec<u8> = s.split_whitespace().filter_map(|x| x.parse().ok()).collect();
    (v.len() == 3).then(|| Rgb(v[0], v[1], v[2]))
}

// ---- what may be typed: keep the text format and file paths safe -------------------------------
//
// A `.tlib` line splits its fields at " | " and the tags at spaces, so those characters
// typed into a name, tag or glyph would not read back the same. These checks return
// `Err(note)` (a sentence to show the user) instead of accepting the text.
// Rust note: `Result<(), String>` is "worked, nothing to return" or "failed, here is why";
// callers use `match` or `if let Err(note) = ...` to handle both.

/// A material or kind name: not empty, no `|` (it separates the fields). Spaces are kept
/// legal ("stone block" is in the starter set): the name is only the text before the first " | ".
pub fn check_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        Err("A name cannot be empty".into())
    } else if name.contains('|') {
        Err(format!("No | in names (it splits the library line): {name}"))
    } else if name.chars().any(char::is_control) {
        Err("No control characters in names".into())
    } else {
        Ok(())
    }
}

/// A thing's name: a [`check_name`] that also has no comma, since a part lists the things in a
/// cell with commas between them (`key d floor oak | door, torch`).
pub fn check_thing_name(name: &str) -> Result<(), String> {
    check_name(name)?;
    if name.contains(',') {
        Err(format!("No , in the name of a thing (it splits the list of things in a part): {name}"))
    } else {
        Ok(())
    }
}

/// One tag: no `|`, and no space (a space would make it two tags).
pub fn check_tag(tag: &str) -> Result<(), String> {
    if tag.contains('|') {
        Err(format!("No | in tags: {tag}"))
    } else if tag.chars().any(|c| c.is_whitespace() || c.is_control()) {
        Err(format!("No spaces in a tag: {tag:?}"))
    } else {
        Ok(())
    }
}

/// A glyph: never a space (reading back drops spaces, sliding the floor glyph into the wall
/// slot). A material's floor glyph cannot be `|` either (it would read as a field separator);
/// a wall or thing glyph can (a mast).
pub fn check_glyph(c: char, floor: bool) -> Result<(), String> {
    if c.is_whitespace() || c.is_control() {
        Err("A glyph cannot be a space".into())
    } else if floor && c == '|' {
        Err("A floor glyph cannot be | (it splits the library line)".into())
    } else {
        Ok(())
    }
}

/// Windows will not make files with these names, with or without an extension.
const RESERVED: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9",
    "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// Makes a part, art or project name safe as a file name: no slashes or other characters
/// Windows refuses, no `..`, no reserved device names. Returns the clean name and whether
/// anything changed (so the caller can say so). Never returns an empty name.
pub fn clean_file_name(raw: &str) -> (String, bool) {
    let s: String = raw
        .trim()
        .chars()
        .map(|c| if c.is_whitespace() || c.is_control() || "\\/:*?\"<>|".contains(c) { '-' } else { c })
        .collect();
    // `..` climbs out of the folder: squeeze every run of dots to one.
    let mut s = s;
    while s.contains("..") {
        s = s.replace("..", ".");
    }
    // A leading dot hides the file; a trailing dot is dropped by Windows.
    let s = s.trim_matches(|c| c == '.' || c == '-');
    let mut s: String = s.chars().take(64).collect();
    if s.is_empty() {
        s = "untitled".into();
    }
    // "con.txt" is reserved too, so test the part before the first dot.
    let stem = s.split('.').next().unwrap_or("").to_ascii_lowercase();
    if RESERVED.contains(&stem.as_str()) {
        s = format!("_{s}");
    }
    let changed = s != raw;
    (s, changed)
}

/// `material oak | # . | 140 100 60 | 50 34 20 | wood` and `kind cannon | o | 70 70 76 | metal heavy`.
/// Lines that do not start with `material` or `kind` are comments. A bad line is an error
/// naming its line number; nothing is half-read.
pub fn parse_library(text: &str) -> Result<Vec<Entry>, String> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let n = i + 1;
        let line = line.trim();
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        if word != "material" && word != "kind" {
            continue;
        }
        // Fields part at " | ", so a glyph can itself be a | (a mast).
        let f: Vec<&str> = rest.split(" | ").map(|s| s.trim().trim_end_matches(" |")).collect();
        if f[0].is_empty() {
            return Err(format!("line {n}: {word} has no name"));
        }
        let glyphs: Vec<char> = match f.get(1) {
            Some(g) => g.chars().filter(|c| *c != ' ').collect(),
            None => return Err(format!("line {n}: {word} {} has no glyph (expected '{word} name | glyph | ink | paper | tags')", f[0])),
        };
        let most = if word == "kind" { 1 } else { 2 };
        if glyphs.is_empty() || glyphs.len() > most {
            return Err(format!("line {n}: {word} {} needs 1 to {most} glyph(s), found {}", f[0], glyphs.len()));
        }
        let colour = |k: usize, default: Rgb, what: &str| -> Result<Rgb, String> {
            match f.get(k) {
                None => Ok(default),
                Some(s) if s.is_empty() => Ok(default),
                Some(s) => rgb(s).ok_or(format!("line {n}: {what} colour '{s}' is not three numbers 0-255")),
            }
        };
        let fg = colour(2, DEFAULT_INK, "ink")?;
        let bg = colour(3, DEFAULT_BG, "paper")?;
        out.push(Entry {
            kind: word == "kind",
            name: f[0].to_string(),
            glyph: glyphs[0],
            floor: *glyphs.get(1).unwrap_or(&'.'),
            fg,
            bg,
            tags: f.get(4).map(|s| s.split_whitespace().map(String::from).collect()).unwrap_or_default(),
        });
    }
    Ok(out)
}

/// Writes a file so a crash cannot leave it cut short: the text goes to `<name>.tmp` beside it,
/// is flushed to disk, then renamed over the target (a rename replaces the old file in one step).
/// Rust note: the suffix is appended to the whole file name (not `with_extension`, which would
/// swap `.tpart` for `.tmp` and let two files share one temp name).
pub fn write_atomic(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = std::path::PathBuf::from(tmp);
    let done = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done
}

pub fn library_text(project: &str, lib: &[Entry]) -> String {
    let mut s = format!("tachyon-library 1\n# The {project} library: materials (wall and floor glyphs) and kinds (things).\n");
    for e in lib {
        let c = |c: Rgb| format!("{} {} {}", c.0, c.1, c.2);
        if e.kind {
            s += &format!("kind {} | {} | {} | {} | {}\n", e.name, e.glyph, c(e.fg), c(e.bg), e.tags.join(" "));
        } else {
            s += &format!("material {} | {} {} | {} | {} | {}\n", e.name, e.glyph, e.floor, c(e.fg), c(e.bg), e.tags.join(" "));
        }
    }
    s
}

/// A start for a new project: stone and timber, metals, the sea, the stars.
pub const SEED_LIBRARY: &str = "tachyon-library 1
material stone block | # . | 178 176 168 | 52 50 48 | stone masonry
material granite | % , | 130 128 136 | 40 38 44 | stone rock
material oak | # + | 150 108 64 | 46 32 18 | wood timber
material pine plank | # = | 196 160 104 | 58 44 26 | wood timber deck
material iron | # : | 150 150 160 | 34 34 40 | metal
material steel plate | # - | 176 184 196 | 30 34 40 | metal hull
material brass | # . | 214 172 92 | 52 40 18 | metal fitting
material glass | ' . | 170 214 232 | 30 50 60 | clear window
material earth | # , | 128 92 58 | 44 30 18 | soil
material grass | \" , | 84 150 58 | 22 40 16 | soil plant
material water | ~ ~ | 96 150 196 | 16 38 64 | liquid
material hull alloy | # . | 120 200 210 | 18 30 36 | metal scifi
material concrete | # . | 160 160 156 | 46 46 44 | stone modern
kind door | ' | 200 150 90 | 0 0 0 | opening
kind bed | B | 180 140 110 | 0 0 0 | furniture
kind table | T | 170 120 70 | 0 0 0 | furniture
kind chair | h | 170 120 70 | 0 0 0 | furniture
kind chest | = | 190 150 80 | 0 0 0 | container
kind barrel | 0 | 160 110 60 | 0 0 0 | container
kind torch | ! | 255 190 90 | 0 0 0 | light
kind ladder | H | 190 150 90 | 0 0 0 | climb
kind cannon | o | 90 90 96 | 0 0 0 | weapon ship
kind mast | | | 200 170 110 | 0 0 0 | ship
kind wheel | * | 190 140 80 | 0 0 0 | ship helm
kind anchor | J | 140 140 150 | 0 0 0 | ship
kind console | & | 120 220 200 | 0 0 0 | scifi
kind vent | # | 110 120 130 | 0 0 0 | scifi
kind crate | x | 170 130 80 | 0 0 0 | container
";

/// A starter kit of parts, `(name, file text)`, built from the seed library: two houses (one of
/// them with an upper floor and stairs), and a castle's wall run, tower and gatehouse on a
/// 4-cell module, so a square curtain wall of any size that is a multiple of 4 snaps together.
/// They are plain examples to look at, change or throw away; the Tokamak writes them only when
/// asked.
pub const STARTER_PARTS: [(&str, &str); 5] = [
    (
        "hut",
        "tachyon-blueprint 1
name hut
size 7 6 2
key # wall oak
key . floor pine plank
key d floor pine plank | door
key t floor pine plank | table
key b floor pine plank | bed
level 0
#######
#.....#
#.t.b.#
#.....#
#.....#
###d###
level 1
.......
.......
.......
.......
.......
.......
end
role house
tags small wood
weight 3
socket 3 5 0 s door
",
    ),
    (
        "cottage",
        "tachyon-blueprint 1
name cottage
size 8 7 3
key # wall oak
key w wall glass
key . floor pine plank
key d floor pine plank | door
key t floor pine plank | table
key h floor pine plank | chair
key s stair-up pine plank
key S stair-down pine plank
key b floor pine plank | bed
key c floor pine plank | chest
level 0
###w####
#......#
#.t..s.#
#.h....#
#......#
#......#
###d####
level 1
###w####
#......#
#.b..S.#
#......#
#.c....#
#......#
###w####
level 2
........
........
........
........
........
........
........
end
role house
tags wood two-storey
socket 3 6 0 s door
",
    ),
    (
        "wall-run",
        "tachyon-blueprint 1
name wall-run
size 4 1 3
key # wall stone block
key . floor stone block
level 0
####
level 1
####
level 2
....
end
role wall
tags stone
socket 0 0 0 w wall
socket 3 0 0 e wall
",
    ),
    (
        "tower",
        "tachyon-blueprint 1
name tower
size 5 5 4
key # wall stone block
key w wall glass
key . floor stone block
key d floor stone block | door
key l floor stone block | ladder
level 0
#####
#...#
#.l.#
#...#
#d###
level 1
##w##
#...#
#.l.#
#...#
#####
level 2
##w##
#...#
#.l.#
#...#
#####
level 3
.....
.....
.....
.....
.....
end
role tower
tags stone
socket 2 0 0 n wall
socket 4 2 0 e wall
socket 2 4 0 s wall
socket 0 2 0 w wall
",
    ),
    (
        "gatehouse",
        "tachyon-blueprint 1
name gatehouse
size 4 3 3
key # wall stone block
key . floor stone block
level 0
#..#
#..#
#..#
level 1
####
####
####
level 2
....
....
....
end
role gate
tags stone
socket 0 1 0 w wall
socket 3 1 0 e wall
socket 1 0 0 n road
socket 1 2 0 s road
",
    ),
];

// ---- parts: a blueprint and its sockets -------------------------------------------------------

pub const DIRS: [&str; 6] = ["n", "e", "s", "w", "up", "down"];

/// The step a direction takes, in cells: north is up the page (y - 1), east is x + 1, up is z + 1.
pub fn dir_vec(dir: usize) -> (i32, i32, i32) {
    match dir {
        0 => (0, -1, 0),
        1 => (1, 0, 0),
        2 => (0, 1, 0),
        3 => (-1, 0, 0),
        4 => (0, 0, 1),
        _ => (0, 0, -1),
    }
}

/// The direction that faces back: n and s, e and w, up and down.
pub fn opposite(dir: usize) -> usize {
    match dir {
        0 => 2,
        1 => 3,
        2 => 0,
        3 => 1,
        4 => 5,
        _ => 4,
    }
}

/// Whether two socket tags may meet: the same tag, or either is `any` (no particular tag,
/// which is also what a socket written without a tag reads as).
pub fn tags_fit(a: &str, b: &str) -> bool {
    a == b || a == "any" || b == "any"
}

/// A place on a part where another part may join: a cell, a face of it (`dir`, an index
/// into [`DIRS`]) and a tag saying what fits there (`wall`, `door`, `deck`...).
///
/// Two parts join when their sockets face each other and their tags fit. The part on the
/// far side then fills the cell the socket faces, so parts touch and never share a cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Socket {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub dir: usize,
    pub tag: String,
}

impl Socket {
    /// Whether this socket and `other` (on another part) face each other with tags that fit.
    pub fn meets(&self, other: &Socket) -> bool {
        other.dir == opposite(self.dir) && tags_fit(&self.tag, &other.tag)
    }

    /// Where the origin of the part holding `other` must go, measured from the origin of the
    /// part holding `self`, so that `other` sits in the cell this socket faces.
    pub fn join_at(&self, other: &Socket) -> Pos {
        let (dx, dy, dz) = dir_vec(self.dir);
        Pos::new(self.x + dx - other.x, self.y + dy - other.y, self.z + dz - other.z)
    }
}

/// What a part is for, so a generator can choose among parts. Saved after the part's `end`
/// line as `role`, `tags`, `weight` and `fixed` lines, each only when it differs from the
/// default, so a file with none of them reads and writes back unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meta {
    /// What it is: `house`, `tower`, `wall`, `gate`... One word; empty means unsaid.
    pub role: String,
    /// Free words to filter on (`small`, `stone`, `poor`).
    pub tags: Vec<String>,
    /// How often a generator picks it among parts of its role (0 never, default 1).
    pub weight: u32,
    /// Never turned or mirrored when placed (a ship, a sign with writing on it).
    pub fixed: bool,
}

pub const MAX_WEIGHT: u32 = 1000;

impl Default for Meta {
    fn default() -> Meta {
        Meta { role: String::new(), tags: Vec::new(), weight: 1, fixed: false }
    }
}

/// What [`Part::resized`] could not keep.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lost {
    pub cells: usize,
    pub sockets: usize,
}

/// A building plan: a blueprint, the sockets where it joins other parts, and what it is for.
/// Rust note: `derive(PartialEq)` lets tests compare whole parts with `assert_eq!`.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub bp: Blueprint,
    pub sockets: Vec<Socket>,
    pub meta: Meta,
}

impl Part {
    pub fn new(name: &str, w: i32, h: i32, d: i32) -> Part {
        Part { bp: Blueprint { name: name.into(), w, h, d, cells: vec![None; (w * h * d) as usize] }, sockets: Vec::new(), meta: Meta::default() }
    }
    pub fn name(&self) -> &str {
        &self.bp.name
    }
    pub fn idx(&self, x: i32, y: i32, z: i32) -> usize {
        ((z * self.bp.h + y) * self.bp.w + x) as usize
    }
    pub fn inside(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.bp.w && y < self.bp.h
    }
    /// Whether two parts are the same plan: the same size, cells and meta, and the same
    /// sockets in whatever order they were added (`==` is stricter: it cares about the order).
    pub fn same_as(&self, other: &Part) -> bool {
        let key = |s: &Socket| (s.x, s.y, s.z, s.dir, s.tag.clone());
        let (mut a, mut b): (Vec<_>, Vec<_>) = (self.sockets.iter().map(key).collect(), other.sockets.iter().map(key).collect());
        a.sort();
        b.sort();
        self.bp == other.bp && self.meta == other.meta && a == b
    }
    /// The cell at (x, y, z) if it builds anything (open air with nothing in it does not).
    pub fn content(&self, x: i32, y: i32, z: i32) -> Option<&BpCell> {
        self.bp.get(x, y, z).filter(|c| c.has_content())
    }
    /// The index of the socket in cell (x, y, z), if any.
    pub fn socket_at(&self, x: i32, y: i32, z: i32) -> Option<usize> {
        self.sockets.iter().position(|k| k.x == x && k.y == y && k.z == z)
    }
    pub fn text(&self) -> String {
        let mut s = self.bp.to_text();
        let m = &self.meta;
        if !m.role.is_empty() {
            s += &format!("role {}\n", m.role);
        }
        if !m.tags.is_empty() {
            s += &format!("tags {}\n", m.tags.join(" "));
        }
        if m.weight != 1 {
            s += &format!("weight {}\n", m.weight);
        }
        if m.fixed {
            s += "fixed\n";
        }
        for k in &self.sockets {
            s += &format!("socket {} {} {} {} {}\n", k.x, k.y, k.z, DIRS[k.dir], k.tag);
        }
        s
    }
    pub fn from_text(text: &str) -> Result<Part, String> {
        let (bp, used) = Blueprint::parse(text)?;
        let mut sockets = Vec::new();
        let mut meta = Meta::default();
        for (i, line) in text.lines().enumerate().skip(used) {
            let n = i + 1;
            let v: Vec<&str> = line.split_whitespace().collect();
            if v.is_empty() || v[0].starts_with('#') {
                continue;
            }
            match v[0] {
                "socket" => {
                    if v.len() < 5 {
                        return Err(format!("line {n}: socket needs x y z direction [tag], found {} field(s)", v.len() - 1));
                    }
                    let c = |k: usize| v[k].parse::<i32>().map_err(|e| format!("line {n}: bad socket number '{}': {e}", v[k]));
                    let (x, y, z) = (c(1)?, c(2)?, c(3)?);
                    let dir = DIRS.iter().position(|d| *d == v[4]).ok_or(format!("line {n}: unknown direction '{}' (use n, e, s, w, up or down)", v[4]))?;
                    if x < 0 || y < 0 || z < 0 || x >= bp.w || y >= bp.h || z >= bp.d {
                        return Err(format!("line {n}: socket at {x} {y} {z} is outside the part ({} x {} x {})", bp.w, bp.h, bp.d));
                    }
                    sockets.push(Socket { x, y, z, dir, tag: v.get(5).unwrap_or(&"any").to_string() });
                }
                "role" => {
                    if v.len() != 2 {
                        return Err(format!("line {n}: role is one word, found {}", v.len() - 1));
                    }
                    meta.role = v[1].to_string();
                }
                "tags" => meta.tags = v[1..].iter().map(|s| s.to_string()).collect(),
                "weight" => {
                    meta.weight = v
                        .get(1)
                        .and_then(|s| s.parse::<u32>().ok())
                        .filter(|w| *w <= MAX_WEIGHT)
                        .ok_or(format!("line {n}: weight is a whole number from 0 to {MAX_WEIGHT}"))?;
                }
                "fixed" => meta.fixed = true,
                other => return Err(format!("line {n}: unknown line '{other}' after end")),
            }
        }
        Ok(Part { bp, sockets, meta })
    }
    /// A level more on top (or one fewer), keeping what is built.
    pub fn resize_depth(&mut self, d: i32) {
        let d = d.max(1);
        let plane = (self.bp.w * self.bp.h) as usize;
        self.bp.cells.resize(plane * d as usize, None);
        self.bp.d = d;
        self.sockets.retain(|k| k.z < d);
    }
    /// The same part in a box of a new size, with what is built moved by `shift` (cells, rows,
    /// levels) first. What lands outside the new box is dropped, and counted in the `Lost`
    /// that comes back, so a caller can say so. The size is checked like a file's is.
    pub fn resized(&self, w: i32, h: i32, d: i32, shift: Pos) -> Result<(Part, Lost), String> {
        if w < 1 || h < 1 || d < 1 {
            return Err(format!("A part is at least 1 x 1 x 1, not {w} x {h} x {d}"));
        }
        if w > MAX_SIDE || h > MAX_SIDE || d > MAX_SIDE || (w as i64) * (h as i64) * (d as i64) > MAX_CELLS {
            return Err(format!("{w} x {h} x {d} is too big (at most {MAX_SIDE} on a side and {MAX_CELLS} cells)"));
        }
        let mut lost = Lost::default();
        let mut cells = vec![None; (w * h * d) as usize];
        for z in 0..self.bp.d {
            for y in 0..self.bp.h {
                for x in 0..self.bp.w {
                    let Some(c) = &self.bp.cells[self.idx(x, y, z)] else { continue };
                    let (nx, ny, nz) = (x + shift.x, y + shift.y, z + shift.z);
                    if nx < 0 || ny < 0 || nz < 0 || nx >= w || ny >= h || nz >= d {
                        lost.cells += 1;
                    } else {
                        cells[((nz * h + ny) * w + nx) as usize] = Some(c.clone());
                    }
                }
            }
        }
        let mut sockets = Vec::new();
        for k in &self.sockets {
            let (nx, ny, nz) = (k.x + shift.x, k.y + shift.y, k.z + shift.z);
            if nx < 0 || ny < 0 || nz < 0 || nx >= w || ny >= h || nz >= d {
                lost.sockets += 1;
            } else {
                sockets.push(Socket { x: nx, y: ny, z: nz, ..k.clone() });
            }
        }
        let bp = Blueprint { name: self.bp.name.clone(), w, h, d, cells };
        Ok((Part { bp, sockets, meta: self.meta.clone() }, lost))
    }
    /// The level below, built again on level `z`: walls and floors carry up, stairs up meet
    /// stairs down, and the things stay where they were.
    pub fn copy_level_up(&mut self, z: i32) {
        if z <= 0 || z >= self.bp.d {
            return;
        }
        for y in 0..self.bp.h {
            for x in 0..self.bp.w {
                let below = self.bp.cells[self.idx(x, y, z - 1)].as_ref().map(|c| {
                    let tile = match c.tile {
                        Tile::StairUp => Tile::StairDown,
                        Tile::StairDown | Tile::Ramp => Tile::Floor,
                        t => t,
                    };
                    BpCell { tile, mat: c.mat.clone(), things: vec![] }
                });
                let i = self.idx(x, y, z);
                self.bp.cells[i] = below;
            }
        }
    }

    // ---- turning and mirroring -------------------------------------------------------------

    /// Builds a new part of size `w` x `h` where the cell at (x, y) goes to `to(x, y)` on every
    /// level, and a socket facing `dir` faces `turn(dir)`. Rust note: `impl Fn(i32, i32) -> ...`
    /// as a parameter type means "any closure or function of this shape".
    fn remapped(&self, w: i32, h: i32, to: impl Fn(i32, i32) -> (i32, i32), turn: impl Fn(usize) -> usize) -> Part {
        let d = self.bp.d;
        let mut cells = vec![None; (w * h * d) as usize];
        for z in 0..d {
            for y in 0..self.bp.h {
                for x in 0..self.bp.w {
                    let (nx, ny) = to(x, y);
                    cells[((z * h + ny) * w + nx) as usize] = self.bp.cells[self.idx(x, y, z)].clone();
                }
            }
        }
        let sockets = self
            .sockets
            .iter()
            .map(|k| {
                let (nx, ny) = to(k.x, k.y);
                Socket { x: nx, y: ny, z: k.z, dir: turn(k.dir), tag: k.tag.clone() }
            })
            .collect();
        Part { bp: Blueprint { name: self.bp.name.clone(), w, h, d, cells }, sockets, meta: self.meta.clone() }
    }
    /// Turned a quarter clockwise (seen from above, north up): the north side becomes the east
    /// side. Sockets turn with it; up and down stay.
    pub fn rotated(&self) -> Part {
        let h = self.bp.h;
        self.remapped(h, self.bp.w, |x, y| (h - 1 - y, x), |d| if d < 4 { (d + 1) % 4 } else { d })
    }
    /// Mirrored left to right: west and east swap.
    pub fn flipped(&self) -> Part {
        let w = self.bp.w;
        self.remapped(w, self.bp.h, |x, y| (w - 1 - x, y), |d| match d {
            1 => 3,
            3 => 1,
            d => d,
        })
    }
    /// Mirrored top to bottom: north and south swap.
    pub fn flipped_y(&self) -> Part {
        let h = self.bp.h;
        self.remapped(self.bp.w, h, |x, y| (x, h - 1 - y), |d| match d {
            0 => 2,
            2 => 0,
            d => d,
        })
    }
    /// Mirrored left to right if `flip`, then turned `rot` quarters clockwise: any of the eight
    /// ways a part can sit on the ground.
    pub fn oriented(&self, rot: u8, flip: bool) -> Part {
        let mut p = if flip { self.flipped() } else { self.clone() };
        for _ in 0..rot % 4 {
            p = p.rotated();
        }
        p
    }

    // ---- joining ---------------------------------------------------------------------------

    /// How many cells both this part and `other` build, when `other`'s origin is at `at` from
    /// this part's origin. Open air with nothing in it does not count: it builds nothing.
    pub fn overlap(&self, other: &Part, at: Pos) -> usize {
        let mut n = 0;
        // Only the cells of `other` inside this part's box can be shared (an assembly checks every
        // pair of its parts, most of them far apart).
        let inside = |start: i32, len: i32, mine: i32| start.saturating_neg().max(0)..mine.saturating_sub(start).min(len);
        for z in inside(at.z, other.bp.d, self.bp.d) {
            for y in inside(at.y, other.bp.h, self.bp.h) {
                for x in inside(at.x, other.bp.w, self.bp.w) {
                    if other.content(x, y, z).is_some() && self.content(x + at.x, y + at.y, z + at.z).is_some() {
                        n += 1;
                    }
                }
            }
        }
        n
    }

    // ---- what it refers to -----------------------------------------------------------------

    /// The material names and thing kinds its cells use, each once, in order of first use.
    pub fn uses(&self) -> (Vec<String>, Vec<String>) {
        let (mut mats, mut kinds): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
        for c in self.bp.cells.iter().flatten() {
            if !c.mat.is_empty() && !mats.contains(&c.mat) {
                mats.push(c.mat.clone());
            }
            for t in &c.things {
                if !kinds.contains(t) {
                    kinds.push(t.clone());
                }
            }
        }
        (mats, kinds)
    }
    /// Every use of material `old` becomes `new`. Returns how many cells changed.
    pub fn rename_material(&mut self, old: &str, new: &str) -> usize {
        let mut n = 0;
        for c in self.bp.cells.iter_mut().flatten() {
            if c.mat == old {
                c.mat = new.to_string();
                n += 1;
            }
        }
        n
    }
    /// Every use of thing kind `old` becomes `new`. Returns how many things changed.
    pub fn rename_kind(&mut self, old: &str, new: &str) -> usize {
        let mut n = 0;
        for t in self.bp.cells.iter_mut().flatten().flat_map(|c| c.things.iter_mut()) {
            if t == old {
                *t = new.to_string();
                n += 1;
            }
        }
        n
    }
    /// What is wrong with this part against a library, one sentence each: materials and things
    /// the library does not have, and two sockets in one cell.
    pub fn problems(&self, lib: &[Entry]) -> Vec<String> {
        let mut out = Vec::new();
        let (mats, kinds) = self.uses();
        for m in mats.iter().filter(|m| !lib.iter().any(|e| !e.kind && &e.name == *m)) {
            out.push(format!("uses material '{m}', which the library does not have"));
        }
        for k in kinds.iter().filter(|k| !lib.iter().any(|e| e.kind && &e.name == *k)) {
            out.push(format!("uses thing '{k}', which the library does not have"));
        }
        for (i, a) in self.sockets.iter().enumerate() {
            if self.sockets[..i].iter().any(|b| (a.x, a.y, a.z) == (b.x, b.y, b.z)) {
                out.push(format!("two sockets in the cell {},{} level {}", a.x, a.y, a.z + 1));
            }
        }
        out
    }

    // ---- stamping --------------------------------------------------------------------------

    /// Builds the part into a world with its lowest corner at `origin`, turned and mirrored as
    /// [`Part::oriented`] says. What the report names (materials or things the game lacks) was
    /// not built.
    pub fn stamp(&self, world: &mut World, things: &mut Things, origin: Pos, rot: u8, flip: bool) -> StampReport {
        self.oriented(rot, flip).bp.stamp(world, things, origin)
    }
}

// ---- art: glyph pictures (logos, title art, signs) ------------------------------------------------

/// The art palette: night black first, then inks.
pub const PALETTE: [Rgb; 16] = [
    Rgb(0, 0, 0), Rgb(222, 214, 196), Rgb(120, 112, 100), Rgb(60, 56, 50),
    Rgb(220, 180, 90), Rgb(200, 120, 50), Rgb(220, 90, 70), Rgb(150, 40, 40),
    Rgb(120, 190, 90), Rgb(50, 110, 60), Rgb(110, 170, 220), Rgb(50, 80, 150),
    Rgb(180, 120, 200), Rgb(110, 200, 190), Rgb(170, 130, 80), Rgb(255, 255, 255),
];

#[derive(Clone)]
pub struct Art {
    pub name: String,
    pub w: i32,
    pub h: i32,
    pub cells: Vec<Cell>,
}

impl Art {
    pub fn new(name: &str, w: i32, h: i32) -> Art {
        Art { name: name.into(), w, h, cells: vec![Cell::new(' ', PALETTE[1], PALETTE[0]); (w * h) as usize] }
    }
    pub fn inside(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.w && y < self.h
    }
    pub fn text(&self) -> String {
        // Every colour used gets a key; then the glyphs, the inks and the papers, a row a line.
        let keys: Vec<char> = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789".chars().collect();
        let mut cols: Vec<Rgb> = Vec::new();
        for c in &self.cells {
            for x in [c.fg, c.bg] {
                if !cols.contains(&x) && cols.len() < keys.len() {
                    cols.push(x);
                }
            }
        }
        let key = |x: Rgb| keys[cols.iter().position(|c| *c == x).unwrap_or(0)];
        let mut s = format!("tachyon-art 1\nname {}\nsize {} {}\n", self.name, self.w, self.h);
        for (i, c) in cols.iter().enumerate() {
            s += &format!("color {} {} {} {}\n", keys[i], c.0, c.1, c.2);
        }
        for (title, f) in [("glyphs", 0), ("ink", 1), ("paper", 2)] {
            s += title;
            s.push('\n');
            for y in 0..self.h {
                for x in 0..self.w {
                    let c = self.cells[(y * self.w + x) as usize];
                    s.push(match f { 0 => c.ch, 1 => key(c.fg), _ => key(c.bg) });
                }
                s.push('\n');
            }
        }
        s + "end\n"
    }
    pub fn from_text(text: &str) -> Result<Art, String> {
        let mut lines = text.lines().enumerate().map(|(i, l)| (i + 1, l.trim_end_matches('\r')));
        if !lines.next().map_or(false, |l| l.1.starts_with("tachyon-art")) {
            return Err("line 1: not Tachyon art (no 'tachyon-art' header)".into());
        }
        let (mut name, mut w, mut h) = (String::from("art"), 0, 0);
        let mut cols: Vec<(char, Rgb)> = Vec::new();
        let mut grids: Vec<Vec<Vec<char>>> = Vec::new();
        let mut last = 1;
        let mut ended = false;
        while let Some((n, l)) = lines.next() {
            last = n;
            if l.trim().is_empty() || l.starts_with('#') {
                continue;
            }
            let (word, rest) = l.split_once(' ').unwrap_or((l, ""));
            match word {
                "name" => name = rest.into(),
                "size" => {
                    let v: Vec<&str> = rest.split_whitespace().collect();
                    if v.len() != 2 {
                        return Err(format!("line {n}: size needs width and height"));
                    }
                    let num = |s: &str| s.parse::<i32>().map_err(|e| format!("line {n}: bad number '{s}': {e}"));
                    (w, h) = (num(v[0])?, num(v[1])?);
                    if w < 1 || h < 1 {
                        return Err(format!("line {n}: size must be at least 1 x 1, got {w} x {h}"));
                    }
                    if w > ART_MAX_SIDE || h > ART_MAX_SIDE || (w as i64) * (h as i64) > ART_MAX_CELLS {
                        return Err(format!("line {n}: size {w} x {h} is too big (at most {ART_MAX_SIDE} on a side and {ART_MAX_CELLS} cells)"));
                    }
                }
                "color" => {
                    let mut it = rest.splitn(2, ' ');
                    let k = it.next().and_then(|k| k.chars().next()).ok_or(format!("line {n}: color needs a key and three numbers"))?;
                    let c = rgb(it.next().unwrap_or("")).ok_or(format!("line {n}: color {k} needs three numbers 0-255"))?;
                    cols.push((k, c));
                }
                "glyphs" | "ink" | "paper" => {
                    if w <= 0 || h <= 0 {
                        return Err(format!("line {n}: '{word}' rows come before the size"));
                    }
                    let mut rows = Vec::new();
                    for y in 0..h {
                        let (rn, row) = lines.next().ok_or(format!("line {n}: '{word}' ends early (row {y} is missing)"))?;
                        last = rn;
                        let row: Vec<char> = row.chars().collect();
                        if row.len() > w as usize {
                            return Err(format!("line {rn}: row is {} wide but the art is {w} wide", row.len()));
                        }
                        if word != "glyphs" {
                            if let Some(k) = row.iter().find(|k| **k != ' ' && !cols.iter().any(|c| c.0 == **k)) {
                                return Err(format!("line {rn}: colour key '{k}' has no color line"));
                            }
                        }
                        rows.push(row);
                    }
                    grids.push(rows);
                }
                "end" => {
                    ended = true;
                    break;
                }
                other => return Err(format!("line {n}: unknown line '{other}'")),
            }
        }
        if w <= 0 || h <= 0 || grids.len() != 3 {
            return Err("art has no size or does not have exactly glyphs, ink and paper rows".into());
        }
        if !ended {
            return Err(format!("line {}: the file stops before 'end' (cut short?)", last + 1));
        }
        let col = |k: char| cols.iter().find(|c| c.0 == k).map(|c| c.1).unwrap_or(DEFAULT_INK);
        let mut art = Art::new(&name, w, h);
        for y in 0..h as usize {
            for x in 0..w as usize {
                let g = |n: usize| grids[n].get(y).and_then(|r| r.get(x)).copied().unwrap_or(' ');
                art.cells[y * w as usize + x] = Cell::new(g(0), col(g(1)), col(g(2)));
            }
        }
        Ok(art)
    }
}

/// Largest art a loaded file may claim (see `MAX_SIDE` for blueprints).
pub const ART_MAX_SIDE: i32 = 1024;
pub const ART_MAX_CELLS: i64 = 1 << 20;
