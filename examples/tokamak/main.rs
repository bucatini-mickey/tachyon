//! The Tokamak: Tachyon's workshop for making things, for any game.
//!
//! A project is a folder under `tokamak/`: a library of materials and kinds
//! (what things are made of, and the things themselves: a glyph and colours
//! each, and tags), and parts: pieces built cell by cell over several levels,
//! with sockets where they join other parts (a castle wall to a tower, a deck
//! to a hull), for games and procedural generation to put together. Parts are snapped into
//! assemblies, and both are placed in worlds: atlases a game generates from.
//!
//!     cargo run --release --example tokamak                 (the last project, or "default")
//!     cargo run --release --example tokamak -- broadside    (or any project)
//!     tokamak.bat [project]                                 (the same, from Explorer)
//!
//! Art saves as `tokamak/<project>/art/<name>.tart`: the glyphs, then their
//! colours as a small palette, all plain text.
//!
//! Parts save as `tokamak/<project>/parts/<name>.tpart`: a Tachyon blueprint
//! (any game can stamp it) with what it is for (role, tags, weight) and its sockets after
//! the `end` line. Assemblies, parts snapped together on their sockets, save as
//! `tokamak/<project>/assemblies/<name>.tasm`: a recipe that names the parts. Worlds save as
//! `tokamak/<project>/worlds/<name>.atlas`: the engine's atlas, with a feature for each part placed.
//!
//! Nothing is lost quietly: writing over another file asks first, the version of a file from
//! before the session is kept in `backup/`, trashed files go to `trash/`, and unsaved work is
//! copied to `recovery/` and offered back next time.
//!
//! Press ? (or F1) in the Tokamak for every key. The ones that matter most:
//!   Tab or click the tabs: Part, Assembly, World, Library, Art, Assets
//!   Ctrl+Z undo  Ctrl+Y redo  Ctrl+S save  Ctrl+O open  Ctrl+N new  Ctrl+P project  Ctrl+Q quit
//!   r rectangle, b room/box (press at two corners)  F flood fill  y mirror     (mouse paints)
//!   g the look of a material (glyph, floor glyph, ink, paper; ^F searches)    i what a part is for
//!
//! Headless, for a picture or a test (the same keys, as a script; see script.rs):
//!     tokamak --snapshot out.html [--keys "Tab Tab g"] [--size 120x40] [--root dir] [project]

mod assets;
mod board;
#[cfg(test)]
mod flows;
mod form;
mod keep;
mod look;
mod script;
mod world;

// The atlas editor's biomes and rock types, so worlds made or painted in either look the same.
// Rust note: `#[path]` compiles a file from elsewhere as a module of this program too.
#[path = "../editor/palette.rs"]
#[allow(dead_code)]
mod atlas_palette;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use tachyon::assembly::Assembly;
use tachyon::atlas::Atlas;
use tachyon::blueprint::BpCell;
// The file formats live in the engine now (src/make/library.rs). `use` brings names into
// scope; they are only reachable because the engine marks them `pub`.
use tachyon::library::{write_atomic, check_glyph, check_name, check_tag, check_thing_name, clean_file_name, library_text, parse_library, rgb, Art, Entry, Meta, Part, Socket, DIRS, PALETTE, SEED_LIBRARY};
use tachyon::prelude::*;
use tachyon::tile::Tile;

const PANEL_W: i32 = 34;
const BG: Rgb = Rgb(14, 13, 12);
const INK: Rgb = Rgb(222, 214, 196);
const DIM: Rgb = Rgb(120, 112, 100);
const FAINT: Rgb = Rgb(40, 38, 34);
const GOLD: Rgb = Rgb(220, 180, 90);
const RED: Rgb = Rgb(220, 100, 80);
const UNDO_DEPTH: usize = 200;
/// Cells all the undo steps of one tab may hold between them, so a huge part cannot fill memory.
const UNDO_CELLS: usize = 4_000_000;
const NMODES: usize = 6;

fn nearest(c: Rgb) -> usize {
    let d = |p: &Rgb| (p.0 as i32 - c.0 as i32).pow(2) + (p.1 as i32 - c.1 as i32).pow(2) + (p.2 as i32 - c.2 as i32).pow(2);
    (0..PALETTE.len()).min_by_key(|&i| d(&PALETTE[i])).unwrap_or(1)
}

/// The glyph seen in a mirror, for symmetric art.
fn flip(c: char) -> char {
    match c {
        '(' => ')', ')' => '(', '[' => ']', ']' => '[', '{' => '}', '}' => '{',
        '<' => '>', '>' => '<', '/' => '\\', '\\' => '/', 'd' => 'b', 'b' => 'd', 'p' => 'q', 'q' => 'p',
        c => c,
    }
}


/// The cells of a 4-connected patch on a `w` x `h` grid that match the one at `(x, y)`.
fn flood(w: i32, h: i32, x: i32, y: i32, same: impl Fn(i32, i32) -> bool) -> Vec<(i32, i32)> {
    let mut seen = vec![false; (w * h) as usize];
    let (mut out, mut todo) = (Vec::new(), vec![(x, y)]);
    while let Some((x, y)) = todo.pop() {
        if x < 0 || y < 0 || x >= w || y >= h || seen[(y * w + x) as usize] || !same(x, y) {
            continue;
        }
        seen[(y * w + x) as usize] = true;
        out.push((x, y));
        todo.extend([(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]);
    }
    out
}

/// The files in `dir` ending `.ext`, the most recently changed first.
fn list_files(dir: &Path, ext: &str) -> Vec<String> {
    let mut v: Vec<(std::time::SystemTime, String)> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension()? != ext {
                return None;
            }
            Some((e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), p.file_stem()?.to_string_lossy().into_owned()))
        })
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|x| x.1).collect()
}

// ---- the workshop ----------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Part,
    Library,
    Art,
    Assembly,
    Assets,
    World,
}

/// The tabs, in the order they are shown (the order of the enum is only for indexing).
const MODES: [Mode; NMODES] = [Mode::Part, Mode::Assembly, Mode::World, Mode::Library, Mode::Art, Mode::Assets];

impl Mode {
    fn i(self) -> usize {
        self as usize
    }
    fn name(self) -> &'static str {
        ["Part", "Library", "Art", "Assembly", "Assets", "World"][self.i()]
    }
}

/// What undo puts back.
#[derive(Clone)]
enum Snap {
    Part(Part),
    Lib(Vec<Entry>),
    Art(Art),
    Board(Assembly),
    World(Atlas),
    /// A rename done across the whole project, as the rename that undoes it: (thing, from, to).
    Rename(bool, String, String),
}

/// Something that throws away unsaved work, so it asks first.
#[derive(Clone, PartialEq, Debug)]
enum Act {
    Quit,
    NewPart(String, i32, i32, i32),
    NewArt(String, i32, i32),
    NewAssembly(String),
    OpenPart(String),
    OpenArt(String),
    OpenAssembly(String),
    Project(String),
    NewWorld(String, i32, i32),
    OpenWorld(String),
    ImportWorld(String),
    /// Bake the assembly into the Part tab (which would lose unsaved work there).
    Bake,
    /// Move a file to the trash folder, or remove a library entry. Asked, but not about unsaved work.
    DeleteAsset(assets::Cat, String),
    /// Save over a file that was not the one this document came from.
    Overwrite(Mode),
    /// Rename a library entry that parts use: (thing, old, new).
    Rename(bool, String, String),
    /// Quit with nothing unsaved: asked, so one Esc too many does not close the window.
    QuitClean,
}

#[derive(Clone, Copy, PartialEq)]
enum Listing {
    Parts,
    Arts,
    Assemblies,
    Projects,
    /// The part to add to the assembly board.
    AddPart,
    /// A project whose library entries are copied into this one.
    ImportLib,
    Worlds,
    /// A part or assembly to put in the world.
    PlaceInWorld,
}

struct Picker {
    what: Listing,
    items: Vec<String>,
    sel: usize,
    filter: String,
}

/// In the project picker, the line that makes a new project of what is typed.
const NEW_PROJECT: &str = "+ new project: ";

impl Picker {
    fn shown(&self) -> Vec<String> {
        let f = self.filter.to_lowercase();
        let mut v: Vec<String> = self.items.iter().filter(|s| s.to_lowercase().contains(&f)).cloned().collect();
        let typed = self.filter.trim();
        if self.what == Listing::Projects && !typed.is_empty() && !self.items.iter().any(|s| s.eq_ignore_ascii_case(typed)) {
            v.push(format!("{NEW_PROJECT}{typed}"));
        }
        v
    }
}

/// A place on screen the mouse can click.
#[derive(Clone, Copy, PartialEq)]
enum Hit {
    Mode(Mode),
    Tile(Tile),
    Mat(usize),
    Thing(usize),
    Colour(usize),
    Lib(usize),
    Item(usize),
    LookGroup(usize),
    LookGlyph(usize),
    LookInk(usize),
    LookPaper(usize),
    LookFocus(look::Focus),
    LookOk,
    LookCancel,
    SearchHit(usize),
    FormField(usize),
    Asset(usize),
    Placement(usize),
}

#[derive(Clone, PartialEq)]
enum Ask {
    New,
    Rename,
    Tags,
    Colours,
    NewEntry(bool),
    SocketTag,
    /// A new name for the part in the Part tab.
    PartName,
    /// The words the library or the asset list is narrowed to.
    Filter,
    /// A new name for the asset selected in the Assets tab.
    AssetRename,
    /// "role count [width depth]": parts of a role scattered over a plot, on the board.
    Scatter,
}

const TILES: [(&str, Tile); 7] = [("wall", Tile::Wall), ("floor", Tile::Floor), ("open", Tile::Open), ("up", Tile::StairUp), ("down", Tile::StairDown), ("ramp", Tile::Ramp), ("u/d", Tile::StairUpDown)];

// The help for each tab, at most 76 columns wide so it fits an 80-column window.
const HELP_PART: &[&str] = &[
    "Arrows or mouse move.  Space or left-click paints.  Del or right-click",
    "clears.      Brush: w wall  f floor  o open  u stair up  n stair down",
    "U both ways  p ramp      t takes the brush from the cursor",
    "[ ] material   { } thing   k things on/off   g its look (glyph, colours)",
    "",
    "r rectangle, b room: press at one corner and again at the other",
    "r then C copies the rectangle, X cuts it; P pastes at the cursor",
    "F flood fill    y mirror while painting    c copy the level below up here",
    "Whole part: R turn  H V mirror  Z size or shift  N rename  i its use",
    "Levels: PgUp PgDn or wheel    + a level on top    - remove the top one",
    "Sockets: s add (again: turn it)  x remove  e tag  j J jump.  Parts snap",
    "         where their sockets face each other and the tags match.",
    "",
    "^Z undo  ^Y redo  ^S save  ^A save all  ^N new  ^O open  ^P project",
];

const HELP_LIBRARY: &[&str] = &[
    "Materials (wall and floor glyphs) and things.  Up Down, mouse or wheel.",
    "m new material   k new thing   d duplicate   r rename   e tags   Del remove",
    "g the look: any glyph the engine offers (^F searches), ink and paper",
    "G the same, starting on the floor glyph",
    "c colours as numbers: 200 150 90 / 20 18 16   (ink / paper)",
    "1 2 red down, up   3 4 green   5 6 blue    with Alt or Ctrl: the paper",
    "/ filter by name or tag       I copy entries from another project",
    "A ! marks a problem.  Renaming renames it in every part that uses it.",
    "",
    "^S save the library   ^Z undo   ^Y redo   ^P project",
];

const HELP_ART: &[&str] = &[
    "Arrows or mouse move.  Space or left-click paints.  Del or right-click",
    "clears.    g glyph and colours (^F searches)    t takes them from the cursor",
    "c C ink   v V paper    (or click the palette: left ink, right paper)",
    "Enter: type text at the cursor (Enter or Esc stops)",
    "",
    "r rectangle filled with the brush    b box in + - |    (two corners)",
    "F flood fill    y mirror (brackets and slashes turn)    Z size",
    "",
    "^S save  ^N new art  ^O open  ^Z undo  ^Y redo",
];

const HELP_ASSEMBLY: &[&str] = &[
    "Parts snapped together on their sockets: castles, towns, ships.",
    "Arrows move (Shift: 5)  PgUp PgDn level  [ ] pick a part, or click one",
    "a  add a part: shown where a socket of it meets an open one on the board",
    "   Space: the next way it fits   m: by hand   r turn   f mirror",
    "   Enter puts it down   Esc cancels",
    "m move   r turn   f mirror   d copy   Del remove   s snap it on again",
    "o open it in the Part tab          B bake the board into one new part",
    "G scatter parts of a role as a generator would: role count [width depth]",
    "Gold arrows are open sockets, green joined.  Overlaps are in the panel.",
    "",
    "^S save the recipe (it names its parts)  ^N new  ^O open  ^Z undo",
];

const HELP_WORLD: &[&str] = &[
    "A world is an atlas of 32 m regions.  Parts placed here are saved on it,",
    "and a game generating from it builds the same things in the same places.",
    "Arrows move (Shift: 8)   PgUp PgDn look up or down a level   Home centre",
    "a  place a part or assembly: arrows move it, r turn, f mirror, PgUp PgDn",
    "   raise or lower it, Enter (or a second click) puts it down, Esc cancels",
    "m move the one under the cursor   d copy it   Del remove   [ ] the next",
    "o see as someone there would      t noon, dusk, night      v square cells",
    "",
    "^N new flat world    ^O open, or import an atlas (atlas editor)",
    "^S save   ^Z undo   ^Y redo",
];

const HELP_ASSETS: &[&str] = &[
    "Everything in the project: materials, things, parts, assemblies, worlds.",
    "Up Down PgUp PgDn Home End choose        Enter opens it in its own tab",
    "/ filter    n next problem    c read the folders again",
    "r rename (what names it follows)    d copy    Del to trash/ (asks first)",
    "K add a starter kit of parts (never overwrites)",
    "! a problem: a missing material or part, a file that will not read...",
    "",
    "Trashed files go to <project>/trash, the file from before the session to",
    "<project>/backup, unsaved work to <project>/recovery.",
    "^Z undoes library changes.   ^S saves everything.",
];

struct Tokamak {
    project: String,
    dir: PathBuf,
    lib: Vec<Entry>,
    part: Part,
    mode: Mode,
    cx: i32,
    cy: i32,
    z: i32,
    poff: (i32, i32),
    tile: Tile,
    mat: usize,
    thing: usize,
    with_thing: bool,
    pick: usize,
    loff: i32,
    ask: Option<(Ask, String)>,
    /// The answer on offer is a whole name: the first character typed replaces it.
    fresh: bool,
    note: String,
    view: (i32, i32, i32, i32),
    art: Art,
    ax: i32,
    ay: i32,
    aoff: (i32, i32),
    ink: usize,
    paper: usize,
    aglyph: char,
    typing: bool,
    hist: [(Vec<Snap>, Vec<Snap>); NMODES],
    dirty: [bool; NMODES],
    /// The file name (without ending) each tab's document was opened from or last saved to, so
    /// saving over some other file can ask first.
    origin: [Option<String>; NMODES],
    /// The folder projects live in (`tokamak`; `--root` changes it).
    root: PathBuf,
    look: Option<look::Look>,
    form: Option<form::Form>,
    board: board::Board,
    assets: assets::Assets,
    world: world::WorldTab,
    keep: keep::Keep,
    /// Where Ctrl+O looks for atlases to bring in (the folder the atlas editor saves to).
    import_from: PathBuf,
    /// The words the library list is narrowed to.
    lib_filter: String,
    /// Whether the terminal is showing pure ASCII (so the editor can say its glyphs are folded).
    ascii_view: bool,
    confirm: Option<Act>,
    /// What the question in `confirm` should warn about (who uses the thing).
    warn: String,
    picker: Option<Picker>,
    help: bool,
    /// The first line of the help shown, when it is taller than the window.
    help_off: i32,
    /// A corner set by r or b, and whether it is a room (b).
    anchor: Option<(i32, i32, bool)>,
    mirror: bool,
    /// A mouse button is down and painting; whether that stroke has an undo step yet.
    stroke: bool,
    stroke_saved: bool,
    /// A rectangle of cells copied in the Part tab: width, and the cells row by row.
    clip: Option<(i32, Vec<Option<BpCell>>)>,
    hits: Vec<(i32, i32, i32, Hit)>,
    last_tag: String,
}

