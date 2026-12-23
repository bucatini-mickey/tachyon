//! Keeping the author's work safe.
//!
//! - A file about to be written over is first copied into the project's `backup/` folder, once a
//!   session, so what was there before today's work can always be got back. No copy replaces an
//!   earlier one: they are numbered.
//! - Unsaved work is copied into `recovery/` a moment after each change. If the window is closed
//!   or the machine stops, the Tokamak offers it back the next time the project is opened.
//! - A library entry renamed is renamed everywhere it is used, at once, as one undo step. A part or
//!   assembly renamed as a file is renamed in the assemblies and worlds that name it too.
//!
//! Rust notes for the reader:
//! - `impl Tokamak { ... }` may appear in any module of the crate: this file adds methods to the
//!   editor defined in `main.rs`, which `use super::*` brings into scope.
//! - `?` after a call returns early with the error; `.ok()` throws an error away on purpose.

use super::*;
use std::collections::{HashMap, HashSet};
use tachyon::assembly::Placed;

#[derive(Default)]
pub struct Keep {
    /// Files already copied into `backup/` this session.
    pub backed_up: HashSet<PathBuf>,
    /// Counts keys and clicks, so the recovery copy is looked at only after one.
    pub changes: u64,
    copied: u64,
    /// A hash of each recovery copy as last written, so an unchanged one is not written again.
    written: HashMap<&'static str, u64>,
    /// Recovery copies found when the project was opened, waiting for y or n.
    pub found: Vec<Mode>,
}

/// The documents that have a recovery copy, in the order they are put back (the library first,
/// so parts find their materials).
const DOCS: [Mode; 5] = [Mode::Library, Mode::Part, Mode::Assembly, Mode::World, Mode::Art];

fn copy_name(m: Mode) -> &'static str {
    match m {
        Mode::Part => "part.tpart",
        Mode::Assembly => "assembly.tasm",
        Mode::World => "world.atlas",
        Mode::Library => "library.tlib",
        Mode::Art | Mode::Assets => "art.tart",
    }
}

fn hash_of(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

/// One line of a `.tlib` with the entry's name changed, or `None` if it is some other line.
fn renamed_line(line: &str, kind: bool, from: &str, to: &str) -> Option<String> {
    let word = if kind { "kind " } else { "material " };
    let rest = line.strip_prefix(word)?;
    let (name, fields) = rest.split_once(" | ")?;
    (name.trim() == from).then(|| format!("{word}{to} | {fields}"))
}

/// The same text with every `part <old>` line of an assembly naming `new` instead.
fn retarget_assembly(text: &str, old: &str, new: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        match line.strip_prefix("part ").and_then(|r| r.split_once(' ')) {
            Some((name, rest)) if name == old => out.push_str(&format!("part {new} {rest}")),
            _ => out.push_str(line),
        }
    }
    out
}

/// The same atlas text with every feature of kind `old` (`bp:hut`) being `new`.
fn retarget_atlas(text: &str, old: &str, new: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        // feature x y z kind label...
        let body = line.trim_end_matches(['\r', '\n']);
        let mut f: Vec<&str> = body.splitn(6, ' ').collect();
        if f.len() >= 5 && f[0] == "feature" && f[4] == old {
            f[4] = new;
            out.push_str(&f.join(" "));
            out.push_str(&line[body.len()..]);
        } else {
            out.push_str(line);
        }
    }
    out
}

impl Tokamak {
    /// Writes a file of the project, first copying what was there into `backup/` if this is the
    /// first time this session.
    pub fn save_file(&mut self, path: &Path, text: &str) -> io::Result<()> {
        if let Some(d) = path.parent() {
            fs::create_dir_all(d)?;
        }
        if path.exists() && !self.keep.backed_up.contains(path) {
            let first = self.dir.join("backup").join(path.strip_prefix(&self.dir).unwrap_or(path));
            if let Some(d) = first.parent() {
                fs::create_dir_all(d)?;
            }
            // `tower.tpart`, then `tower.tpart.2`, `.3`...: the oldest keeps the plain name.
            let mut to = first.clone();
            let mut n = 1;
            while to.exists() {
                n += 1;
                let mut name = first.clone().into_os_string();
                name.push(format!(".{n}"));
                to = PathBuf::from(name);
            }
            fs::copy(path, to)?;
            self.keep.backed_up.insert(path.to_path_buf());
        }
        write_atomic(path, text)
    }

    // ---- recovery ------------------------------------------------------------------------------

    /// Makes the recovery copies match the unsaved work, removing those no longer needed.
    pub fn write_recovery(&mut self) {
        if !self.keep.found.is_empty() {
            return; // what is waiting to be brought back is not written over
        }
        self.keep.copied = self.keep.changes;
        let dir = self.dir.join("recovery");
        let mut origins = String::new();
        for m in DOCS {
            let path = dir.join(copy_name(m));
            match self.dirty[m.i()].then(|| self.doc(m)).flatten() {
                Some((_, _, text)) => {
                    let hash = hash_of(&text);
                    let same = self.keep.written.get(copy_name(m)) == Some(&hash) && path.is_file();
                    if same || fs::create_dir_all(&dir).and_then(|_| write_atomic(&path, &text)).is_ok() {
                        self.keep.written.insert(copy_name(m), hash);
                        origins += &format!("{} {}\n", copy_name(m), self.origin[m.i()].as_deref().unwrap_or(""));
                    }
                }
                None => {
                    self.keep.written.remove(copy_name(m));
                    let _ = fs::remove_file(&path);
                }
            }
        }
        let list = dir.join("origins.txt");
        if origins.is_empty() {
            let _ = fs::remove_file(&list);
            let _ = fs::remove_dir(&dir); // only goes if it is empty
        } else {
            let _ = write_atomic(&list, &origins);
        }
    }

    /// Once a tick: copy what changed since the last time.
    pub fn keep_tick(&mut self) {
        if self.keep.copied != self.keep.changes {
            self.write_recovery();
        }
    }

    pub fn find_recovery(&mut self) {
        let dir = self.dir.join("recovery");
        self.keep.found = DOCS.into_iter().filter(|&m| dir.join(copy_name(m)).is_file()).collect();
    }

    /// The unsaved work was saved or thrown away on purpose: the copies are not needed.
    pub fn clear_recovery(&mut self) {
        if !self.keep.found.is_empty() {
            return;
        }
        let dir = self.dir.join("recovery");
        for m in DOCS {
            let _ = fs::remove_file(dir.join(copy_name(m)));
        }
        let _ = fs::remove_file(dir.join("origins.txt"));
        let _ = fs::remove_dir(&dir);
    }

    /// What the y or n question at the start says.
    pub fn recovery_prompt(&self) -> String {
        let names: Vec<&str> = self
            .keep
            .found
            .iter()
            .map(|m| match m {
                Mode::Part => "a part",
                Mode::Assembly => "an assembly",
                Mode::World => "a world",
                Mode::Library => "the library",
                _ => "art",
            })
            .collect();
        format!("Unsaved work from last time was kept: {}.  y: bring it back   n: discard it", names.join(", "))
    }

    /// y: each copy goes back into its tab, still unsaved.
    pub fn restore_recovery(&mut self) {
        let dir = self.dir.join("recovery");
        let origins: HashMap<String, String> = fs::read_to_string(dir.join("origins.txt"))
            .unwrap_or_default()
            .lines()
            .filter_map(|l| l.split_once(' ').map(|(a, b)| (a.to_string(), b.to_string())))
            .collect();
        let found = std::mem::take(&mut self.keep.found);
        let (mut back, mut failed) = (Vec::new(), Vec::new());
        for m in DOCS.into_iter().filter(|m| found.contains(m)) {
            let file = copy_name(m);
            let done = fs::read_to_string(dir.join(file)).map_err(|e| e.to_string()).and_then(|t| self.take_recovered(m, &t));
            match done {
                Ok(what) => {
                    self.origin[m.i()] = origins.get(file).cloned().filter(|s| !s.is_empty());
                    self.dirty[m.i()] = true;
                    back.push(what);
                }
                Err(e) => {
                    // Kept aside rather than written over by the next copy.
                    let _ = self.to_trash(&dir.join(file));
                    failed.push(format!("{file} ({e}; it is in trash/)"));
                }
            }
        }
        self.scan_assets();
        self.keep.changes += 1;
        self.note = format!("Brought back {}; Ctrl+A saves it", back.join(", "));
        if !failed.is_empty() {
            self.note = format!("{}. Could not read {}", self.note, failed.join(", "));
        }
    }