impl Tokamak {
    fn blank(project: &str, lib: Vec<Entry>) -> Tokamak {
        Tokamak {
            project: project.into(),
            dir: PathBuf::from("tokamak").join(project),
            lib,
            part: Part::new("untitled", 16, 10, 2),
            mode: Mode::Part,
            cx: 0,
            cy: 0,
            z: 0,
            poff: (0, 0),
            tile: Tile::Wall,
            mat: 0,
            thing: 0,
            with_thing: false,
            pick: 0,
            loff: 0,
            ask: None,
            fresh: false,
            note: String::new(),
            view: (0, 0, 0, 0),
            art: Art::new("logo", 40, 10),
            ax: 0,
            ay: 0,
            aoff: (0, 0),
            ink: 1,
            paper: 0,
            aglyph: '#',
            typing: false,
            hist: Default::default(),
            dirty: [false; NMODES],
            origin: Default::default(),
            root: PathBuf::from("tokamak"),
            look: None,
            form: None,
            board: board::Board::new(),
            assets: assets::Assets::default(),
            world: world::WorldTab::new(),
            keep: keep::Keep::default(),
            import_from: PathBuf::from("."),
            lib_filter: String::new(),
            ascii_view: false,
            confirm: None,
            warn: String::new(),
            picker: None,
            help: false,
            help_off: 0,
            anchor: None,
            mirror: false,
            stroke: false,
            stroke_saved: false,
            clip: None,
            hits: Vec::new(),
            last_tag: "wall".into(),
        }
    }