    /// Puts one recovered document into its tab; what was open is one undo step back.
    fn take_recovered(&mut self, m: Mode, text: &str) -> Result<String, String> {
        Ok(match m {
            Mode::Part => {
                let p = Part::from_text(text)?;
                self.checkpoint_in(m);
                self.part = p;
                (self.cx, self.cy, self.z) = (0, 0, 0);
                format!("the part {}", self.part.bp.name)
            }
            Mode::Art => {
                let a = Art::from_text(text)?;
                self.checkpoint_in(m);
                self.art = a;
                (self.ax, self.ay) = (0, 0);
                format!("the art {}", self.art.name)
            }
            Mode::Library => {
                let l = parse_library(text)?;
                self.checkpoint_in(m);
                self.lib = l;
                "the library".into()
            }
            Mode::Assembly => {
                let dir = self.dir.clone();
                let a = Assembly::from_text(text, &mut |n| tachyon::place::load_part(&dir, n))?;
                self.checkpoint_in(m);
                self.board.asm = a;
                self.board.sel = 0;
                format!("the assembly {}", self.board.asm.name)
            }
            Mode::World => {
                let a = world::parse_world(text)?;
                // With no world open there is nothing to go back to.
                if self.world.loaded {
                    self.checkpoint_in(m);
                }
                let name = a.name.clone();
                self.world.set(a);
                format!("the world {name}")
            }
            Mode::Assets => return Err("nothing to recover".into()),
        })
    }

    /// n: the copies move to the trash folder (they are not erased).
    pub fn discard_recovery(&mut self) {
        let dir = self.dir.join("recovery");
        for m in std::mem::take(&mut self.keep.found) {
            let _ = self.to_trash(&dir.join(copy_name(m)));
        }
        let _ = fs::remove_file(dir.join("origins.txt"));
        let _ = fs::remove_dir(&dir);
        self.note = "Discarded (the copies are in the project's trash folder)".into();
    }

    // ---- renaming library entries --------------------------------------------------------------

    /// The parts that use the library entry: those saved, the one open and those on the board.
    pub fn users_of_entry(&self, kind: bool, name: &str) -> Vec<String> {
        let uses = |p: &Part| {
            let (mats, kinds) = p.uses();
            (if kind { kinds } else { mats }).iter().any(|n| n == name)
        };
        let mut out: Vec<String> = list_files(&self.dir.join("parts"), "tpart")
            .into_iter()
            .filter(|n| tachyon::place::load_part(&self.dir, n).is_ok_and(|p| uses(&p)))
            .collect();
        if uses(&self.part) && !out.contains(&self.part.bp.name) {
            out.push(self.part.bp.name.clone());
        }
        for it in &self.board.asm.items {
            if uses(&it.src) && !out.contains(&it.name) {
                out.push(it.name.clone());
            }
        }
        out.sort();
        out
    }