    /// The projects in the root folder.
    fn list_projects(&self) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(&self.root).into_iter().flatten().flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    /// Opens a project (making it if new), with its most recent part, art, assembly and world.
    fn load_project(&mut self, project: &str) -> io::Result<()> {
        let dir = self.root.join(project);
        for sub in ["parts", "art", "assemblies", "worlds"] {
            fs::create_dir_all(dir.join(sub))?;
        }
        let lib_path = dir.join("library.tlib");
        if !lib_path.exists() {
            write_atomic(&lib_path, SEED_LIBRARY)?;
        }
        let lib = parse_library(&fs::read_to_string(&lib_path)?).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("{}: {e}", lib_path.display())))?;
        let mut fresh = Tokamak::blank(project, lib);
        fresh.root = self.root.clone();
        fresh.import_from = self.import_from.clone();
        fresh.keep.backed_up = std::mem::take(&mut self.keep.backed_up);
        let mode = self.mode;
        *self = fresh;
        self.mode = mode;
        self.dir = dir;
        let _ = fs::write(self.root.join(".last"), project);
        let (mut opened, mut failed) = (Vec::new(), Vec::new());
        let kinds: [(&str, &str, &str, fn(&mut Tokamak, &str) -> bool); 4] =
            [("parts", "tpart", "part", Tokamak::open_part), ("art", "tart", "art", Tokamak::open_art), ("assemblies", "tasm", "assembly", Tokamak::open_assembly), ("worlds", "atlas", "world", Tokamak::open_world)];
        for (folder, ext, word, open) in kinds {
            if let Some(name) = list_files(&self.dir.join(folder), ext).first() {
                if open(self, name) {
                    opened.push(format!("{word} {name}"));
                } else {
                    failed.push(std::mem::take(&mut self.note));
                }
            }
        }
        self.scan_assets();
        self.note = if !failed.is_empty() {
            format!("Project {project}. {}", failed.join("  "))
        } else if opened.is_empty() {
            format!("Project {project}. Ctrl+N starts a part, Assets (K) adds a starter kit, ? shows every key.")
        } else {
            format!("{project}: back to {}", opened.join(", "))
        };
        self.find_recovery();
        Ok(())
    }

    /// Asks a question in the footer, offering `text` as the answer. A name on offer (rename, a
    /// socket's tag) is replaced by the first character typed; Backspace edits it instead.
    fn ask_with(&mut self, what: Ask, text: String) {
        self.fresh = !text.is_empty() && matches!(what, Ask::Rename | Ask::PartName | Ask::SocketTag | Ask::AssetRename);
        self.ask = Some((what, text));
    }

    fn mats(&self) -> Vec<usize> {
        (0..self.lib.len()).filter(|&i| !self.lib[i].kind).collect()
    }
    fn kinds(&self) -> Vec<usize> {
        (0..self.lib.len()).filter(|&i| self.lib[i].kind).collect()
    }
    /// Whether library entry `i` passes the library filter (name or tags contain the words).
    fn in_filter(&self, i: usize) -> bool {
        let f = self.lib_filter.trim().to_lowercase();
        let e = &self.lib[i];
        f.is_empty() || e.name.to_lowercase().contains(&f) || e.tags.iter().any(|t| t.to_lowercase().contains(&f))
    }
    /// The library in the order it is shown: materials, then kinds (only those passing the filter).
    fn order(&self) -> Vec<usize> {
        let mut v = self.mats();
        v.extend(self.kinds());
        v.retain(|&i| self.in_filter(i));
        v
    }
    fn entry(&self, name: &str, kind: bool) -> Option<&Entry> {
        self.lib.iter().find(|e| e.kind == kind && e.name == name)
    }
    fn mat_name(&self) -> String {
        let mats = self.mats();
        mats.get(self.mat % mats.len().max(1)).map(|&i| self.lib[i].name.clone()).unwrap_or_default()
    }
    fn brush(&self) -> Option<BpCell> {
        let kinds = self.kinds();
        let things = if self.with_thing { kinds.get(self.thing % kinds.len().max(1)).map(|&i| vec![self.lib[i].name.clone()]).unwrap_or_default() } else { vec![] };
        Some(BpCell { tile: self.tile, mat: if self.tile == Tile::Open { String::new() } else { self.mat_name() }, things })
    }

    // -- undo, and work not yet saved --

    fn snap(&self, mode: Mode) -> Snap {
        match mode {
            Mode::Part => Snap::Part(self.part.clone()),
            Mode::Library | Mode::Assets => Snap::Lib(self.lib.clone()),
            Mode::Art => Snap::Art(self.art.clone()),
            Mode::Assembly => Snap::Board(self.board.asm.clone()),
            Mode::World => Snap::World(self.world.recipe()),
        }
    }
    /// How many undo steps a tab keeps: fewer for a huge part or board.
    fn undo_depth(&self, mode: Mode) -> usize {
        let cells = match mode {
            Mode::Part => self.part.bp.cells.len(),
            Mode::Art => self.art.cells.len(),
            Mode::Assembly => self.board.asm.items.iter().map(|it| it.part.bp.cells.len() * 2).sum(),
            Mode::World => self.world.atlas.elevation.len() * 4,
            Mode::Library | Mode::Assets => 1,
        };
        (UNDO_CELLS / cells.max(1)).clamp(8, UNDO_DEPTH)
    }
    /// Adds an undo step to a tab (so what could be redone is forgotten).
    fn push_step(&mut self, mode: Mode, s: Snap) {
        let depth = self.undo_depth(mode);
        let (undo, redo) = &mut self.hist[mode.i()];
        undo.push(s);
        if undo.len() > depth {
            undo.drain(..undo.len() - depth);
        }
        redo.clear();
    }
    /// Call before any change: it can be undone, and it marks the work unsaved.
    fn checkpoint(&mut self) {
        self.checkpoint_in(self.mode);
    }
    /// The same for a change to the document of another tab (the look dialog changes the
    /// library even when it was opened from the Part tab).
    fn checkpoint_in(&mut self, mode: Mode) {
        let mode = if mode == Mode::Assets { Mode::Library } else { mode };
        let s = self.snap(mode);
        self.push_step(mode, s);
        self.dirty[mode.i()] = true;
        if matches!(mode, Mode::Library | Mode::World) {
            self.world.touch(); // the world's picture is made of them
        }
    }
    /// Takes back a checkpoint that nothing came of (a move cancelled, say).
    fn drop_checkpoint(&mut self, mode: Mode, was_dirty: bool) {
        self.hist[mode.i()].0.pop();
        self.dirty[mode.i()] = was_dirty;
    }
    fn undo(&mut self, back: bool) {
        // Something being placed or moved is let go first: undo then means "never mind".
        if self.mode == Mode::Assembly && (self.board.pending.is_some() || self.board.moving.is_some()) {
            return self.board_abandon();
        }
        if self.mode == Mode::World && self.world.ghost.is_some() {
            return self.world_cancel();
        }
        // The Assets tab changes the library, so that is what its undo undoes.
        let mode = if self.mode == Mode::Assets { Mode::Library } else { self.mode };
        let m = mode.i();
        let popped = if back { self.hist[m].0.pop() } else { self.hist[m].1.pop() };
        let Some(s) = popped else {
            self.note = format!("Nothing to {}", if back { "undo" } else { "redo" });
            return;
        };
        if let Snap::Rename(kind, from, to) = s {
            let files = self.apply_rename(kind, &from, &to);
            let again = Snap::Rename(kind, to.clone(), from.clone());
            if back { self.hist[m].1.push(again) } else { self.hist[m].0.push(again) }
            self.note = format!("{from} is {to} again{}", if files > 0 { format!(", in {files} part file(s) too") } else { String::new() });
            return;
        }
        let cur = self.snap(mode);
        if back { self.hist[m].1.push(cur) } else { self.hist[m].0.push(cur) }
        match s {
            Snap::Part(p) => self.part = p,
            Snap::Lib(l) => self.lib = l,
            Snap::Art(a) => self.art = a,
            Snap::Board(a) => {
                self.board.asm = a;
                self.board.sel = self.board.sel.min(self.board.asm.items.len().saturating_sub(1));
            }
            Snap::World(a) => self.world.atlas = a,
            Snap::Rename(..) => {} // handled above
        }
        self.dirty[m] = true;
        self.cx = self.cx.min(self.part.bp.w - 1);
        self.cy = self.cy.min(self.part.bp.h - 1);
        self.z = self.z.min(self.part.bp.d - 1);
        self.ax = self.ax.min(self.art.w - 1);
        self.ay = self.ay.min(self.art.h - 1);
        self.pick = self.pick.min(self.lib.len().saturating_sub(1));
        self.note = if back { "Undone".into() } else { "Redone".into() };
        if matches!(mode, Mode::Library | Mode::World) {
            self.world.touch();
        }
        if mode == Mode::Library {
            self.dirty[m] = self.library_differs();
            self.scan_assets();
        }
    }
    fn guard(&mut self, act: Act) -> Flow {
        let unsaved = match act {
            Act::Quit | Act::Project(_) => self.dirty.iter().any(|d| *d),
            Act::NewPart(..) | Act::OpenPart(_) | Act::Bake => self.dirty[Mode::Part.i()],
            Act::NewArt(..) | Act::OpenArt(_) => self.dirty[Mode::Art.i()],
            Act::NewAssembly(_) | Act::OpenAssembly(_) => self.dirty[Mode::Assembly.i()],
            Act::NewWorld(..) | Act::OpenWorld(_) | Act::ImportWorld(_) => self.dirty[Mode::World.i()],
            Act::DeleteAsset(..) | Act::Overwrite(_) | Act::Rename(..) | Act::QuitClean => false,
        };
        if unsaved {
            self.confirm = Some(act);
            return Flow::Continue;
        }
        self.run(act)
    }
    fn run(&mut self, act: Act) -> Flow {
        match act {
            Act::Quit | Act::QuitClean => {
                self.clear_recovery();
                return Flow::Quit;
            }
            Act::NewPart(name, w, h, d) => {
                self.part = Part::new(&name, w, h, d);
                (self.cx, self.cy, self.z) = (0, 0, 0);
                self.reset(Mode::Part);
                self.origin[Mode::Part.i()] = None;
                self.note = format!("New part {name}, {w} x {h}, {d} level(s){}", self.taken_note("parts", &name, "tpart"));
            }
            Act::NewArt(name, w, h) => {
                self.art = Art::new(&name, w, h);
                (self.ax, self.ay) = (0, 0);
                self.reset(Mode::Art);
                self.origin[Mode::Art.i()] = None;
                self.note = format!("New art {name}, {w} x {h}{}", self.taken_note("art", &name, "tart"));
            }
            Act::NewAssembly(name) => {
                self.new_assembly(&name);
                self.note += &self.taken_note("assemblies", &name, "tasm");
            }
            Act::NewWorld(name, w, h) => {
                self.new_world(&name, w, h);
                self.note += &self.taken_note("worlds", &name, "atlas");
            }
            Act::OpenPart(name) => {
                self.open_part(&name);
            }
            Act::OpenArt(name) => {
                self.open_art(&name);
            }
            Act::OpenAssembly(name) => {
                self.open_assembly(&name);
            }
            Act::OpenWorld(name) => {
                self.open_world(&name);
            }
            Act::ImportWorld(stem) => self.import_world(&stem),
            Act::Bake => self.bake(),
            Act::DeleteAsset(cat, name) => self.delete_asset(cat, &name),
            Act::Overwrite(mode) => {
                // Another file is about to be written over: a fresh copy of it goes to backup/.
                if let Some((path, ..)) = self.doc(mode) {
                    self.keep.backed_up.remove(&path);
                }
                self.write_doc(mode);
            }
            Act::Rename(kind, old, new) => {
                let files = self.apply_rename(kind, &old, &new);
                self.push_step(Mode::Library, Snap::Rename(kind, new.clone(), old.clone()));
                self.note = if files > 0 {
                    format!("Renamed {old} to {new} and saved it in {files} part file(s); Ctrl+Z renames it back")
                } else {
                    format!("Renamed {old} to {new}")
                };
            }
            Act::Project(raw) => {
                // Project names become folder names too (the picker's filter is free text).
                let (name, changed) = clean_file_name(&raw);
                if let Err(e) = self.load_project(&name) {
                    self.note = format!("Could not open project {name}: {e}");
                } else if changed {
                    self.note = format!("{} (project name changed from {raw} to {name})", self.note);
                }
            }
        }
        Flow::Continue
    }
    /// A warning when a new document takes the name of a file already saved.
    fn taken_note(&self, folder: &str, name: &str, ext: &str) -> String {
        let taken = self.dir.join(folder).join(format!("{name}.{ext}")).exists();
        if taken { format!(" ({name}.{ext} is already saved: Ctrl+S asks before writing over it)") } else { String::new() }
    }
    fn reset(&mut self, mode: Mode) {
        self.hist[mode.i()] = Default::default();
        self.dirty[mode.i()] = false;
        self.anchor = None;
        if mode == Mode::Assembly {
            self.board.pending = None;
            self.board.moving = None;
        }
        if mode == Mode::World {
            self.world.ghost = None;
        }
    }
    fn open_part(&mut self, name: &str) -> bool {
        match tachyon::place::load_part(&self.dir, name) {
            Ok(mut p) => {
                // The file's name is the part's name: assemblies and worlds go by it.
                let was = std::mem::replace(&mut p.bp.name, name.to_string());
                self.part = p;
                (self.cx, self.cy, self.z) = (0, 0, 0);
                self.reset(Mode::Part);
                self.origin[Mode::Part.i()] = Some(name.to_string());
                self.note = if was == name { format!("Opened part {name}") } else { format!("Opened part {name} (its name line said {was})") };
                true
            }
            Err(e) => {
                self.note = format!("Could not open part {name}: {e}");
                false
            }
        }
    }
    fn open_art(&mut self, name: &str) -> bool {
        let path = self.dir.join("art").join(format!("{name}.tart"));
        match fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|s| Art::from_text(&s)) {
            Ok(mut a) => {
                a.name = name.to_string();
                self.art = a;
                (self.ax, self.ay) = (0, 0);
                self.reset(Mode::Art);
                self.origin[Mode::Art.i()] = Some(name.to_string());
                self.note = format!("Opened art {name}");
                true
            }
            Err(e) => {
                self.note = format!("Could not open art {name}: {e}");
                false
            }
        }
    }

    /// Where a tab's document is saved (folder, name, file ending), if it has one.
    fn doc_file(&self, mode: Mode) -> Option<(&'static str, String, &'static str)> {
        Some(match mode {
            Mode::Part => ("parts", self.part.bp.name.clone(), "tpart"),
            Mode::Library => ("", "library".into(), "tlib"),
            Mode::Art => ("art", self.art.name.clone(), "tart"),
            Mode::Assembly => ("assemblies", self.board.asm.name.clone(), "tasm"),
            Mode::World if self.world.loaded => ("worlds", self.world.atlas.name.clone(), "atlas"),
            Mode::World | Mode::Assets => return None,
        })
    }
    /// Where a tab's document is saved, the name it is saved under, and its text.
    fn doc(&self, mode: Mode) -> Option<(PathBuf, String, String)> {
        let (folder, name, ext) = self.doc_file(mode)?;
        let text = match mode {
            Mode::Part => self.part.text(),
            Mode::Library => library_text(&self.project, &self.lib),
            Mode::Art => self.art.text(),
            // A part taken off the board to be snapped again is still part of the recipe.
            Mode::Assembly => self.board.recipe().text(),
            Mode::World => self.world.recipe().to_text(),
            Mode::Assets => return None,
        };
        let path = if folder.is_empty() { self.dir.join(format!("{name}.{ext}")) } else { self.dir.join(folder).join(format!("{name}.{ext}")) };
        Some((path, name, text))
    }
    /// Saves a tab's document. Saving over a file that is not the one it came from asks first;
    /// the answer is whether it was written.
    fn save(&mut self, mode: Mode) -> bool {
        if mode == Mode::Assets {
            return self.save_all();
        }
        let Some((path, stem, _)) = self.doc(mode) else {
            self.note = "No world open to save: Ctrl+N makes one".into();
            return true;
        };
        if mode != Mode::Library && path.exists() && self.origin[mode.i()].as_deref() != Some(stem.as_str()) {
            self.confirm = Some(Act::Overwrite(mode));
            return false;
        }
        self.write_doc(mode)
    }
    fn write_doc(&mut self, mode: Mode) -> bool {
        let Some((path, stem, text)) = self.doc(mode) else { return true };
        match self.save_file(&path, &text) {
            Ok(()) => {
                self.dirty[mode.i()] = false;
                let inside = path.strip_prefix(&self.dir).unwrap_or(&path).to_string_lossy().replace('\\', "/");
                self.note = format!("Saved {}/{inside}", self.project);
                if mode != Mode::Library {
                    self.origin[mode.i()] = Some(stem.clone());
                }
                if mode == Mode::Part {
                    self.refresh_board(&stem);
                    if let Some(warning) = self.unsaved_materials() {
                        self.note = format!("{}. {warning}", self.note);
                    }
                }
                // Parts and the library change what the world shows.
                self.world.touch();
                self.scan_assets();
                // An entry removed from the library leaves the parts that used it in the red.
                if mode == Mode::Library {
                    let lacking = self.assets.rows.iter().filter(|r| r.cat == assets::Cat::Part && r.bad.iter().any(|b| b.contains("does not have"))).count();
                    if lacking > 0 {
                        self.note = format!("{}. {lacking} part(s) use entries it no longer has (Assets shows which)", self.note);
                    }
                }
                self.write_recovery();
                true
            }
            Err(e) => {
                self.note = format!("Could not save: {e}");
                false
            }
        }
    }
    /// Saves everything with unsaved work, the library first. True when all of it was written.
    fn save_all(&mut self) -> bool {
        let (mut all, mut done) = (true, Vec::new());
        for m in [Mode::Library, Mode::Part, Mode::Assembly, Mode::World, Mode::Art] {
            if !self.dirty[m.i()] {
                continue;
            }
            if self.save(m) {
                done.push(self.doc_file(m).map_or(String::new(), |(_, name, ext)| format!("{name}.{ext}")));
            } else {
                all = false;
            }
            if self.confirm.is_some() {
                break; // one question at a time
            }
        }
        if done.len() > 1 {
            self.note = format!("Saved {}", done.join(", "));
        }
        all
    }
    /// Materials and things the part uses that only the unsaved library has.
    fn unsaved_materials(&self) -> Option<String> {
        if !self.dirty[Mode::Library.i()] {
            return None;
        }
        let saved = parse_library(&fs::read_to_string(self.dir.join("library.tlib")).ok()?).ok()?;
        let missing = self.part.problems(&saved).len().saturating_sub(self.part.problems(&self.lib).len());
        (missing > 0).then(|| format!("It uses {missing} library entr{} not saved yet: Ctrl+A saves both", if missing == 1 { "y" } else { "ies" }))
    }

    /// Renames library entry `i`. An entry parts use is renamed in them too, so it asks first.
    fn rename_entry(&mut self, i: usize, new: &str) {
        let new = new.trim().to_string();
        let Some(e) = self.lib.get(i) else { return };
        let (kind, old) = (e.kind, e.name.clone());
        if let Err(note) = if kind { check_thing_name(&new) } else { check_name(&new) } {
            self.note = note;
            return;
        }
        if old == new {
            return;
        }
        if self.lib.iter().any(|o| o.kind == kind && o.name == new) {
            self.note = format!("There is already a {} called {new}", if kind { "thing" } else { "material" });
            return;
        }
        let used = self.users_of_entry(kind, &old);
        if used.is_empty() {
            self.run(Act::Rename(kind, old, new));
        } else {
            self.warn = format!("Used by {}.", used.join(", "));
            self.confirm = Some(Act::Rename(kind, old, new));
        }
    }

    // -- painting parts --

    /// Sets a cell on the current level, and its mirror image when mirroring.
    fn put(&mut self, x: i32, y: i32, cell: Option<BpCell>) {
        let z = self.z;
        for x in if self.mirror { vec![x, self.part.bp.w - 1 - x] } else { vec![x] } {
            if self.part.inside(x, y) {
                let i = self.part.idx(x, y, z);
                self.part.bp.cells[i] = cell.clone();
            }
        }
    }
    fn paint(&mut self, cell: Option<BpCell>) {
        self.put(self.cx, self.cy, cell);
    }
    /// Whether painting `cell` at the cursor (and its mirror image) would change anything, so a
    /// press that changes nothing leaves no undo step and no unsaved mark.
    fn would_change(&self, cell: &Option<BpCell>) -> bool {
        let xs = if self.mirror { vec![self.cx, self.part.bp.w - 1 - self.cx] } else { vec![self.cx] };
        xs.iter().any(|&x| self.part.inside(x, self.cy) && &self.part.bp.cells[self.part.idx(x, self.cy, self.z)] != cell)
    }
    /// One key press of painting (`None` clears).
    fn paint_step(&mut self, cell: Option<BpCell>) {
        if self.would_change(&cell) {
            self.checkpoint_in(Mode::Part);
            self.paint(cell);
        }
    }
    /// One cell of a mouse stroke: the whole stroke is one undo step.
    fn stroke_step(&mut self, cell: Option<BpCell>) {
        if self.would_change(&cell) {
            if !self.stroke_saved {
                self.checkpoint_in(Mode::Part);
                self.stroke_saved = true;
            }
            self.paint(cell);
        }
    }
    /// The rectangle from the anchor to the cursor: the brush, or a room (walls round, floor in).
    fn part_rect(&mut self, (x0, y0, room): (i32, i32, bool)) {
        self.checkpoint();
        let (xa, xb, ya, yb) = (x0.min(self.cx), x0.max(self.cx), y0.min(self.cy), y0.max(self.cy));
        let brush = self.brush();
        let mat = self.mat_name();
        for y in ya..=yb {
            for x in xa..=xb {
                let edge = x == xa || x == xb || y == ya || y == yb;
                let cell = if room { Some(BpCell { tile: if edge { Tile::Wall } else { Tile::Floor }, mat: mat.clone(), things: vec![] }) } else { brush.clone() };
                self.put(x, y, cell);
            }
        }
        self.note = format!("{} {} x {}", if room { "Room" } else { "Rectangle" }, xb - xa + 1, yb - ya + 1);
    }
    /// Copies (or cuts) the cells between the corner and the cursor on this level.
    fn part_copy(&mut self, cut: bool) {
        let Some((x0, y0, _)) = self.anchor.take() else {
            self.note = "r at one corner first, move, then C copies (X cuts)".into();
            return;
        };
        let (xa, xb, ya, yb) = (x0.min(self.cx), x0.max(self.cx), y0.min(self.cy), y0.max(self.cy));
        let mut cells = Vec::new();
        for y in ya..=yb {
            for x in xa..=xb {
                cells.push(self.part.bp.cells[self.part.idx(x, y, self.z)].clone());
            }
        }
        self.clip = Some((xb - xa + 1, cells));
        if cut {
            self.checkpoint_in(Mode::Part);
            for y in ya..=yb {
                for x in xa..=xb {
                    self.put(x, y, None);
                }
            }
        }
        self.note = format!("{} {} x {}: P pastes it with its top left at the cursor", if cut { "Cut" } else { "Copied" }, xb - xa + 1, yb - ya + 1);
    }
    /// Puts the copied cells down with their top left at the cursor; what would fall outside the
    /// part is left off. Cells that were empty leave what is there.
    fn part_paste(&mut self) {
        let Some((w, cells)) = self.clip.clone() else {
            self.note = "Nothing copied yet: r at one corner, move, then C".into();
            return;
        };
        self.checkpoint_in(Mode::Part);
        let mut outside = 0;
        for (i, cell) in cells.into_iter().enumerate() {
            let (x, y) = (self.cx + i as i32 % w, self.cy + i as i32 / w);
            if cell.is_none() {
                continue;
            }
            if self.part.inside(x, y) {
                self.put(x, y, cell);
            } else {
                outside += 1;
            }
        }
        self.note = if outside > 0 { format!("Pasted; {outside} cell(s) fell outside the part") } else { "Pasted".into() };
    }
    fn part_flood(&mut self) {
        self.checkpoint();
        let p = &self.part;
        let (z, b) = (self.z, self.brush());
        let mut seeds = vec![(self.cx, self.cy)];
        if self.mirror {
            seeds.push((p.bp.w - 1 - self.cx, self.cy));
        }
        let mut cells = Vec::new();
        for (sx, sy) in seeds {
            let target = p.bp.cells[p.idx(sx, sy, z)].clone();
            cells.extend(flood(p.bp.w, p.bp.h, sx, sy, |x, y| p.bp.cells[p.idx(x, y, z)] == target));
        }
        let n = cells.len();
        for (x, y) in cells {
            let i = self.part.idx(x, y, z);
            self.part.bp.cells[i] = b.clone();
        }
        self.note = format!("Filled {n} cells");
    }

    // -- painting art --

    fn art_set(&mut self, x: i32, y: i32, ch: char) {
        let c = Cell::new(ch, PALETTE[self.ink], PALETTE[self.paper]);
        let mut at = vec![(x, ch)];
        if self.mirror {
            at.push((self.art.w - 1 - x, flip(ch)));
        }
        for (x, ch) in at {
            if self.art.inside(x, y) {
                self.art.cells[(y * self.art.w + x) as usize] = Cell { ch, ..c };
            }
        }
    }
    fn art_put(&mut self, ch: char) {
        self.art_set(self.ax, self.ay, ch);
    }
    /// Blanks the cell (and its mirror image): no glyph and the plain colours, whatever the brush.
    fn art_clear(&mut self) {
        let (ink, paper) = (self.ink, self.paper);
        (self.ink, self.paper) = (1, 0);
        self.art_put(' ');
        (self.ink, self.paper) = (ink, paper);
    }
    /// Whether painting or clearing the cell under the cursor would change it.
    fn art_would_change(&self, ch: Option<char>) -> bool {
        let want = match ch {
            Some(ch) => Cell::new(ch, PALETTE[self.ink], PALETTE[self.paper]),
            None => Cell::new(' ', PALETTE[1], PALETTE[0]),
        };
        let xs = if self.mirror { vec![self.ax, self.art.w - 1 - self.ax] } else { vec![self.ax] };
        xs.iter().any(|&x| {
            let now = self.art.cells[(self.ay * self.art.w + x) as usize];
            let want = if x == self.ax { want } else { Cell { ch: ch.map_or(' ', flip), ..want } };
            now != want
        })
    }
    /// Paints (or, with `None`, clears) the cell under the cursor as one undo step, or as part of
    /// the mouse stroke that already has one.
    fn art_step(&mut self, ch: Option<char>, stroke: bool) {
        if !self.art_would_change(ch) {
            return;
        }
        if !stroke || !self.stroke_saved {
            self.checkpoint_in(Mode::Art);
            self.stroke_saved = stroke;
        }
        match ch {
            Some(ch) => self.art_put(ch),
            None => self.art_clear(),
        }
    }
    fn art_rect(&mut self, (x0, y0, boxed): (i32, i32, bool)) {
        self.checkpoint();
        let (xa, xb, ya, yb) = (x0.min(self.ax), x0.max(self.ax), y0.min(self.ay), y0.max(self.ay));
        for y in ya..=yb {
            for x in xa..=xb {
                let (ex, ey) = (x == xa || x == xb, y == ya || y == yb);
                let ch = match (boxed, ex, ey) {
                    (false, _, _) => self.aglyph,
                    (true, true, true) => '+',
                    (true, false, true) => '-',
                    (true, true, false) => '|',
                    _ => continue,
                };
                self.art_set(x, y, ch);
            }
        }
    }
    fn art_flood(&mut self) {
        self.checkpoint();
        let a = &self.art;
        let target = a.cells[(self.ay * a.w + self.ax) as usize];
        let cells = flood(a.w, a.h, self.ax, self.ay, |x, y| a.cells[(y * a.w + x) as usize] == target);
        let n = cells.len();
        for (x, y) in cells {
            self.art_set(x, y, self.aglyph);
        }
        self.note = format!("Filled {n} cells");
    }

    fn answer(&mut self, what: Ask, text: String) -> Flow {
        let t = text.trim().to_string();
        match what {
            Ask::New => {
                let v: Vec<&str> = t.split_whitespace().collect();
                let n = |i: usize, d: i32| v.get(i).and_then(|s| s.parse().ok()).unwrap_or(d);
                if let Some(raw) = v.first() {
                    // The name becomes a file name, so make it safe and say what changed.
                    let (name, changed) = clean_file_name(raw);
                    let act = match self.mode {
                        Mode::Art => Act::NewArt(name.clone(), n(1, 40).clamp(1, 300), n(2, 10).clamp(1, 200)),
                        Mode::Assembly => Act::NewAssembly(name.clone()),
                        Mode::World => Act::NewWorld(name.clone(), n(1, 6).clamp(1, 64), n(2, 4).clamp(1, 64)),
                        _ => Act::NewPart(name.clone(), n(1, 16).clamp(1, 200), n(2, 10).clamp(1, 200), n(3, 1).clamp(1, 32)),
                    };
                    let flow = self.guard(act);
                    if changed {
                        self.note = format!("{} (name changed from {raw} to {name}: it must be a safe file name)", self.note);
                    }
                    return flow;
                }
            }
            Ask::Rename => {
                if !t.is_empty() && self.pick < self.lib.len() {
                    self.rename_entry(self.pick, &t);
                }
            }
            Ask::Tags => {
                if t.is_empty() || self.pick >= self.lib.len() {
                    return Flow::Continue;
                }
                // Reject text the library file could not read back, and say why.
                if let Some(note) = t.split_whitespace().find_map(|tag| check_tag(tag).err()) {
                    self.note = note;
                    return Flow::Continue;
                }
                self.checkpoint_in(Mode::Library);
                self.lib[self.pick].tags = t.split_whitespace().map(String::from).collect();
            }
            Ask::Colours => {
                if t.is_empty() || self.pick >= self.lib.len() {
                    return Flow::Continue;
                }
                let halves: Vec<&str> = t.split('/').collect();
                let fg = halves.first().and_then(|c| rgb(c));
                let bg = halves.get(1).map(|c| rgb(c));
                let (Some(fg), true) = (fg, halves.len() <= 2 && bg != Some(None)) else {
                    self.note = format!("Colours are r g b / r g b, each 0 to 255: '{t}' left as it was");
                    return Flow::Continue;
                };
                self.checkpoint_in(Mode::Library);
                let e = &mut self.lib[self.pick];
                e.fg = fg;
                if let Some(Some(bg)) = bg {
                    e.bg = bg;
                }
            }
            Ask::NewEntry(kind) => {
                let valid = if kind { check_thing_name(&t) } else { check_name(&t) };
                if let Err(note) = valid {
                    self.note = note;
                } else if self.lib.iter().any(|e| e.kind == kind && e.name == t) {
                    self.note = format!("There is already a {} called {t}", if kind { "thing" } else { "material" });
                } else {
                    self.checkpoint_in(Mode::Library);
                    self.lib.push(Entry { kind, name: t, glyph: if kind { '?' } else { '#' }, floor: '.', fg: INK, bg: if kind { Rgb(0, 0, 0) } else { BG }, tags: vec![] });
                    self.pick = self.lib.len() - 1;
                    self.lib_filter.clear();
                    self.note = "Now g for its look (glyph and colours), e for its tags".into();
                    self.open_look(self.pick, false);
                }
            }
            Ask::SocketTag => {
                self.checkpoint();
                let (x, y, z) = (self.cx, self.cy, self.z);
                let tag = if t.is_empty() { "any".to_string() } else { t.replace(' ', "-").replace('|', "-") };
                self.last_tag = tag.clone();
                // Changing the tag of a socket that is there keeps the way it faces.
                let had = self.part.socket_at(x, y, z).map(|i| self.part.sockets[i].dir);
                self.part.sockets.retain(|k| !(k.x == x && k.y == y && k.z == z));
                self.part.sockets.push(Socket { x, y, z, dir: had.unwrap_or(0), tag });
                self.note = if had.is_some() { "Socket tag changed".into() } else { "Socket added: s again turns it".into() };
            }
            Ask::PartName => {
                let (name, changed) = clean_file_name(&t);
                if t.is_empty() || name == self.part.bp.name {
                    return Flow::Continue;
                }
                self.checkpoint_in(Mode::Part);
                self.part.bp.name = name.clone();
                self.note = format!("The part is now called {name}{}; Ctrl+S saves it under that name (a file under the old name stays until you trash it in Assets)", if changed { " (cleaned to a safe file name)" } else { "" });
            }
            Ask::Filter => {
                if self.mode == Mode::Assets {
                    self.assets.filter = t;
                    let vis = self.assets.visible();
                    if let (false, Some(&first)) = (vis.contains(&self.assets.sel), vis.first()) {
                        self.assets.sel = first;
                    }
                } else {
                    self.lib_filter = t;
                    let order = self.order();
                    if let (false, Some(&first)) = (order.contains(&self.pick), order.first()) {
                        self.pick = first;
                    }
                }
            }
            Ask::AssetRename => {
                if let (false, Some(r)) = (t.is_empty(), self.assets.selected().cloned()) {
                    self.rename_asset(r.cat, &r.name, &t);
                }
            }
            Ask::Scatter => self.board_scatter(&t),
        }
        Flow::Continue
    }

    fn open_picker(&mut self, what: Listing) {
        let items = match what {
            Listing::Parts | Listing::AddPart => list_files(&self.dir.join("parts"), "tpart"),
            Listing::Arts => list_files(&self.dir.join("art"), "tart"),
            Listing::Assemblies => list_files(&self.dir.join("assemblies"), "tasm"),
            Listing::Projects => self.list_projects(),
            Listing::ImportLib => self.list_projects().into_iter().filter(|p| *p != self.project).collect(),
            Listing::Worlds => {
                let mut v = list_files(&self.dir.join("worlds"), "atlas");
                v.extend(list_files(&self.import_from, "atlas").into_iter().map(|n| format!("{n}{}", world::IMPORT_MARK)));
                v
            }
            Listing::PlaceInWorld => {
                let mut v = list_files(&self.dir.join("parts"), "tpart");
                v.extend(list_files(&self.dir.join("assemblies"), "tasm").into_iter().map(|n| format!("{n}{}", world::ASSEMBLY_MARK)));
                v
            }
        };
        self.picker = Some(Picker { what, items, sel: 0, filter: String::new() });
    }
    fn pick_item(&mut self, i: usize) -> Flow {
        let Some(p) = self.picker.take() else { return Flow::Continue };
        let shown = p.shown();
        let Some(name) = shown.get(i).cloned() else {
            self.note = "Nothing by that name".into();
            return Flow::Continue;
        };
        let name = name.strip_prefix(NEW_PROJECT).map_or(name.clone(), |n| n.replace(' ', "-"));
        match p.what {
            Listing::AddPart => {
                self.board_add(&name);
                Flow::Continue
            }
            Listing::ImportLib => {
                self.import_library(&name);
                Flow::Continue
            }
            Listing::Parts => {
                self.mode = Mode::Part;
                self.guard(Act::OpenPart(name))
            }
            Listing::Arts => {
                self.mode = Mode::Art;
                self.guard(Act::OpenArt(name))
            }
            Listing::Assemblies => {
                self.mode = Mode::Assembly;
                self.guard(Act::OpenAssembly(name))
            }
            Listing::Projects => self.guard(Act::Project(name)),
            Listing::Worlds => {
                self.mode = Mode::World;
                match name.strip_suffix(world::IMPORT_MARK) {
                    Some(stem) => self.guard(Act::ImportWorld(stem.to_string())),
                    None => self.guard(Act::OpenWorld(name)),
                }
            }
            Listing::PlaceInWorld => {
                self.world_add(&name);
                Flow::Continue
            }
        }
    }

    /// Copies the entries of another project's library that this one does not have.
    fn import_library(&mut self, from: &str) {
        let path = self.root.join(from).join("library.tlib");
        match fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| parse_library(&t)) {
            Err(e) => self.note = format!("Could not read the library of {from}: {e}"),
            Ok(theirs) => {
                let new: Vec<Entry> = theirs.into_iter().filter(|e| !self.lib.iter().any(|o| o.kind == e.kind && o.name == e.name)).collect();
                if new.is_empty() {
                    self.note = format!("{from} has nothing this library lacks");
                    return;
                }
                self.checkpoint_in(Mode::Library);
                let n = new.len();
                self.lib.extend(new);
                self.note = format!("Copied {n} entr{} from {from}; Ctrl+S saves the library", if n == 1 { "y" } else { "ies" });
            }
        }
    }

    fn picker_key(&mut self, k: KeyEvent) -> Flow {
        let Some(p) = self.picker.as_mut() else { return Flow::Continue };
        let n = p.shown().len().max(1);
        match k.key {
            Key::Esc => self.picker = None,
            Key::Enter => {
                let sel = p.sel;
                return self.pick_item(sel);
            }
            Key::Up => p.sel = (p.sel + n - 1) % n,
            Key::Down => p.sel = (p.sel + 1) % n,
            Key::Backspace => {
                p.filter.pop();
                p.sel = 0;
            }
            Key::Char(c) if !k.ctrl => {
                p.filter.push(c);
                p.sel = 0;
            }
            _ => {}
        }
        Flow::Continue
    }
}

impl Tokamak {
    /// Shows a tab. The Library and Assets tabs read the project again, so what they say is current.
    fn switch_mode(&mut self, md: Mode) {
        self.mode = md;
        self.typing = false;
        self.anchor = None;
        self.stroke = false;
        if matches!(md, Mode::Library | Mode::Assets) {
            self.scan_assets();
        }
    }

    /// The answer to the question in the footer. Unsaved work has y (throw it away) and s (save it
    /// first, going on only if all of it was written); other questions have y; any other key leaves
    /// things as they were.
    fn answer_confirm(&mut self, act: Act, k: KeyEvent) -> Flow {
        self.warn.clear();
        if act == Act::QuitClean {
            // A second Esc means it.
            if matches!(k.key, Key::Char('y') | Key::Esc | Key::Enter) {
                return self.run(act);
            }
            self.note = "Staying".into();
            return Flow::Continue;
        }
        let saves = !matches!(act, Act::DeleteAsset(..) | Act::Overwrite(_) | Act::Rename(..));
        match k.key {
            Key::Char('y') => {
                // Thrown away on purpose, so no recovery copy of it either.
                if matches!(act, Act::Quit | Act::Project(_)) {
                    self.clear_recovery();
                }
                self.run(act)
            }
            Key::Char('s') if saves => {
                if self.save_all() {
                    self.run(act)
                } else {
                    Flow::Continue
                }
            }
            _ => {
                self.note = if saves { "Kept it".into() } else { "Left as it was".into() };
                Flow::Continue
            }
        }
    }

    /// Whether a part is being put down on the board or in the world (it takes Esc and Tab).
    fn placing(&self) -> bool {
        match self.mode {
            Mode::Assembly => self.board.pending.is_some() || self.board.moving.is_some(),
            Mode::World => self.world.ghost.is_some(),
            _ => false,
        }
    }

    /// The footer's words, and whether they ask for something.
    fn footer(&self) -> (String, bool) {
        if !self.keep.found.is_empty() {
            return (self.recovery_prompt(), true);
        }
        if let Some(act) = &self.confirm {
            let text = match act {
                Act::DeleteAsset(c, n) => match c {
                    assets::Cat::Material | assets::Cat::Kind => format!("{} Remove the {} {n} from the library?   y: remove it   any other key: no   (Ctrl+Z brings it back)", self.warn, c.single()),
                    _ => format!("{} Move the {} {n} to the project's trash folder?   y: yes   any other key: no", self.warn, c.single()),
                },
                Act::Overwrite(m) => {
                    let file = self.doc_file(*m).map_or(String::new(), |(dir, name, ext)| format!("{dir}/{name}.{ext}"));
                    format!("{file} is already there.   y: write over it (a copy goes to backup/)   any other key: no")
                }
                Act::Rename(_, old, new) => format!("{} Rename {old} to {new} in them too, and save them?   y: yes   any other key: no   (Ctrl+Z renames back)", self.warn),
                Act::QuitClean => "Quit the Tokamak?   Esc or y: quit   any other key: stay".to_string(),
                _ => {
                    let unsaved: Vec<&str> = MODES.iter().filter(|m| self.dirty[m.i()]).map(|m| m.name()).collect();
                    format!("Unsaved: {}.   y: throw it away   s: save first   any other key: keep working", unsaved.join(", "))
                }
            };
            return (text.trim_start().to_string(), true);
        }
        if let Some((what, t)) = &self.ask {
            if self.fresh {
                let q = match what {
                    Ask::SocketTag => "Socket tag (what fits here: wall, door, deck...)",
                    Ask::PartName => "Part name",
                    _ => "Rename to",
                };
                return (format!("{q} > [{t}]   Enter keeps it, typing replaces it, Backspace edits"), true);
            }
            let text = match what {
                Ask::New => match self.mode {
                    Mode::Art => format!("New art: name width height (e.g. title 60 8) > {t}_"),
                    Mode::Assembly => format!("New assembly: name > {t}_"),
                    Mode::World => format!("New world: name [width height] in 32 m regions (e.g. isle 6 4) > {t}_"),
                    _ => format!("New part: name width height levels (e.g. tower 9 9 3) > {t}_"),
                },
                Ask::Rename | Ask::AssetRename => format!("Rename to > {t}_   (Ctrl+U clears)"),
                Ask::Tags => format!("Tags, spaces between > {t}_   (Ctrl+U clears)"),
                Ask::Colours => format!("Colours: r g b / r g b (ink / paper) > {t}_"),
                Ask::NewEntry(k) => format!("New {} name > {t}_", if *k { "thing" } else { "material" }),
                Ask::SocketTag => format!("Socket tag (what fits here: wall, door, deck...) > {t}_"),
                Ask::PartName => format!("Part name > {t}_   (Enter uses it; Esc leaves it)"),
                Ask::Filter => format!("Show only what has these words in its name or tags (empty shows all) > {t}_"),
                Ask::Scatter => format!("Scatter parts of a role over a plot: role count [width depth] > {t}_"),
            };
            return (text, true);
        }
        if self.anchor.is_some() {
            return ("Corner set: move to the other corner, then the same key again (or click). Esc drops it.".into(), true);
        }
        if let Some(p) = &self.picker {
            let extra = if p.what == Listing::Projects { "; a new name makes a new project" } else { "" };
            return (format!("Type to filter, Enter or click to choose, Esc to close{extra}"), false);
        }
        if self.note.is_empty() {
            return ("Ctrl+N new · Ctrl+O open · Tab: next tab".into(), false);
        }
        (self.note.clone(), false)
    }

    fn draw_footer(&self, f: &mut Frame) {
        let (fw, fh) = (f.width(), f.height());
        let (text, asking) = self.footer();
        let colour = if asking { GOLD } else { DIM };
        let width = (fw - 2).max(1);
        if text.chars().count() as i32 <= width {
            f.text_clip(1, fh - 1, width, &text, colour, BG);
            if !asking && (text.chars().count() as i32) < width - 10 {
                f.text_clip(fw - 8, fh - 1, 7, "? keys", DIM, BG);
            }
        } else {
            // Too long for one line: the line above takes the start of it.
            let lines = tachyon::ui::wrap(&text, width as usize);
            for (i, line) in lines.iter().take(2).enumerate() {
                f.text_clip(1, fh - 2 + i as i32, width, line, colour, BG);
            }
        }
    }