    /// Renames the entry `from` to `to` everywhere at once: the library (and its file), every part
    /// file that uses it, and whatever is open, including the undo steps of parts and the board.
    /// Says how many part files changed.
    pub fn apply_rename(&mut self, kind: bool, from: &str, to: &str) -> usize {
        if let Some(e) = self.lib.iter_mut().find(|e| e.kind == kind && e.name == from) {
            e.name = to.to_string();
        }
        // The library file: only this entry's line changes; the rest of it stays as it is.
        let lib_path = self.dir.join("library.tlib");
        if let Ok(text) = fs::read_to_string(&lib_path) {
            let taken = parse_library(&text).is_ok_and(|l| l.iter().any(|e| e.kind == kind && e.name == to));
            if !taken {
                let new: String = text
                    .split_inclusive('\n')
                    .map(|line| {
                        let body = line.trim_end_matches(['\r', '\n']);
                        match renamed_line(body, kind, from, to) {
                            Some(l) => l + &line[body.len()..],
                            None => line.to_string(),
                        }
                    })
                    .collect();
                if new != text {
                    if let Err(e) = self.save_file(&lib_path, &new) {
                        self.note = format!("Could not save the library: {e}");
                    }
                }
            }
        }
        let fix = |p: &mut Part| if kind { p.rename_kind(from, to) } else { p.rename_material(from, to) };
        let fix_placed = |it: &mut Placed| {
            fix(&mut it.src);
            fix(&mut it.part);
        };
        let mut files = 0;
        for name in list_files(&self.dir.join("parts"), "tpart") {
            let path = self.dir.join("parts").join(format!("{name}.tpart"));
            let Ok(mut p) = tachyon::place::load_part(&self.dir, &name) else { continue };
            if fix(&mut p) > 0 && self.save_file(&path, &p.text()).is_ok() {
                files += 1;
            }
        }
        fix(&mut self.part);
        self.board.asm.items.iter_mut().for_each(fix_placed);
        if let Some(p) = &mut self.board.pending {
            fix(&mut p.src);
            if let Some((_, it, _)) = &mut p.from {
                fix_placed(it);
            }
        }
        for m in [Mode::Part, Mode::Assembly] {
            let (undo, redo) = &mut self.hist[m.i()];
            for s in undo.iter_mut().chain(redo.iter_mut()) {
                match s {
                    Snap::Part(p) => {
                        fix(p);
                    }
                    Snap::Board(a) => a.items.iter_mut().for_each(fix_placed),
                    _ => {}
                }
            }
        }
        self.dirty[Mode::Library.i()] = self.library_differs();
        self.world.touch();
        self.scan_assets();
        files
    }

    /// Whether the library in memory differs from its file.
    pub fn library_differs(&self) -> bool {
        let saved = fs::read_to_string(self.dir.join("library.tlib")).ok().and_then(|t| parse_library(&t).ok());
        saved.map_or(true, |l| library_text(&self.project, &l) != library_text(&self.project, &self.lib))
    }

    // ---- parts and assemblies renamed or trashed ------------------------------------------------

    /// What names a part or an assembly: assemblies that hold a part, worlds that place either,
    /// saved or open with unsaved changes.
    pub fn users_of_file(&self, cat: assets::Cat, name: &str) -> Vec<String> {
        // (A file that comes out changed has a line naming it: the stand-in is in no file.)
        let mut out = Vec::new();
        if cat == assets::Cat::Part {
            if self.dirty[Mode::Assembly.i()] && self.board.recipe().items.iter().any(|it| it.name == name) {
                out.push("the open assembly".to_string());
            }
            for a in list_files(&self.dir.join("assemblies"), "tasm") {
                let text = fs::read_to_string(self.dir.join("assemblies").join(format!("{a}.tasm"))).unwrap_or_default();
                if retarget_assembly(&text, name, "\u{1}") != text {
                    out.push(format!("assembly {a}"));
                }
            }
        }
        let kind = match cat {
            assets::Cat::Part => format!("bp:{name}"),
            assets::Cat::Assembly => format!("asm:{name}"),
            _ => return out,
        };
        if self.dirty[Mode::World.i()] && self.world.recipe().features.iter().any(|f| f.kind == kind) {
            out.push("the open world".to_string());
        }
        for w in list_files(&self.dir.join("worlds"), "atlas") {
            let text = fs::read_to_string(self.dir.join("worlds").join(format!("{w}.atlas"))).unwrap_or_default();
            if retarget_atlas(&text, &kind, "\u{1}") != text {
                out.push(format!("world {w}"));
            }
        }
        out
    }

    /// Points every assembly and world that names `old` at `new`, on disk and in the tabs.
    pub fn retarget(&mut self, cat: assets::Cat, old: &str, new: &str) -> usize {
        let mut changed = 0;
        let (asm, part) = (cat == assets::Cat::Assembly, cat == assets::Cat::Part);
        if part {
            for a in list_files(&self.dir.join("assemblies"), "tasm") {
                let path = self.dir.join("assemblies").join(format!("{a}.tasm"));
                let Ok(text) = fs::read_to_string(&path) else { continue };
                let to = retarget_assembly(&text, old, new);
                if to != text && self.save_file(&path, &to).is_ok() {
                    changed += 1;
                }
            }
            let rename = |items: &mut Vec<Placed>| {
                for it in items.iter_mut().filter(|it| it.name == old) {
                    it.name = new.to_string();
                }
            };
            rename(&mut self.board.asm.items);
            if let Some(p) = &mut self.board.pending {
                if p.name == old {
                    p.name = new.to_string();
                }
                if let Some((_, it, _)) = &mut p.from {
                    if it.name == old {
                        it.name = new.to_string();
                    }
                }
            }
            let (undo, redo) = &mut self.hist[Mode::Assembly.i()];
            for s in undo.iter_mut().chain(redo.iter_mut()) {
                if let Snap::Board(a) = s {
                    rename(&mut a.items);
                }
            }
        }
        if !(asm || part) {
            return changed;
        }
        let prefix = if asm { "asm" } else { "bp" };
        let (old_kind, new_kind) = (format!("{prefix}:{old}"), format!("{prefix}:{new}"));
        for w in list_files(&self.dir.join("worlds"), "atlas") {
            let path = self.dir.join("worlds").join(format!("{w}.atlas"));
            let Ok(text) = fs::read_to_string(&path) else { continue };
            let to = retarget_atlas(&text, &old_kind, &new_kind);
            if to != text && self.save_file(&path, &to).is_ok() {
                changed += 1;
            }
        }
        self.world.retarget(&old_kind, &new_kind, new);
        let (undo, redo) = &mut self.hist[Mode::World.i()];
        for s in undo.iter_mut().chain(redo.iter_mut()) {
            if let Snap::World(a) = s {
                for f in a.features.iter_mut().filter(|f| f.kind == old_kind) {
                    f.kind = new_kind.clone();
                }
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_library_line_and_the_files_that_name_a_part_are_retargeted_in_place() {
        assert_eq!(renamed_line("material oak | # + | 1 2 3 | 4 5 6 | wood", false, "oak", "teak").unwrap(), "material teak | # + | 1 2 3 | 4 5 6 | wood");
        assert_eq!(renamed_line("kind mast | | | 1 2 3 | 0 0 0 | ship", true, "mast", "spar").unwrap(), "kind spar | | | 1 2 3 | 0 0 0 | ship");
        assert!(renamed_line("kind oak | o | 1 2 3", false, "oak", "teak").is_none(), "a thing is not a material");
        assert!(renamed_line("# material oak | #", false, "oak", "teak").is_none());
        let asm = "tachyon-assembly 1\nname a\npart hut 0 0 0 0 no\npart hutch 1 0 0 0 no\nend\n";
        assert_eq!(retarget_assembly(asm, "hut", "cot"), asm.replace("part hut ", "part cot "));
        let atlas = "feature 3 4 - bp:hut turn1\nfeature 3 4 - bp:hutch \nfeature 1 1 2 town bp:hut\n";
        assert_eq!(retarget_atlas(atlas, "bp:hut", "bp:cot"), "feature 3 4 - bp:cot turn1\nfeature 3 4 - bp:hutch \nfeature 1 1 2 town bp:hut\n");
    }
}