    /// The question about work kept from last time, where it cannot be missed.
    fn draw_recovery(&mut self, f: &mut Frame) {
        let lines = tachyon::ui::wrap(&self.recovery_prompt(), 56);
        let (w, h) = (60.min(f.width()), lines.len() as i32 + 4);
        let b = Rect { x: ((f.width() - w) / 2).max(0), y: ((f.height() - h) / 2).max(0), w, h };
        f.fill(b, Cell::new(' ', INK, BG));
        f.border(b, GOLD, BG, " Unsaved work ");
        for (i, l) in lines.iter().enumerate() {
            f.text_clip(b.x + 2, b.y + 2 + i as i32, w - 4, l, INK, BG);
        }
        self.hits.clear();
    }
}

impl Game for Tokamak {
    fn tick(&mut self) {
        self.keep_tick();
    }

    /// How often changed work is copied for recovery: closing the window loses a quarter of a
    /// second at most.
    fn ticks_per_second(&self) -> f64 {
        4.0
    }

    /// Ctrl+C: asks while there is unsaved work; a second Ctrl+C quits, keeping it for next time.
    fn on_interrupt(&mut self) -> Flow {
        if !self.keep.found.is_empty() {
            return Flow::Quit;
        }
        if !self.dirty.iter().any(|d| *d) {
            self.clear_recovery();
            return Flow::Quit;
        }
        if matches!(self.confirm, Some(Act::Quit)) {
            self.write_recovery();
            return Flow::Quit;
        }
        self.warn.clear();
        self.confirm = Some(Act::Quit);
        Flow::Continue
    }

    fn on_key(&mut self, k: KeyEvent) -> Flow {
        self.keep.changes += 1;
        // Work kept from last time waits for a yes or a no before anything else.
        if !self.keep.found.is_empty() {
            match k.key {
                Key::Char('y') => self.restore_recovery(),
                Key::Char('n') => self.discard_recovery(),
                Key::Char('q') if k.ctrl => return Flow::Quit,
                _ => {}
            }
            return Flow::Continue;
        }
        if let Some(act) = self.confirm.take() {
            return self.answer_confirm(act, k);
        }
        if self.help {
            match k.key {
                Key::Up => self.help_off -= 1,
                Key::Down => self.help_off += 1,
                Key::PageUp => self.help_off -= 10,
                Key::PageDown => self.help_off += 10,
                _ => self.help = false,
            }
            return Flow::Continue;
        }
        if let Some(mut l) = self.look.take() {
            match l.key(k) {
                look::Done::Open => self.look = Some(l),
                look::Done::Accept => self.apply_look(l),
                look::Done::Cancel => self.note = "Look left as it was".into(),
            }
            return Flow::Continue;
        }
        if let Some(mut fm) = self.form.take() {
            match fm.key(k) {
                form::Done::Open => self.form = Some(fm),
                form::Done::Accept => self.apply_form(fm),
                form::Done::Cancel => self.note = "Left as it was".into(),
            }
            return Flow::Continue;
        }
        if self.picker.is_some() {
            return self.picker_key(k);
        }
        // A question being answered.
        if let Some((what, mut text)) = self.ask.take() {
            if std::mem::take(&mut self.fresh) && matches!(k.key, Key::Char(_)) && !k.ctrl {
                text.clear();
            }
            match k.key {
                Key::Enter => return self.answer(what, text),
                Key::Esc => {}
                Key::Backspace => {
                    text.pop();
                    self.ask = Some((what, text));
                }
                Key::Char('u') if k.ctrl => self.ask = Some((what, String::new())),
                Key::Char(c) if !k.ctrl => {
                    text.push(c);
                    self.ask = Some((what, text));
                }
                _ => self.ask = Some((what, text)),
            }
            return Flow::Continue;
        }
        let placing = self.placing();
        if k.ctrl && k.key == Key::Char('q') {
            return self.guard(Act::Quit);
        }
        if k.key == Key::Esc && !placing {
            if self.typing {
                self.typing = false;
            } else if self.anchor.take().is_some() {
                self.note = "Corner dropped".into();
            } else if self.dirty.iter().any(|d| *d) {
                return self.guard(Act::Quit);
            } else {
                self.confirm = Some(Act::QuitClean);
            }
            return Flow::Continue;
        }
        if k.key == Key::F(1) {
            (self.help, self.help_off) = (true, 0);
            return Flow::Continue;
        }
        if matches!(k.key, Key::Tab | Key::BackTab) && !placing {
            let at = MODES.iter().position(|m| *m == self.mode).unwrap_or(0);
            let back = k.key == Key::BackTab || k.shift;
            self.switch_mode(MODES[if back { (at + MODES.len() - 1) % MODES.len() } else { (at + 1) % MODES.len() }]);
            return Flow::Continue;
        }
        if k.ctrl {
            match k.key {
                Key::Char('s') => {
                    self.save(self.mode);
                }
                Key::Char('a') => {
                    self.save_all();
                }
                Key::Char('n') => {
                    // New is a part, art, assembly or world: from the Library or Assets, a part.
                    if matches!(self.mode, Mode::Library | Mode::Assets) {
                        self.switch_mode(Mode::Part);
                    }
                    self.ask = Some((Ask::New, String::new()));
                }
                Key::Char('o') => self.open_picker(match self.mode {
                    Mode::Art => Listing::Arts,
                    Mode::Assembly => Listing::Assemblies,
                    Mode::World => Listing::Worlds,
                    _ => Listing::Parts,
                }),
                Key::Char('p') => self.open_picker(Listing::Projects),
                Key::Char('z') => self.undo(true),
                Key::Char('y') => self.undo(false),
                // Ctrl with a digit nudges the paper colour.
                Key::Char('1'..='6') if self.mode == Mode::Library => self.library_key(k),
                _ => {}
            }
            return Flow::Continue;
        }
        if k.key == Key::Char('?') && !self.typing {
            (self.help, self.help_off) = (true, 0);
            return Flow::Continue;
        }
        match self.mode {
            Mode::Library => self.library_key(k),
            Mode::Part => self.part_key(k),
            Mode::Art => self.art_key(k),
            Mode::Assembly => self.board_key(k),
            Mode::Assets => self.assets_key(k),
            Mode::World => self.world_key(k),
        }
        Flow::Continue
    }

    fn on_mouse(&mut self, m: MouseEvent) -> Flow {
        let left = matches!(m.kind, MouseKind::Down(MouseButton::Left));
        let right = matches!(m.kind, MouseKind::Down(MouseButton::Right));
        let scroll = match m.kind {
            MouseKind::ScrollUp => 1,
            MouseKind::ScrollDown => -1,
            _ => 0,
        };
        if m.kind != MouseKind::Move {
            self.keep.changes += 1;
        }
        if matches!(m.kind, MouseKind::Up(_)) {
            (self.stroke, self.stroke_saved) = (false, false);
        }
        // Questions are answered with keys.
        if !self.keep.found.is_empty() || self.confirm.is_some() {
            return Flow::Continue;
        }
        if self.help {
            if left || right {
                self.help = false;
            }
            self.help_off -= scroll * 3;
            return Flow::Continue;
        }
        // The panels, tabs and lists.
        if left || right {
            if let Some(&(_, _, _, hit)) = self.hits.iter().find(|(x, y, w, _)| m.y == *y && m.x >= *x && m.x < x + w) {
                match hit {
                    Hit::Mode(md) => {
                        (self.ask, self.picker) = (None, None);
                        self.switch_mode(md);
                    }
                    Hit::Tile(t) => self.tile = t,
                    Hit::Mat(k) => self.mat = k,
                    Hit::Thing(k) => {
                        self.with_thing = !(self.with_thing && self.thing == k);
                        self.thing = k;
                    }
                    Hit::Colour(i) => if right { self.paper = i } else { self.ink = i },
                    Hit::Lib(i) => self.pick = i,
                    Hit::Item(i) => return self.pick_item(i),
                    Hit::Asset(i) => self.assets.sel = i,
                    Hit::Placement(i) => {
                        let at = self.world.atlas.features.iter().filter(|f| tachyon::place::Placement::of(f).is_some()).nth(i).map(|f| (f.x, f.y));
                        if let (Some(at), None) = (at, &self.world.ghost) {
                            (self.world.cx, self.world.cy) = at;
                        }
                    }
                    Hit::FormField(i) => {
                        if let Some(f) = self.form.as_mut() {
                            f.sel = i;
                        }
                    }
                    Hit::LookGroup(_) | Hit::LookGlyph(_) | Hit::LookInk(_) | Hit::LookPaper(_) | Hit::LookFocus(_) | Hit::LookOk | Hit::LookCancel | Hit::SearchHit(_) => match self.look_hit(hit) {
                        look::Done::Open => {}
                        look::Done::Accept => {
                            if let Some(l) = self.look.take() {
                                self.apply_look(l);
                            }
                        }
                        look::Done::Cancel => {
                            self.look = None;
                            self.note = "Look left as it was".into();
                        }
                    },
                }
                return Flow::Continue;
            }
        }
        if self.look.is_some() || self.form.is_some() {
            if let (Some(l), true) = (self.look.as_mut(), scroll != 0) {
                l.scroll(scroll);
            }
            return Flow::Continue;
        }
        if self.picker.is_some() || self.ask.is_some() {
            if let (Some(p), true) = (self.picker.as_mut(), scroll != 0) {
                let n = p.shown().len().max(1);
                p.sel = if scroll > 0 { (p.sel + n - 1) % n } else { (p.sel + 1) % n };
            }
            return Flow::Continue;
        }
        if self.mode == Mode::Library && scroll != 0 {
            let order = self.order();
            if let Some(at) = order.iter().position(|&i| i == self.pick) {
                let at = (at as i32 - scroll).clamp(0, order.len() as i32 - 1);
                self.pick = order[at as usize];
            }
            return Flow::Continue;
        }
        if self.mode == Mode::Assets && scroll != 0 {
            let vis = self.assets.visible();
            if let Some(at) = vis.iter().position(|&i| i == self.assets.sel) {
                self.assets.sel = vis[(at as i32 - scroll).clamp(0, vis.len() as i32 - 1) as usize];
            }
            return Flow::Continue;
        }
        let (vx, vy, vw, vh) = self.view;
        if m.x < vx || m.y < vy || m.x >= vx + vw || m.y >= vy + vh {
            return Flow::Continue;
        }
        let paint = matches!(m.kind, MouseKind::Drag(MouseButton::Left)) && self.stroke;
        let clear = matches!(m.kind, MouseKind::Drag(MouseButton::Right)) && self.stroke;
        match self.mode {
            Mode::Art => {
                (self.ax, self.ay) = ((m.x - vx + self.aoff.0).min(self.art.w - 1), (m.y - vy + self.aoff.1).min(self.art.h - 1));
                if left && self.anchor.is_some() {
                    let a = self.anchor.take().unwrap();
                    self.art_rect(a);
                } else if left || right {
                    (self.stroke, self.stroke_saved) = (true, false);
                    let ch = left.then_some(self.aglyph);
                    self.art_step(ch, true);
                } else if paint || clear {
                    let ch = paint.then_some(self.aglyph);
                    self.art_step(ch, true);
                }
            }
            Mode::Part => {
                if scroll != 0 {
                    self.z = (self.z + scroll).clamp(0, self.part.bp.d - 1);
                    return Flow::Continue;
                }
                (self.cx, self.cy) = ((m.x - vx + self.poff.0).min(self.part.bp.w - 1), (m.y - vy + self.poff.1).min(self.part.bp.h - 1));
                if left && self.anchor.is_some() {
                    let a = self.anchor.take().unwrap();
                    self.part_rect(a);
                } else if left || right {
                    (self.stroke, self.stroke_saved) = (true, false);
                    let b = if left { self.brush() } else { None };
                    self.stroke_step(b);
                } else if paint || clear {
                    let b = if paint { self.brush() } else { None };
                    self.stroke_step(b);
                }
            }
            Mode::Assembly => {
                if scroll != 0 {
                    self.board.z += scroll;
                } else if left || right {
                    self.board_click(m, right);
                }
            }
            Mode::World => {
                if scroll != 0 {
                    if let Some(g) = &mut self.world.ghost {
                        g.lift += scroll;
                        self.world.up = g.lift;
                    } else {
                        self.world.up = (self.world.up + scroll).clamp(-8, 40);
                    }
                } else if left || right {
                    self.world_click(m, right);
                }
            }
            Mode::Library | Mode::Assets => {}
        }
        Flow::Continue
    }

    fn draw(&mut self, f: &mut Frame, stats: &LoopStats) {
        f.clear(BG);
        self.hits.clear();
        self.ascii_view = stats.display.charset == Charset::Ascii;
        let (fw, fh) = (f.width(), f.height());
        let canvas = Rect { x: 0, y: 1, w: (fw - PANEL_W).max(10), h: fh - 3 };

        // The top bar: the project, then a tab for each mode (a * when it has unsaved work).
        let title = format!("The Tokamak · {} ", self.project);
        f.text_clip(1, 0, fw - 2, &title, GOLD, BG);
        let mut x = 2 + title.chars().count() as i32;
        for md in MODES {
            let label = format!(" {}{} ", md.name(), if self.dirty[md.i()] { "*" } else { "" });
            let on = md == self.mode;
            let w = label.chars().count() as i32;
            f.text_clip(x, 0, w, &label, if on { BG } else { DIM }, if on { GOLD } else { BG });
            self.hits.push((x, 0, w, Hit::Mode(md)));
            x += w + 1;
        }
        let hint = ["? keys  ^P project  ^O open", "? keys  ^P project", "? keys"].iter().find(|h| h.len() as i32 <= fw - x - 2);
        if let Some(hint) = hint {
            f.text_clip(x + 1, 0, fw - x - 2, hint, FAINT.lerp(INK, 0.4), BG);
        }

        match self.mode {
            Mode::Part => self.draw_part(f, canvas),
            Mode::Library => self.draw_library(f, canvas),
            Mode::Art => self.draw_art(f, canvas),
            Mode::Assembly => self.draw_board(f, canvas),
            Mode::Assets => self.draw_assets(f, canvas),
            Mode::World => self.draw_world(f, canvas),
        }
        if self.picker.is_some() {
            self.draw_picker(f, canvas);
        }
        if self.help {
            self.draw_help(f);
        }
        if self.look.is_some() {
            let ascii = self.ascii_view;
            self.draw_look(f, ascii);
        }
        if self.form.is_some() {
            self.draw_form(f);
        }
        if !self.keep.found.is_empty() {
            self.draw_recovery(f);
        }
        self.draw_footer(f);
    }
}

/// Keeps `cur` in view: the scroll offset for a span of `len` seen through a window of `win`.
fn follow(off: i32, cur: i32, len: i32, win: i32) -> i32 {
    let off = if cur < off { cur } else if cur >= off + win { cur - win + 1 } else { off };
    off.clamp(0, (len - win).max(0))
}

impl Tokamak {
    fn part_key(&mut self, k: KeyEvent) {
        let (w, h, d) = (self.part.bp.w, self.part.bp.h, self.part.bp.d);
        let big = if k.shift { 5 } else { 1 };
        match k.key {
            Key::Left => self.cx = (self.cx - big).max(0),
            Key::Right => self.cx = (self.cx + big).min(w - 1),
            Key::Up => self.cy = (self.cy - big).max(0),
            Key::Down => self.cy = (self.cy + big).min(h - 1),
            Key::Home => self.cx = 0,
            Key::End => self.cx = w - 1,
            Key::PageUp => self.z = (self.z + 1).min(d - 1),
            Key::PageDown => self.z = (self.z - 1).max(0),
            Key::Delete => self.paint_step(None),
            Key::Char(' ') => {
                let b = self.brush();
                self.paint_step(b);
            }
            Key::Char('p') => self.tile = Tile::Ramp,
            Key::Char('U') => self.tile = Tile::StairUpDown,
            Key::Char('w') => self.tile = Tile::Wall,
            Key::Char('f') => self.tile = Tile::Floor,
            Key::Char('o') => self.tile = Tile::Open,
            Key::Char('u') => self.tile = Tile::StairUp,
            Key::Char('n') => self.tile = Tile::StairDown,
            Key::Char('[') => self.mat = (self.mat + self.mats().len().max(1) - 1) % self.mats().len().max(1),
            Key::Char(']') => self.mat = (self.mat + 1) % self.mats().len().max(1),
            Key::Char('{') => self.thing = (self.thing + self.kinds().len().max(1) - 1) % self.kinds().len().max(1),
            Key::Char('}') => self.thing = (self.thing + 1) % self.kinds().len().max(1),
            Key::Char('k') => self.with_thing = !self.with_thing,
            Key::Char('y') => {
                self.mirror = !self.mirror;
                self.note = format!("Mirror {}", if self.mirror { "on: painting is copied left to right" } else { "off" });
            }
            Key::Char('+') | Key::Char('=') => {
                self.checkpoint();
                self.part.resize_depth(d + 1);
                self.z = d;
                self.note = format!("Level {} added; c builds the level below again here", d + 1);
            }
            Key::Char('-') => {
                if d > 1 {
                    let top = (d - 1) * w * h;
                    let built = self.part.bp.cells[top as usize..].iter().filter(|c| c.as_ref().is_some_and(BpCell::has_content)).count();
                    let socks = self.part.sockets.iter().filter(|s| s.z == d - 1).count();
                    self.checkpoint();
                    self.part.resize_depth(d - 1);
                    self.z = self.z.min(self.part.bp.d - 1);
                    self.note = if built + socks == 0 {
                        format!("Level {d} removed")
                    } else {
                        format!("Level {d} removed with {built} built cell(s) and {socks} socket(s) (Ctrl+Z brings them back)")
                    };
                }
            }
            Key::Char('c') => {
                if self.z > 0 {
                    self.checkpoint();
                    self.part.copy_level_up(self.z);
                    self.note = format!("Level {} built again on level {}", self.z, self.z + 1);
                } else {
                    self.note = "Nothing below the first level".into();
                }
            }
            Key::Char(c @ ('r' | 'b')) => match self.anchor.take() {
                Some(a) => self.part_rect(a),
                None => self.anchor = Some((self.cx, self.cy, c == 'b')),
            },
            Key::Char('F') => self.part_flood(),
            Key::Char('C') => self.part_copy(false),
            Key::Char('X') => self.part_copy(true),
            Key::Char('P') => self.part_paste(),
            Key::Char('t') => {
                if let Some(Some(c)) = self.part.bp.cells.get(self.part.idx(self.cx, self.cy, self.z)).cloned() {
                    self.tile = c.tile;
                    if let Some(i) = self.mats().iter().position(|&i| self.lib[i].name == c.mat) {
                        self.mat = i;
                    }
                    self.with_thing = !c.things.is_empty();
                    if let Some(i) = c.things.last().and_then(|t| self.kinds().iter().position(|&i| &self.lib[i].name == t)) {
                        self.thing = i;
                    }
                }
            }
            Key::Char('s') => {
                let (x, y, z) = (self.cx, self.cy, self.z);
                if self.part.sockets.iter().any(|s| s.x == x && s.y == y && s.z == z) {
                    self.checkpoint();
                    if let Some(s) = self.part.sockets.iter_mut().find(|s| s.x == x && s.y == y && s.z == z) {
                        s.dir = (s.dir + 1) % DIRS.len();
                    }
                } else {
                    self.ask_with(Ask::SocketTag, self.last_tag.clone());
                }
            }
            Key::Char('x') => {
                let (x, y, z) = (self.cx, self.cy, self.z);
                if self.part.socket_at(x, y, z).is_some() {
                    self.checkpoint();
                    self.part.sockets.retain(|s| !(s.x == x && s.y == y && s.z == z));
                    self.note = "Socket removed".into();
                } else {
                    self.note = "No socket here".into();
                }
            }
            Key::Char('e') => match self.part.socket_at(self.cx, self.cy, self.z) {
                Some(i) => self.ask_with(Ask::SocketTag, self.part.sockets[i].tag.clone()),
                None => self.note = "No socket here: s adds one".into(),
            },
            Key::Char('j') => self.jump_socket(false),
            Key::Char('J') => self.jump_socket(true),
            Key::Char('R') => self.part_transform(0),
            Key::Char('H') => self.part_transform(1),
            Key::Char('V') => self.part_transform(2),
            Key::Char('Z') => self.open_resize(),
            Key::Char('i') => self.open_part_info(),
            Key::Char('N') => self.ask_with(Ask::PartName, self.part.bp.name.clone()),
            Key::Char('g') => {
                // The look of what the brush paints: the thing if things are on, else the material.
                let list = if self.with_thing { self.kinds() } else { self.mats() };
                let at = if self.with_thing { self.thing } else { self.mat };
                match list.get(at % list.len().max(1)) {
                    Some(&i) => self.open_look(i, false),
                    None => self.note = "Nothing in the library to look at".into(),
                }
            }
            _ => {}
        }
    }

    /// Turns or mirrors the whole part (0 a quarter clockwise, 1 left-right, 2 top-bottom), its
    /// sockets with it, keeping the cursor on the same cell.
    fn part_transform(&mut self, what: u8) {
        let (w, h) = (self.part.bp.w, self.part.bp.h);
        self.checkpoint();
        let (cx, cy) = (self.cx, self.cy);
        match what {
            0 => {
                self.part = self.part.rotated();
                (self.cx, self.cy) = (h - 1 - cy, cx);
                self.note = format!("Turned a quarter clockwise: now {h} x {w}; its sockets turned with it");
            }
            1 => {
                self.part = self.part.flipped();
                self.cx = w - 1 - cx;
                self.note = "Mirrored left to right: east and west sockets swapped".into();
            }
            _ => {
                self.part = self.part.flipped_y();
                self.cy = h - 1 - cy;
                self.note = "Mirrored top to bottom: north and south sockets swapped".into();
            }
        }
        self.anchor = None;
    }

    /// Moves the cursor to the next (or previous) socket, level by level, row by row.
    fn jump_socket(&mut self, back: bool) {
        let mut at: Vec<(i32, i32, i32)> = self.part.sockets.iter().map(|k| (k.z, k.y, k.x)).collect();
        if at.is_empty() {
            self.note = "No sockets yet: s adds one".into();
            return;
        }
        at.sort();
        let here = (self.z, self.cy, self.cx);
        let next = if back { at.iter().rev().find(|k| **k < here).or(at.last()) } else { at.iter().find(|k| **k > here).or(at.first()) };
        if let Some(&(z, y, x)) = next {
            (self.z, self.cy, self.cx) = (z, y, x);
        }
    }

    fn art_key(&mut self, k: KeyEvent) {
        let (w, h) = (self.art.w, self.art.h);
        let big = if k.shift { 5 } else { 1 };
        let mv = |s: &mut Tokamak, key: Key| match key {
            Key::Left => s.ax = (s.ax - big).max(0),
            Key::Right => s.ax = (s.ax + big).min(w - 1),
            Key::Up => s.ay = (s.ay - big).max(0),
            Key::Down => s.ay = (s.ay + big).min(h - 1),
            Key::Home => s.ax = 0,
            Key::End => s.ax = w - 1,
            _ => {}
        };
        if self.typing {
            match k.key {
                Key::Enter => self.typing = false,
                Key::Backspace => {
                    self.ax = (self.ax - 1).max(0);
                    self.art_step(None, false);
                }
                Key::Char(c) => {
                    self.checkpoint();
                    self.art_put(c);
                    self.ax = (self.ax + 1).min(w - 1);
                }
                key => mv(self, key),
            }
            return;
        }
        let n = PALETTE.len();
        match k.key {
            Key::Char(' ') => self.art_step(Some(self.aglyph), false),
            Key::Delete => self.art_step(None, false),
            Key::Char('Z') => self.form = Some(form::Form::art_size(&self.art)),
            Key::Enter => {
                self.typing = true;
                self.note = "Typing: Enter or Esc stops".into();
            }
            Key::Char('g') => self.look = Some(look::Look::for_brush(self.aglyph, PALETTE[self.ink], PALETTE[self.paper])),
            Key::Char('c') => self.ink = (self.ink + 1) % n,
            Key::Char('C') => self.ink = (self.ink + n - 1) % n,
            Key::Char('v') => self.paper = (self.paper + 1) % n,
            Key::Char('V') => self.paper = (self.paper + n - 1) % n,
            Key::Char('y') => {
                self.mirror = !self.mirror;
                self.note = format!("Mirror {}", if self.mirror { "on" } else { "off" });
            }
            Key::Char('t') => {
                let c = self.art.cells[(self.ay * self.art.w + self.ax) as usize];
                (self.aglyph, self.ink, self.paper) = (if c.ch == ' ' { self.aglyph } else { c.ch }, nearest(c.fg), nearest(c.bg));
            }
            Key::Char(c @ ('r' | 'b')) => match self.anchor.take() {
                Some(a) => self.art_rect(a),
                None => self.anchor = Some((self.ax, self.ay, c == 'b')),
            },
            Key::Char('F') => self.art_flood(),
            key => mv(self, key),
        }
    }

    fn library_key(&mut self, k: KeyEvent) {
        let order = self.order();
        let n = order.len().max(1);
        let at = order.iter().position(|&i| i == self.pick).unwrap_or(0);
        let step = |v: u8, up: bool| if up { v.saturating_add(8) } else { v.saturating_sub(8) };
        let cur = self.lib.get(self.pick).cloned();
        match k.key {
            Key::Up => self.pick = *order.get((at + n - 1) % n).unwrap_or(&0),
            Key::Down => self.pick = *order.get((at + 1) % n).unwrap_or(&0),
            Key::PageUp => self.pick = *order.get(at.saturating_sub(10)).unwrap_or(&0),
            Key::PageDown => self.pick = *order.get((at + 10).min(n - 1)).unwrap_or(&0),
            Key::Char('m') => self.ask = Some((Ask::NewEntry(false), String::new())),
            Key::Char('k') => self.ask = Some((Ask::NewEntry(true), String::new())),
            Key::Char('g') => self.open_look(self.pick, false),
            Key::Char('G') => self.open_look(self.pick, true),
            Key::Char('/') => self.ask = Some((Ask::Filter, self.lib_filter.clone())),
            Key::Char('I') => self.open_picker(Listing::ImportLib),
            Key::Char('r') => {
                if let Some(e) = cur {
                    self.ask_with(Ask::Rename, e.name);
                }
            }
            Key::Char('e') => self.ask = cur.map(|e| (Ask::Tags, e.tags.join(" "))),
            Key::Char('c') => self.ask = cur.map(|e| (Ask::Colours, format!("{} {} {} / {} {} {}", e.fg.0, e.fg.1, e.fg.2, e.bg.0, e.bg.1, e.bg.2))),
            Key::Char('d') => {
                if let Some(mut e) = cur {
                    self.checkpoint();
                    let base = e.name.clone();
                    let taken = |n: &str| self.lib.iter().any(|o| o.kind == e.kind && o.name == n);
                    e.name = (2..).map(|n| format!("{base} {n}")).find(|n| !taken(n)).unwrap_or_else(|| base.clone());
                    self.lib.insert(self.pick + 1, e);
                    self.pick += 1;
                    self.note = "Duplicated: r to rename it".into();
                }
            }
            Key::Delete => {
                if self.pick < self.lib.len() {
                    self.checkpoint();
                    let gone = self.lib.remove(self.pick);
                    let order = self.order();
                    self.pick = *order.get(at.min(order.len().saturating_sub(1))).unwrap_or(&0);
                    let used = self.assets.used_by(gone.kind, &gone.name).len();
                    self.note = if used > 0 {
                        format!("Removed {}; {used} part(s) still use it and will draw it red (Ctrl+Z brings it back)", gone.name)
                    } else {
                        format!("Removed {} (Ctrl+Z brings it back)", gone.name)
                    };
                }
            }
            Key::Char(c @ '1'..='6') => {
                if self.pick < self.lib.len() {
                    self.checkpoint();
                    let e = &mut self.lib[self.pick];
                    let i = (c as u8 - b'1') as usize;
                    let col = if k.ctrl || k.alt { &mut e.bg } else { &mut e.fg };
                    let up = i % 2 == 1;
                    match i / 2 {
                        0 => col.0 = step(col.0, up),
                        1 => col.1 = step(col.1, up),
                        _ => col.2 = step(col.2, up),
                    }
                }
            }
            _ => {}
        }
    }

    /// One line of the side panel. Lines that would run into the footer are left off.
    fn panel_text(&self, f: &mut Frame, y: &mut i32, s: &str, c: Rgb) {
        if *y < f.height() - 2 {
            f.text_clip(f.width() - PANEL_W + 1, *y, PANEL_W - 2, s, c, BG);
        }
        *y += 1;
    }

    fn draw_part(&mut self, f: &mut Frame, r: Rect) {
        // The part, centred where it fits and scrolled to the cursor where it does not,
        // with the level below showing faintly through open cells.
        let (pw, ph) = (self.part.bp.w, self.part.bp.h);
        let (vw, vh) = (pw.min(r.w - 2), ph.min(r.h - 2));
        self.poff = (follow(self.poff.0, self.cx, pw, vw), follow(self.poff.1, self.cy, ph, vh));
        let (sx, sy) = self.poff;
        let ox = r.x + 1 + ((r.w - 2 - vw) / 2).max(0);
        let oy = r.y + 1 + ((r.h - 2 - vh) / 2).max(0);
        self.view = (ox, oy, vw, vh);
        let p = &self.part;
        let scrolled = if vw < pw || vh < ph { format!(" · from {},{}", sx, sy) } else { String::new() };
        let title = format!(" {} · level {} of {}{} ", p.bp.name, self.z + 1, p.bp.d, scrolled);
        f.border(Rect { x: ox - 1, y: oy - 1, w: vw + 2, h: vh + 2 }, DIM, BG, "");
        // A small part's box is narrower than its title, which then runs on past the corner.
        f.text_clip(ox, oy - 1, r.right() - ox, &title, DIM, BG);
        for y in 0..vh {
            for x in 0..vw {
                let (px, py) = (x + sx, y + sy);
                let here = p.bp.cells[p.idx(px, py, self.z)].as_ref();
                let cell = match here {
                    Some(c) if c.tile != Tile::Open || !c.things.is_empty() => self.look(c),
                    _ => match (self.z > 0).then(|| p.bp.cells[p.idx(px, py, self.z - 1)].as_ref()).flatten() {
                        Some(below) => {
                            let c = self.look(below);
                            Cell::new(c.ch, c.fg.lerp(BG, 0.7), c.bg.lerp(BG, 0.7))
                        }
                        None => Cell::new(if here.is_some() { ' ' } else { '·' }, FAINT, BG),
                    },
                };
                f.set(ox + x, oy + y, cell);
            }
        }
        if self.mirror && pw <= vw {
            // The mirror line, faintly, top and bottom.
            for mx in [(pw - 1) / 2, pw / 2] {
                f.set(ox + mx, oy - 1, Cell::new('v', GOLD, BG));
                f.set(ox + mx, oy + vh, Cell::new('^', GOLD, BG));
            }
        }
        for s in p.sockets.iter().filter(|s| s.z == self.z && s.x >= sx && s.y >= sy && s.x < sx + vw && s.y < sy + vh) {
            let ch = ['^', '>', 'v', '<', '+', '-'][s.dir];
            f.set(ox + s.x - sx, oy + s.y - sy, Cell::new(ch, Rgb(20, 16, 10), GOLD));
        }
        if let Some((ax, ay, _)) = self.anchor {
            // The rectangle being drawn.
            for y in ay.min(self.cy)..=ay.max(self.cy) {
                for x in ax.min(self.cx)..=ax.max(self.cx) {
                    if x >= sx && y >= sy && x < sx + vw && y < sy + vh {
                        let c = f.get(ox + x - sx, oy + y - sy);
                        f.set(ox + x - sx, oy + y - sy, Cell::new(c.ch, c.fg, Rgb(70, 56, 24)));
                    }
                }
            }
        }
        let cur = f.get(ox + self.cx - sx, oy + self.cy - sy);
        f.set(ox + self.cx - sx, oy + self.cy - sy, Cell::new(cur.ch, BG, INK));

        // The panel: the brush (all clickable), the sockets, a few keys. Its two lists shrink to
        // fit the window, and after them the keys give way.
        const KEYS: [&str; 7] = ["Space/L paint  Del/R clear", "r rect b room F fill y mirror", "r C copy  r X cut  P paste", "R turn H V mirror  Z size", "i its use  s socket  e tag", "j next socket  g look", "c copy level  + -  ^Z undo"];
        let px = f.width() - PANEL_W;
        let mut y = r.y;
        let under = p.bp.cells[p.idx(self.cx, self.cy, self.z)].as_ref().map(|c| format!("{} {}", c.mat, c.things.join(" "))).unwrap_or_default();
        self.panel_text(f, &mut y, &format!("Cursor {},{}  level {}/{}  {}x{}", self.cx, self.cy, self.z + 1, p.bp.d, pw, ph), INK);
        self.panel_text(f, &mut y, &format!("Under it: {}", if under.trim().is_empty() { "nothing" } else { under.trim() }), DIM);
        y += 1;
        let tools = format!("Brush{}{}", if self.mirror { " · mirror" } else { "" }, if self.anchor.is_some() { " · corner set" } else { "" });
        self.panel_text(f, &mut y, &tools, GOLD);
        let mut x = px + 1;
        for (name, t) in TILES {
            let w = name.chars().count() as i32;
            let on = t == self.tile;
            f.text_clip(x, y, w, name, if on { BG } else { DIM }, if on { INK } else { BG });
            self.hits.push((x, y, w, Hit::Tile(t)));
            x += w + 1;
        }
        y += 1;
        let (mats, kinds) = (self.mats(), self.kinds());
        // Rows for the lists, after the headings and gaps (11), some sockets and the keys.
        let spare = r.h - 11 - p.sockets.len().min(4) as i32 - KEYS.len() as i32;
        let shown_mats = ((spare * 3 / 5).clamp(3, 8) as usize).min(mats.len());
        let shown_kinds = ((spare - shown_mats as i32).clamp(2, 6) as usize).min(kinds.len());
        // The first of `n` lines shown out of `len`, keeping the chosen one among them.
        let first_of = |chosen: usize, len: usize, n: usize| chosen.saturating_sub(n / 2).min(len.saturating_sub(n));
        let cur_mat = self.mat % mats.len().max(1);
        for (k, &i) in mats.iter().enumerate().skip(first_of(cur_mat, mats.len(), shown_mats)).take(shown_mats) {
            let e = &self.lib[i];
            let on = k == cur_mat;
            f.set(px + 1, y, Cell::new(e.glyph, e.fg, e.bg));
            f.set(px + 2, y, Cell::new(e.floor, e.fg.lerp(e.bg, 0.35), e.bg));
            f.text_clip(px + 4, y, PANEL_W - 5, &format!("{}{}", if on { "> " } else { "  " }, e.name), if on { INK } else { DIM }, BG);
            self.hits.push((px + 1, y, PANEL_W - 2, Hit::Mat(k)));
            y += 1;
        }
        y += 1;
        self.panel_text(f, &mut y, &format!("Thing: {}", if self.with_thing { "on (k: off)" } else { "off (k or click: on)" }), GOLD);
        let cur_kind = self.thing % kinds.len().max(1);
        for (k, &i) in kinds.iter().enumerate().skip(first_of(cur_kind, kinds.len(), shown_kinds)).take(shown_kinds) {
            let e = &self.lib[i];
            let on = k == cur_kind;
            f.set(px + 1, y, Cell::new(e.glyph, e.fg, BG));
            f.text_clip(px + 4, y, PANEL_W - 5, &format!("{}{}", if on { "> " } else { "  " }, e.name), if on && self.with_thing { INK } else { DIM }, BG);
            self.hits.push((px + 1, y, PANEL_W - 2, Hit::Thing(k)));
            y += 1;
        }
        y += 1;
        let m = &p.meta;
        let (what, colour) = if m.role.is_empty() { ("no role yet (i sets one)".to_string(), DIM) } else { (format!("a {}{}{}", m.role, if m.weight == 1 { String::new() } else { format!(" · weight {}", m.weight) }, if m.fixed { " · fixed" } else { "" }), INK) };
        self.panel_text(f, &mut y, &what, colour);
        self.panel_text(f, &mut y, &format!("Sockets ({})", p.sockets.len()), GOLD);
        // The sockets, with the one under the cursor marked, as many as the window leaves room for.
        let room = ((r.bottom() - y - 1 - KEYS.len() as i32).clamp(2, 12)) as usize;
        let here = p.socket_at(self.cx, self.cy, self.z);
        let first = here.unwrap_or(0).saturating_sub(room - 1);
        for (i, s) in p.sockets.iter().enumerate().skip(first).take(room) {
            self.panel_text(f, &mut y, &format!("{}{},{} L{} {} {}", if Some(i) == here { ">" } else { " " }, s.x, s.y, s.z + 1, DIRS[s.dir], s.tag), if Some(i) == here { INK } else { DIM });
        }
        y += 1;
        for help in KEYS {
            self.panel_text(f, &mut y, help, DIM);
        }
    }

    fn look(&self, c: &BpCell) -> Cell {
        if let Some(t) = c.things.last() {
            if let Some(e) = self.entry(t, true) {
                let bg = self.entry(&c.mat, false).map(|m| m.bg).unwrap_or(BG);
                return Cell::new(e.glyph, e.fg, bg);
            }
            return Cell::new(t.chars().next().unwrap_or('?'), RED, BG);
        }
        let m = self.entry(&c.mat, false);
        let (fg, bg) = m.map(|m| (m.fg, m.bg)).unwrap_or((RED, BG));
        match c.tile {
            Tile::Open => Cell::new(' ', DIM, BG),
            Tile::Wall => Cell::new(m.map(|m| m.glyph).unwrap_or('#'), fg, bg),
            Tile::Floor => Cell::new(m.map(|m| m.floor).unwrap_or('.'), fg.lerp(bg, 0.35), bg),
            Tile::Ramp => Cell::new('^', fg, bg),
            Tile::StairUp => Cell::new('<', fg, bg),
            Tile::StairDown => Cell::new('>', fg, bg),
            Tile::StairUpDown => Cell::new('X', fg, bg),
        }
    }

    fn draw_art(&mut self, f: &mut Frame, r: Rect) {
        let (w, h) = (self.art.w, self.art.h);
        let (vw, vh) = (w.min(r.w - 2), h.min(r.h - 2));
        self.aoff = (follow(self.aoff.0, self.ax, w, vw), follow(self.aoff.1, self.ay, h, vh));
        let (sx, sy) = self.aoff;
        let ox = r.x + 1 + ((r.w - 2 - vw) / 2).max(0);
        let oy = r.y + 1 + ((r.h - 2 - vh) / 2).max(0);
        self.view = (ox, oy, vw, vh);
        let a = &self.art;
        f.border(Rect { x: ox - 1, y: oy - 1, w: vw + 2, h: vh + 2 }, DIM, BG, "");
        f.text_clip(ox, oy - 1, r.right() - ox, &format!(" {} ", a.name), DIM, BG);
        for y in 0..vh {
            for x in 0..vw {
                f.set(ox + x, oy + y, a.cells[((y + sy) * a.w + x + sx) as usize]);
            }
        }
        if let Some((x0, y0, _)) = self.anchor {
            for y in y0.min(self.ay)..=y0.max(self.ay) {
                for x in x0.min(self.ax)..=x0.max(self.ax) {
                    if x >= sx && y >= sy && x < sx + vw && y < sy + vh {
                        let c = f.get(ox + x - sx, oy + y - sy);
                        f.set(ox + x - sx, oy + y - sy, Cell::new(c.ch, c.fg, Rgb(70, 56, 24)));
                    }
                }
            }
        }
        let cur = f.get(ox + self.ax - sx, oy + self.ay - sy);
        f.set(ox + self.ax - sx, oy + self.ay - sy, Cell::new(if cur.ch == ' ' { '_' } else { cur.ch }, BG, if self.typing { GOLD } else { INK }));
        let px = f.width() - PANEL_W;
        let mut y = r.y;
        self.panel_text(f, &mut y, &format!("Cursor {},{}  {} x {}", self.ax, self.ay, w, h), INK);
        y += 1;
        self.panel_text(f, &mut y, &format!("Brush{}", if self.mirror { " · mirror" } else { "" }), GOLD);
        f.set(px + 8, y - 1, Cell::new(self.aglyph, PALETTE[self.ink], PALETTE[self.paper]));
        y += 1;
        self.panel_text(f, &mut y, "Ink (left click), paper (right)", GOLD);
        for (i, c) in PALETTE.iter().enumerate() {
            let mark = if i == self.ink { 'i' } else if i == self.paper { 'p' } else { ' ' };
            let x = px + 1 + i as i32 * 2;
            f.set(x, y, Cell::new(mark, if c.0 as u32 + c.1 as u32 + c.2 as u32 > 300 { BG } else { INK }, *c));
            f.set(x + 1, y, Cell::new(' ', INK, *c));
            self.hits.push((x, y, 2, Hit::Colour(i)));
        }
        y += 2;
        for help in ["Space/L paint  Del/R clear", "g glyph  c C ink  v V paper", "t pick from cursor  Z size", "Enter: type text (Enter stops)", "r rect  b box  F fill  y mirror", "^Z undo  ? every key"] {
            self.panel_text(f, &mut y, help, DIM);
        }
        if self.typing {
            self.panel_text(f, &mut (y + 1), "TYPING", GOLD);
        }
    }

    fn draw_library(&mut self, f: &mut Frame, r: Rect) {
        // The rows: a title, the materials, a gap, a title, the kinds (only those passing the filter).
        let mats: Vec<usize> = self.mats().into_iter().filter(|&i| self.in_filter(i)).collect();
        let kinds: Vec<usize> = self.kinds().into_iter().filter(|&i| self.in_filter(i)).collect();
        let mut rows: Vec<Option<usize>> = vec![None];
        rows.extend(mats.iter().copied().map(Some));
        rows.extend([None, None]);
        rows.extend(kinds.iter().copied().map(Some));
        let win = r.h - 2;
        let at = rows.iter().position(|e| *e == Some(self.pick)).unwrap_or(0) as i32;
        self.loff = follow(self.loff, at, rows.len() as i32, win);
        let kinds_title = mats.len() + 2;
        let filter = if self.lib_filter.trim().is_empty() { String::new() } else { format!("   only: {} (/ changes it)", self.lib_filter.trim()) };
        for (row, e) in rows.iter().enumerate().skip(self.loff as usize).take(win.max(0) as usize) {
            let y = r.y + 1 + row as i32 - self.loff;
            let Some(i) = *e else {
                if row == 0 || row == kinds_title {
                    f.text_clip(r.x + 2, y, r.w - 4, &format!("{}{}", if row == 0 { "Materials (wall, floor)" } else { "Things" }, if row == 0 { filter.as_str() } else { "" }), GOLD, BG);
                }
                continue;
            };
            let e = &self.lib[i];
            let on = i == self.pick;
            if !e.problems().is_empty() {
                f.set(r.x, y, Cell::new('!', RED, BG));
            }
            f.set(r.x + 2, y, Cell::new(e.glyph, e.fg, e.bg));
            if !e.kind {
                f.set(r.x + 3, y, Cell::new(e.floor, e.fg.lerp(e.bg, 0.35), e.bg));
            }
            let info = format!("{}{:<16} {}", if on { "> " } else { "  " }, e.name, e.tags.join(" "));
            f.text_clip(r.x + 5, y, r.w - 7, &info, if on { INK } else { DIM }, BG);
            self.hits.push((r.x + 2, y, r.w - 4, Hit::Lib(i)));
        }
        if mats.is_empty() && kinds.is_empty() {
            f.text_clip(r.x + 2, r.y + 3, r.w - 4, "Nothing matches the filter (/ changes it).", DIM, BG);
        }

        // The panel: the chosen entry up close.
        let px = f.width() - PANEL_W;
        let mut y = r.y;
        if let Some(e) = self.lib.get(self.pick).cloned() {
            self.panel_text(f, &mut y, &format!("{} ({})", e.name, if e.kind { "thing" } else { "material" }), GOLD);
            // A swatch: a wall round a floor, or the thing on the floor.
            for sy in 0..3 {
                for sx in 0..8 {
                    let c = if e.kind {
                        if (sx, sy) == (3, 1) { Cell::new(e.glyph, e.fg, BG) } else { Cell::new('.', FAINT, BG) }
                    } else if sy == 0 || sx == 0 {
                        Cell::new(e.glyph, e.fg, e.bg)
                    } else {
                        Cell::new(e.floor, e.fg.lerp(e.bg, 0.35), e.bg)
                    };
                    f.set(px + 1 + sx, y + sy, c);
                }
            }
            y += 4;
            self.panel_text(f, &mut y, &format!("glyph {}{}   ASCII mode: {}{}", e.glyph, if e.kind { String::new() } else { format!("  floor {}", e.floor) }, tachyon::glyphs::fold(e.glyph), if e.kind { String::new() } else { format!(" {}", tachyon::glyphs::fold(e.floor)) }), DIM);
            self.panel_text(f, &mut y, &format!("ink {} {} {}  ({})", e.fg.0, e.fg.1, e.fg.2, tachyon::palette::name(e.fg)), DIM);
            self.panel_text(f, &mut y, &format!("bg  {} {} {}  ({})", e.bg.0, e.bg.1, e.bg.2, tachyon::palette::name(e.bg)), DIM);
            self.panel_text(f, &mut y, &format!("tags {}", e.tags.join(" ")), DIM);
            let used = self.assets.used_by(e.kind, &e.name).to_vec();
            self.panel_text(f, &mut y, &if used.is_empty() { "used by no part".to_string() } else { format!("used by {}", used.join(", ")) }, DIM);
            for prob in e.problems() {
                let chars: Vec<char> = prob.chars().collect();
                for (k, chunk) in chars.chunks((PANEL_W - 4) as usize).take(3).enumerate() {
                    let line: String = chunk.iter().collect();
                    self.panel_text(f, &mut y, &format!("{}{line}", if k == 0 { "! " } else { "  " }), RED);
                }
            }
            y += 1;
        }
        for help in ["g look (glyph, colours)", "G floor  ^F search in there", "m new material  k new thing", "d copy  r rename  e tags  Del", "/ filter  I copy from a project", "c colours  1-6 nudge  ^S save"] {
            self.panel_text(f, &mut y, help, DIM);
        }
    }

    fn draw_picker(&mut self, f: &mut Frame, r: Rect) {
        let Some(p) = &self.picker else { return };
        let shown = p.shown();
        let what = match p.what {
            Listing::Parts => "Open a part",
            Listing::Arts => "Open art",
            Listing::Assemblies => "Open an assembly",
            Listing::Projects => "Switch project",
            Listing::AddPart => "Add which part",
            Listing::ImportLib => "Copy entries from which project",
            Listing::Worlds => "Open or import a world",
            Listing::PlaceInWorld => "Place what",
        };
        let w = 52.min(r.w - 4);
        let h = (shown.len() as i32 + 4).max(6).min(r.h - 2);
        let b = Rect { x: r.x + (r.w - w) / 2, y: r.y + 1, w, h };
        f.fill(b, Cell::new(' ', INK, BG));
        f.border(b, GOLD, BG, &format!(" {what} "));
        f.text_clip(b.x + 2, b.y + 1, w - 4, &format!("> {}_", p.filter), INK, BG);
        let room = (h - 3).max(1) as usize;
        let first = p.sel.saturating_sub(room - 1);
        if shown.is_empty() {
            let msg = match p.what {
                _ if !p.filter.is_empty() => "Nothing by that name",
                Listing::Parts | Listing::AddPart | Listing::PlaceInWorld => "No parts yet (Assets tab: K adds some)",
                _ => "Nothing here yet",
            };
            f.text_clip(b.x + 2, b.y + 2, w - 4, msg, DIM, BG);
        }
        let mut hits = Vec::new();
        for (i, name) in shown.iter().enumerate().skip(first).take(room) {
            let y = b.y + 2 + (i - first) as i32;
            let on = i == p.sel;
            let mark = if p.what == Listing::Projects && *name == self.project { "  (open now)" } else { "" };
            f.text_clip(b.x + 2, y, w - 4, &format!("{}{name}{mark}", if on { "> " } else { "  " }), if on { BG } else { INK }, if on { GOLD } else { BG });
            hits.push((b.x + 1, y, w - 2, Hit::Item(i)));
        }
        // The picker sits above the panels: only its own rows are clickable.
        self.hits.retain(|h| matches!(h.3, Hit::Mode(_)));
        self.hits.extend(hits);
    }

    fn draw_help(&mut self, f: &mut Frame) {
        let lines = match self.mode {
            Mode::Part => HELP_PART,
            Mode::Library => HELP_LIBRARY,
            Mode::Art => HELP_ART,
            Mode::Assembly => HELP_ASSEMBLY,
            Mode::Assets => HELP_ASSETS,
            Mode::World => HELP_WORLD,
        };
        let w = (lines.iter().map(|l| l.chars().count()).max().unwrap_or(40) as i32 + 4).min(f.width());
        let h = (lines.len() as i32 + 5).min(f.height());
        let b = Rect { x: (f.width() - w) / 2, y: ((f.height() - h) / 2).max(0), w, h };
        f.fill(b, Cell::new(' ', INK, BG));
        f.border(b, GOLD, BG, &format!(" {} keys ", self.mode.name()));
        // A window too short for it all scrolls with the arrows.
        let room = (h - 5).max(1);
        self.help_off = self.help_off.clamp(0, (lines.len() as i32 - room).max(0));
        for (i, l) in lines.iter().enumerate().skip(self.help_off as usize).take(room as usize) {
            f.text_clip(b.x + 2, b.y + 1 + i as i32 - self.help_off, w - 4, l, INK, BG);
        }
        f.text_clip(b.x + 2, b.y + h - 3, w - 4, "Tab or click the tabs.  Esc or ^Q quits (asks first).", DIM, BG);
        let close = if (lines.len() as i32) > room { "Up Down scroll, any other key closes." } else { "Any key closes this." };
        f.text_clip(b.x + 2, b.y + h - 2, w - 4, close, GOLD, BG);
        self.hits.clear();
    }
}

fn main() -> io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opt = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    // The project is the first word that is not a flag or a flag's value.
    let takes_value = ["--snapshot", "--keys", "--size", "--root", "--crop"];
    let free = args.iter().enumerate().find(|(i, a)| !a.starts_with("--") && (*i == 0 || !takes_value.contains(&args[*i - 1].as_str()))).map(|(_, a)| a.clone());
    let root = PathBuf::from(opt("--root").or_else(|| std::env::var("TOKAMAK_ROOT").ok()).unwrap_or_else(|| "tokamak".into()));
    let project = free
        .or_else(|| fs::read_to_string(root.join(".last")).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()))
        .unwrap_or_else(|| "default".into());
    let (project, changed) = clean_file_name(&project);
    // The Tokamak is where glyphs are chosen, so it shows them as they are unless told otherwise
    // (TACHYON_CHARSET=ascii, or Ctrl+G, shows what pure ASCII mode will make of them).
    if std::env::var_os("TACHYON_CHARSET").is_none() {
        std::env::set_var("TACHYON_CHARSET", "extended");
    }
    let mut app = Tokamak::blank(&project, Vec::new());
    app.root = root;
    app.load_project(&project)?;
    if changed {
        app.note = format!("{} (project name cleaned to {project})", app.note);
    }

    // Headless: play a key script and write the last screen as an HTML page (and a .txt).
    if let Some(out) = opt("--snapshot") {
        let (w, h) = opt("--size").and_then(|s| s.split_once('x').and_then(|(a, b)| Some((a.parse::<u16>().ok()?, b.parse::<u16>().ok()?)))).unwrap_or((120, 40));
        let mut f = app.screen(w, h);
        if let Some(keys) = opt("--keys") {
            if let Err(e) = app.run_script(&keys, &mut f) {
                eprintln!("--keys: {e}");
                std::process::exit(2);
            }
        }
        // As it would look on screen: through the same display the terminal uses.
        let mut shown = f.clone();
        Display::from_env().apply(&mut shown);
        if let Some(c) = opt("--crop") {
            let v: Vec<i32> = c.split(',').filter_map(|n| n.trim().parse().ok()).collect();
            if v.len() == 4 {
                let mut part = Frame::new(v[2].max(1) as u16, v[3].max(1) as u16);
                for y in 0..v[3] {
                    for x in 0..v[2] {
                        part.set(x, y, shown.get(v[0] + x, v[1] + y));
                    }
                }
                shown = part;
            }
        }
        fs::write(&out, shown.to_html())?;
        fs::write(format!("{out}.txt"), shown.to_text())?;
        println!("wrote {out}");
        return Ok(());
    }
    tachyon::app::run(&mut app, 30)
}

/// An editor for tests, with the seed library and no files: anything it did write would go to a
/// temporary folder, never to a real project.
#[cfg(test)]
fn loose() -> Tokamak {
    let mut t = Tokamak::blank("test", parse_library(SEED_LIBRARY).unwrap());
    t.root = std::env::temp_dir().join(format!("tokamak-{}-loose", std::process::id()));
    t.dir = t.root.join("test");
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use tachyon::blueprint::Blueprint;

    fn shop() -> Tokamak {
        let mut t = loose();
        t.part = Part::new("p", 8, 6, 2);
        t
    }

    #[test]
    fn art_round_trips() {
        let mut a = Art::new("sign", 6, 2);
        a.cells[0] = Cell::new('T', PALETTE[4], PALETTE[0]);
        a.cells[7] = Cell::new('~', PALETTE[10], PALETTE[11]);
        let back = Art::from_text(&a.text()).unwrap();
        assert_eq!((back.w, back.h, back.name.as_str()), (6, 2, "sign"));
        assert_eq!(back.cells[0].ch, 'T');
        assert_eq!(back.cells[0].fg, PALETTE[4]);
        assert_eq!(back.cells[7].bg, PALETTE[11]);
    }

    #[test]
    fn library_round_trips() {
        let lib = parse_library(SEED_LIBRARY).unwrap();
        assert!(lib.iter().any(|e| e.name == "stone block" && !e.kind && e.glyph == '#' && e.floor == '.'));
        assert!(lib.iter().any(|e| e.name == "cannon" && e.kind && e.glyph == 'o'));
        let mast = lib.iter().find(|e| e.name == "mast").unwrap();
        assert_eq!((mast.glyph, mast.fg, mast.tags.join(" ").as_str()), ('|', Rgb(200, 170, 110), "ship"));
        let again = parse_library(&library_text("t", &lib)).unwrap();
        assert_eq!(again.len(), lib.len());
        assert_eq!(again[0].fg, lib[0].fg);
    }

    #[test]
    fn a_part_keeps_its_sockets_and_stays_a_blueprint() {
        let mut p = Part::new("tower", 5, 5, 3);
        let i = p.idx(0, 0, 1);
        p.bp.cells[i] = Some(BpCell { tile: Tile::Wall, mat: "stone block".into(), things: vec![] });
        p.sockets.push(Socket { x: 2, y: 4, z: 0, dir: 2, tag: "curtain-wall".into() });
        let text = p.text();
        let back = Part::from_text(&text).unwrap();
        assert_eq!(back.bp, p.bp);
        assert_eq!(back.sockets.len(), 1);
        assert_eq!(back.sockets[0].tag, "curtain-wall");
        assert_eq!(back.sockets[0].dir, 2);
        // Any game can still read it as a plain blueprint.
        assert!(Blueprint::from_text(&text).is_ok());
    }

    #[test]
    fn a_room_is_walls_round_a_floor_and_undo_takes_it_away() {
        let mut t = shop();
        (t.cx, t.cy) = (4, 3);
        t.part_rect((0, 0, true));
        let at = |t: &Tokamak, x, y| t.part.bp.cells[t.part.idx(x, y, 0)].as_ref().map(|c| c.tile);
        assert_eq!(at(&t, 0, 0), Some(Tile::Wall));
        assert_eq!(at(&t, 4, 2), Some(Tile::Wall));
        assert_eq!(at(&t, 2, 1), Some(Tile::Floor));
        assert_eq!(at(&t, 5, 1), None);
        assert!(t.dirty[0]);
        t.undo(true);
        assert_eq!(at(&t, 0, 0), None);
        t.undo(false);
        assert_eq!(at(&t, 0, 0), Some(Tile::Wall));
    }

    #[test]
    fn flood_fills_inside_a_room_only() {
        let mut t = shop();
        (t.cx, t.cy) = (4, 4);
        t.part_rect((0, 0, true));
        (t.cx, t.cy, t.tile) = (2, 2, Tile::Wall);
        t.mat = 2;
        t.part_flood();
        let mats: Vec<String> = (0..5).map(|x| t.part.bp.cells[t.part.idx(x, 2, 0)].as_ref().unwrap().mat.clone()).collect();
        assert_eq!(mats[0], "stone block");
        assert_eq!(mats[2], "oak");
        assert_eq!(mats[4], "stone block");
        // The outside was never touched.
        assert!(t.part.bp.cells[t.part.idx(6, 2, 0)].is_none());
    }

    #[test]
    fn mirror_paints_both_sides() {
        let mut t = shop();
        t.mirror = true;
        (t.cx, t.cy) = (1, 1);
        let b = t.brush();
        t.paint(b);
        assert!(t.part.bp.cells[t.part.idx(1, 1, 0)].is_some());
        assert!(t.part.bp.cells[t.part.idx(6, 1, 0)].is_some());
    }

    #[test]
    fn copying_a_level_up_turns_stairs_round() {
        let mut p = Part::new("house", 3, 1, 2);
        p.bp.cells[0] = Some(BpCell { tile: Tile::Wall, mat: "oak".into(), things: vec![] });
        p.bp.cells[1] = Some(BpCell { tile: Tile::StairUp, mat: "oak".into(), things: vec!["chest".into()] });
        p.copy_level_up(1);
        assert_eq!(p.bp.cells[p.idx(0, 0, 1)].as_ref().unwrap().tile, Tile::Wall);
        let stair = p.bp.cells[p.idx(1, 0, 1)].as_ref().unwrap();
        assert_eq!((stair.tile, stair.things.len()), (Tile::StairDown, 0));
        assert!(p.bp.cells[p.idx(2, 0, 1)].is_none());
    }

    #[test]
    fn unsaved_work_asks_before_it_goes() {
        let mut t = shop();
        assert!(matches!(t.guard(Act::Quit), Flow::Quit));
        t.checkpoint();
        assert!(matches!(t.guard(Act::Quit), Flow::Continue));
        assert_eq!(t.confirm, Some(Act::Quit));
        // Art has nothing unsaved, so opening art does not ask.
        t.confirm = None;
        t.guard(Act::NewArt("a".into(), 4, 2));
        assert!(t.confirm.is_none());
    }

    #[test]
    fn every_screen_draws_at_any_size() {
        let mut t = shop();
        t.part = Part::new("big", 120, 60, 3);
        (t.cx, t.cy, t.z) = (100, 50, 1);
        t.anchor = Some((90, 45, true));
        for (w, h) in [(120, 36), (50, 14)] {
            for mode in MODES {
                for overlay in 0..3 {
                    t.mode = mode;
                    t.help = overlay == 1;
                    t.picker = (overlay == 2).then(|| Picker { what: Listing::Projects, items: vec!["broadside".into(), "gothic".into()], sel: 1, filter: String::new() });
                    let mut f = Frame::new(w, h);
                    t.draw(&mut f, &LoopStats::default());
                    if std::env::var("TOKAMAK_SHOW").is_ok() && w == 120 {
                        println!("{}\n", f.to_text());
                    }
                }
            }
        }
    }

    #[test]
    fn art_boxes_and_mirrors() {
        let mut t = shop();
        t.mode = Mode::Art;
        t.art = Art::new("b", 6, 3);
        (t.ax, t.ay) = (2, 2);
        t.art_rect((0, 0, true));
        let row: String = (0..6).map(|x| t.art.cells[x].ch).collect();
        assert_eq!(row, "+-+   ");
        t.mirror = true;
        (t.ax, t.ay) = (0, 1);
        t.art_put('(');
        assert_eq!(t.art.cells[6 + 5].ch, ')');
    }
}

#[cfg(test)]
mod name_tests {
    use super::*;

    #[test]
    fn typing_a_bar_or_space_into_the_library_shows_a_note_and_changes_nothing() {
        let mut t = loose();
        let (name, tags, glyph) = (t.lib[0].name.clone(), t.lib[0].tags.clone(), t.lib[0].glyph);
        t.answer(Ask::Rename, "a | b".into());
        assert_eq!(t.lib[0].name, name);
        assert!(t.note.contains('|'), "{}", t.note);
        t.answer(Ask::Tags, "ok bad|tag".into());
        assert_eq!(t.lib[0].tags, tags);
        t.note.clear();
        t.answer(Ask::NewEntry(false), "x | y".into());
        assert!(!t.note.is_empty());
        assert!(t.lib.iter().all(|e| e.name != "x | y"));
        t.answer(Ask::Rename, "fine name".into());
        assert_eq!(t.lib[0].name, "fine name");
        assert_eq!(t.lib[0].glyph, glyph);
    }

    #[test]
    fn a_new_part_name_is_cleaned_and_the_note_says_so() {
        let mut t = loose();
        t.answer(Ask::New, "..\\evil 4 4 1".into());
        assert_eq!(t.part.bp.name, "evil");
        assert!(t.note.contains("changed"), "{}", t.note);
        t.answer(Ask::New, "nul 4 4 1".into());
        assert_eq!(t.part.bp.name, "_nul");
    }
}
