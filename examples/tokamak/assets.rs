//! The Assets tab: everything in the project in one list, what is wrong with it, and what uses it.
//!
//! Materials and things from the library, parts, assemblies, worlds and art. The list is read from
//! the project's folders when the tab is opened (and after anything here changes them); each row
//! says what it is, and carries a `!` if something is wrong: a part that uses a material the library
//! does not have, a glyph that shows as `?` in ASCII mode, a file that will not read, parts that
//! overlap in an assembly, a world that places something no longer there. The panel says what.
//!
//! Renaming, copying and deleting work on the files: a deleted file is moved to the project's
//! `trash` folder, never erased, and a renamed part is renamed in what names it too.

use super::*;
use std::collections::HashMap;
use tachyon::library::STARTER_PARTS;
use tachyon::place::Placement;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cat {
    Material,
    Kind,
    Part,
    Assembly,
    World,
    Art,
}

pub const CATS: [Cat; 6] = [Cat::Material, Cat::Kind, Cat::Part, Cat::Assembly, Cat::World, Cat::Art];

impl Cat {
    pub fn plural(self) -> &'static str {
        match self {
            Cat::Material => "Materials",
            Cat::Kind => "Things",
            Cat::Part => "Parts",
            Cat::Assembly => "Assemblies",
            Cat::World => "Worlds",
            Cat::Art => "Art",
        }
    }
    pub fn single(self) -> &'static str {
        match self {
            Cat::Material => "material",
            Cat::Kind => "thing",
            Cat::Part => "part",
            Cat::Assembly => "assembly",
            Cat::World => "world",
            Cat::Art => "art",
        }
    }
    /// The folder and file ending of a kind of asset that is a file of its own.
    fn file(self) -> Option<(&'static str, &'static str)> {
        match self {
            Cat::Part => Some(("parts", "tpart")),
            Cat::Assembly => Some(("assemblies", "tasm")),
            Cat::World => Some(("worlds", "atlas")),
            Cat::Art => Some(("art", "tart")),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Row {
    pub cat: Cat,
    pub name: String,
    /// A line of what it is: size and role, tags, number of parts.
    pub info: String,
    /// What is wrong with it, one sentence each.
    pub bad: Vec<String>,
    /// Something worth saying that is not wrong.
    pub hint: Option<&'static str>,
}

#[derive(Default)]
pub struct Assets {
    pub rows: Vec<Row>,
    /// The selected row, as an index into `rows`.
    pub sel: usize,
    pub off: i32,
    pub filter: String,
    /// Which parts use each library entry: `(is a thing, name)` to part names.
    pub usage: HashMap<(bool, String), Vec<String>>,
}

impl Assets {
    fn matches(&self, r: &Row) -> bool {
        let f = self.filter.trim().to_lowercase();
        f.is_empty() || r.name.to_lowercase().contains(&f) || r.info.to_lowercase().contains(&f) || r.cat.single().contains(&f)
    }
    /// The rows that pass the filter, as indices into `rows`.
    pub fn visible(&self) -> Vec<usize> {
        (0..self.rows.len()).filter(|&i| self.matches(&self.rows[i])).collect()
    }
    pub fn selected(&self) -> Option<&Row> {
        self.rows.get(self.sel)
    }
    pub fn problems(&self) -> usize {
        self.rows.iter().filter(|r| !r.bad.is_empty()).count()
    }
    pub fn used_by(&self, kind: bool, name: &str) -> &[String] {
        self.usage.get(&(kind, name.to_string())).map_or(&[], |v| v.as_slice())
    }
}

/// The tab where a kind of file is edited.
fn tab_of(cat: Cat) -> Mode {
    match cat {
        Cat::Part => Mode::Part,
        Cat::Assembly => Mode::Assembly,
        Cat::World => Mode::World,
        _ => Mode::Art,
    }
}

/// `name` lines are rewritten in text, so the rest of a file stays exactly as it was.
fn rename_in_text(text: &str, new: &str) -> String {
    let mut done = false;
    let mut out = String::with_capacity(text.len() + 8);
    for line in text.split_inclusive('\n') {
        if !done && line.starts_with("name ") {
            done = true;
            out.push_str(&format!("name {new}"));
            out.push_str(if line.ends_with("\r\n") { "\r\n" } else { "\n" });
        } else {
            out.push_str(line);
        }
    }
    out
}

impl Tokamak {
    fn asset_path(&self, cat: Cat, name: &str) -> Option<PathBuf> {
        cat.file().map(|(dir, ext)| self.dir.join(dir).join(format!("{name}.{ext}")))
    }

    /// Reads the project again: the library as it is now, and every file on disk.
    pub fn scan_assets(&mut self) {
        let mut rows = Vec::new();
        let mut usage: HashMap<(bool, String), Vec<String>> = HashMap::new();
        for e in &self.lib {
            let info = if e.kind { format!("{} {}", e.glyph, e.tags.join(" ")) } else { format!("{}{} {}", e.glyph, e.floor, e.tags.join(" ")) };
            rows.push(Row { cat: if e.kind { Cat::Kind } else { Cat::Material }, name: e.name.clone(), info: info.trim().to_string(), bad: e.problems(), hint: None });
        }
        let sorted = |dir: &str, ext: &str| {
            let mut v = list_files(&self.dir.join(dir), ext);
            v.sort_by_key(|s| s.to_lowercase());
            v
        };
        for name in sorted("parts", "tpart") {
            let path = self.dir.join("parts").join(format!("{name}.tpart"));
            match fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| Part::from_text(&t)) {
                Ok(p) => {
                    let (mats, kinds) = p.uses();
                    for m in mats {
                        usage.entry((false, m)).or_default().push(name.clone());
                    }
                    for k in kinds {
                        usage.entry((true, k)).or_default().push(name.clone());
                    }
                    let info = format!(
                        "{} {}x{}x{}{}{}",
                        if p.meta.role.is_empty() { "-" } else { p.meta.role.as_str() },
                        p.bp.w,
                        p.bp.h,
                        p.bp.d,
                        if p.sockets.is_empty() { String::new() } else { format!(" {}s", p.sockets.len()) },
                        if p.meta.weight == 1 { String::new() } else { format!(" w{}", p.meta.weight) }
                    );
                    let bad = p.problems(&self.lib);
                    let hint = p.meta.role.is_empty().then_some("No role yet: i in the Part tab says what it is for, so G can scatter it.");
                    rows.push(Row { cat: Cat::Part, name, info, bad, hint });
                }
                Err(e) => rows.push(Row { cat: Cat::Part, name, info: "will not read".into(), bad: vec![e], hint: None }),
            }
        }
        for name in sorted("assemblies", "tasm") {
            match tachyon::place::load_assembly(&self.dir, &name) {
                Ok(a) => rows.push(Row { cat: Cat::Assembly, name, info: format!("{} part(s)", a.items.len()), bad: a.problems(), hint: None }),
                Err(e) => rows.push(Row { cat: Cat::Assembly, name, info: "will not read".into(), bad: vec![e], hint: None }),
            }
        }
        for name in sorted("worlds", "atlas") {
            let path = self.dir.join("worlds").join(format!("{name}.atlas"));
            match fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| world::parse_world(&t)) {
                Ok(a) => {
                    let placed: Vec<Placement> = a.features.iter().filter_map(Placement::of).collect();
                    let mut bad = Vec::new();
                    for p in &placed {
                        let (folder, ext) = if p.assembly { ("assemblies", "tasm") } else { ("parts", "tpart") };
                        let problem = format!("places '{}', which is not in {folder}/", p.name);
                        if !self.dir.join(folder).join(format!("{}.{ext}", p.name)).is_file() && !bad.contains(&problem) {
                            bad.push(problem);
                        }
                    }
                    rows.push(Row { cat: Cat::World, name, info: format!("{}x{} regions, {} placed", a.w, a.h, placed.len()), bad, hint: None });
                }
                Err(e) => rows.push(Row { cat: Cat::World, name, info: "will not read".into(), bad: vec![e], hint: None }),
            }
        }
        for name in sorted("art", "tart") {
            let path = self.dir.join("art").join(format!("{name}.tart"));
            match fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| Art::from_text(&t)) {
                Ok(a) => rows.push(Row { cat: Cat::Art, name, info: format!("{} x {}", a.w, a.h), bad: vec![], hint: None }),
                Err(e) => rows.push(Row { cat: Cat::Art, name, info: "will not read".into(), bad: vec![e], hint: None }),
            }
        }
        // By kind of asset, then by name.
        rows.sort_by_key(|r| (CATS.iter().position(|c| *c == r.cat).unwrap_or(9), r.name.to_lowercase()));
        let keep = self.assets.selected().map(|r| (r.cat, r.name.clone()));
        self.assets.rows = rows;
        self.assets.usage = usage;
        self.assets.sel = keep.and_then(|(c, n)| self.assets.rows.iter().position(|r| r.cat == c && r.name == n)).unwrap_or(0).min(self.assets.rows.len().saturating_sub(1));
    }

    /// Opens the asset in the tab where it is edited.
    fn open_asset(&mut self, r: &Row) {
        match r.cat {
            Cat::Material | Cat::Kind => {
                if let Some(i) = self.lib.iter().position(|e| e.kind == (r.cat == Cat::Kind) && e.name == r.name) {
                    self.pick = i;
                    self.lib_filter.clear();
                    self.mode = Mode::Library;
                }
            }
            Cat::Part => {
                self.mode = Mode::Part;
                self.guard(Act::OpenPart(r.name.clone()));
            }
            Cat::Assembly => {
                self.mode = Mode::Assembly;
                self.guard(Act::OpenAssembly(r.name.clone()));
            }
            Cat::World => {
                self.mode = Mode::World;
                self.guard(Act::OpenWorld(r.name.clone()));
            }
            Cat::Art => {
                self.mode = Mode::Art;
                self.guard(Act::OpenArt(r.name.clone()));
            }
        }
    }

    /// Asks before trashing a file or removing a library entry, saying what still uses it.
    fn ask_delete(&mut self, r: Row) {
        let users = match r.cat {
            Cat::Material | Cat::Kind => self.users_of_entry(r.cat == Cat::Kind, &r.name),
            cat => self.users_of_file(cat, &r.name),
        };
        self.warn = if users.is_empty() {
            String::new()
        } else {
            let what = match r.cat {
                Cat::Material | Cat::Kind => "will draw it red",
                Cat::Part => "will not open without it",
                _ => "will be left without it",
            };
            format!("Used by {} (they {what}).", users.join(", "))
        };
        self.confirm = Some(Act::DeleteAsset(r.cat, r.name));
    }

    pub fn assets_key(&mut self, k: KeyEvent) {
        let vis = self.assets.visible();
        let at = vis.iter().position(|&i| i == self.assets.sel).unwrap_or(0);
        // (`clamp` panics if the top is below the bottom: a filter can leave nothing to show.)
        let go = |a: &mut Assets, to: i32| {
            if let Some(&i) = vis.get(to.min(vis.len() as i32 - 1).max(0) as usize) {
                a.sel = i;
            }
        };
        match k.key {
            Key::Up => go(&mut self.assets, at as i32 - 1),
            Key::Down => go(&mut self.assets, at as i32 + 1),
            Key::PageUp => go(&mut self.assets, at as i32 - 10),
            Key::PageDown => go(&mut self.assets, at as i32 + 10),
            Key::Home => go(&mut self.assets, 0),
            Key::End => go(&mut self.assets, vis.len() as i32 - 1),
            Key::Char('/') => self.ask = Some((Ask::Filter, self.assets.filter.clone())),
            Key::Char('n') => {
                // The next row with something wrong, wrapping round.
                let n = vis.len();
                if let Some(i) = (1..=n).map(|d| vis[(at + d) % n.max(1)]).find(|&i| !self.assets.rows[i].bad.is_empty()) {
                    self.assets.sel = i;
                } else {
                    self.note = "Nothing is wrong".into();
                }
            }
            Key::Enter => {
                if let Some(r) = self.assets.selected().cloned() {
                    self.open_asset(&r);
                }
            }
            Key::Char('r') => {
                if let Some(name) = self.assets.selected().map(|r| r.name.clone()) {
                    self.ask_with(Ask::AssetRename, name);
                }
            }
            Key::Char('d') => {
                if let Some(r) = self.assets.selected().cloned() {
                    self.duplicate_asset(&r);
                }
            }
            Key::Delete => {
                if let Some(r) = self.assets.selected().cloned() {
                    self.ask_delete(r);
                }
            }
            Key::Char('K') => self.add_starter_kit(),
            Key::Char('c') => {
                self.scan_assets();
                self.note = format!("Read the project again: {} asset(s), {} with something wrong", self.assets.rows.len(), self.assets.problems());
            }
            _ => {}
        }
    }

    /// Writes the starter kit's parts into the project's parts folder, leaving any that are
    /// already there, and adds to the library any materials and things they need that it lacks.
    pub fn add_starter_kit(&mut self) {
        let dir = self.dir.join("parts");
        let _ = fs::create_dir_all(&dir);
        let (mut added, mut kept, mut first) = (0, 0, None);
        let seed = parse_library(SEED_LIBRARY).unwrap_or_default();
        let mut missing: Vec<Entry> = Vec::new();
        for (name, text) in STARTER_PARTS {
            let path = dir.join(format!("{name}.tpart"));
            if path.exists() {
                kept += 1;
                continue;
            }
            // Written the way the Tokamak writes a part: read, then written back out.
            let Ok(part) = Part::from_text(text) else { continue };
            if write_atomic(&path, &part.text()).is_err() {
                continue;
            }
            added += 1;
            first.get_or_insert(name);
            let (mats, kinds) = part.uses();
            for (kind, n) in mats.iter().map(|n| (false, n)).chain(kinds.iter().map(|n| (true, n))) {
                let have = |l: &[Entry]| l.iter().any(|e| e.kind == kind && &e.name == n);
                if !have(&self.lib) && !have(&missing) {
                    missing.extend(seed.iter().find(|e| e.kind == kind && &e.name == n).cloned());
                }
            }
        }
        if !missing.is_empty() {
            self.checkpoint_in(Mode::Library);
            self.lib.extend(missing.iter().cloned());
        }
        self.world.touch(); // new parts may be what a world was waiting for
        self.scan_assets();
        if let Some(i) = first.and_then(|n| self.assets.rows.iter().position(|r| r.cat == Cat::Part && r.name == n)) {
            self.assets.sel = i;
        }
        let kit = if kept > 0 { format!("; kept the {kept} you already have") } else { String::new() };
        let lib = if missing.is_empty() { String::new() } else { format!("; added {} library entr{} they use (Ctrl+S saves)", missing.len(), if missing.len() == 1 { "y" } else { "ies" }) };
        self.note = format!("Added {added} starter part(s) (hut, cottage, wall-run, tower, gatehouse){kit}{lib}");
    }

    /// A free name beside `name`: `name-2`, `name-3`...
    fn free_name(&self, cat: Cat, name: &str) -> String {
        for n in 2.. {
            let cand = format!("{name}-{n}");
            let taken = match self.asset_path(cat, &cand) {
                Some(p) => p.exists(),
                None => self.lib.iter().any(|e| e.kind == (cat == Cat::Kind) && e.name == cand),
            };
            if !taken {
                return cand;
            }
        }
        unreachable!()
    }

    fn duplicate_asset(&mut self, r: &Row) {
        match r.cat {
            Cat::Material | Cat::Kind => {
                if let Some(i) = self.lib.iter().position(|e| e.kind == (r.cat == Cat::Kind) && e.name == r.name) {
                    self.pick = i;
                    self.mode = Mode::Library;
                    self.library_key(KeyEvent::plain(Key::Char('d')));
                }
            }
            cat => {
                let Some(from) = self.asset_path(cat, &r.name) else { return };
                let new = self.free_name(cat, &r.name);
                let Some(to) = self.asset_path(cat, &new) else { return };
                let result = fs::read_to_string(&from).and_then(|t| write_atomic(&to, &rename_in_text(&t, &new)));
                self.note = match result {
                    Ok(()) => format!("Copied {} to {new}", r.name),
                    Err(e) => format!("Could not copy {}: {e}", r.name),
                };
                self.scan_assets();
                if let Some(i) = self.assets.rows.iter().position(|x| x.cat == cat && x.name == new) {
                    self.assets.sel = i;
                }
            }
        }
    }

    /// Moves a file into the project's `trash` folder (a name already there gets a number).
    pub fn to_trash(&self, path: &Path) -> io::Result<PathBuf> {
        let trash = self.dir.join("trash");
        fs::create_dir_all(&trash)?;
        let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
        let mut to = trash.join(&file);
        let mut n = 1;
        while to.exists() {
            to = trash.join(format!("{file}.{n}"));
            n += 1;
        }
        fs::rename(path, &to)?;
        Ok(to)
    }

    pub fn delete_asset(&mut self, cat: Cat, name: &str) {
        match cat {
            Cat::Material | Cat::Kind => {
                let Some(i) = self.lib.iter().position(|e| e.kind == (cat == Cat::Kind) && e.name == name) else { return };
                let used = self.assets.used_by(cat == Cat::Kind, name).len();
                self.checkpoint_in(Mode::Library);
                self.lib.remove(i);
                self.pick = self.pick.min(self.lib.len().saturating_sub(1));
                self.note = if used > 0 { format!("Removed {name}; {used} part(s) still use it and will draw it red (Ctrl+Z brings it back)") } else { format!("Removed {name} (Ctrl+Z brings it back)") };
            }
            cat => {
                let Some(path) = self.asset_path(cat, name) else { return };
                self.note = match self.to_trash(&path) {
                    Ok(_) => format!("Moved {name} to the project's trash folder"),
                    Err(e) => format!("Could not move {name}: {e}"),
                };
                let m = tab_of(cat);
                // The document open in its tab is no longer on disk under that name.
                if self.origin[m.i()].as_deref() == Some(name) {
                    self.origin[m.i()] = None;
                }
                self.world.touch();
            }
        }
        self.scan_assets();
    }

    pub fn rename_asset(&mut self, cat: Cat, old: &str, raw: &str) {
        // A library entry's name is text in a file; only a file's name has to be a safe one.
        let file = cat.file().is_some();
        let (new, changed) = if file { clean_file_name(raw) } else { (raw.trim().to_string(), false) };
        if new == old {
            return;
        }
        match cat {
            Cat::Material | Cat::Kind => {
                if let Some(i) = self.lib.iter().position(|e| e.kind == (cat == Cat::Kind) && e.name == old) {
                    self.rename_entry(i, &new);
                }
            }
            cat => {
                let (Some(from), Some(to)) = (self.asset_path(cat, old), self.asset_path(cat, &new)) else { return };
                // On Windows a change of capitals only is the same file.
                let recase = new.eq_ignore_ascii_case(old);
                if to.exists() && !recase {
                    self.note = format!("There is already a {} called {new}", cat.single());
                    return;
                }
                let moved = fs::read_to_string(&from).and_then(|t| {
                    let text = rename_in_text(&t, &new);
                    if recase {
                        self.save_file(&from, &text).and_then(|_| fs::rename(&from, &to))
                    } else {
                        write_atomic(&to, &text).and_then(|_| self.to_trash(&from).map(|_| ()))
                    }
                });
                if let Err(e) = moved {
                    self.note = format!("Could not rename {old}: {e}");
                    return;
                }
                let users = self.retarget(cat, old, &new);
                let safe = if changed { " (cleaned to a safe file name)" } else { "" };
                let too = if users > 0 { format!(", and in {users} assembly or world file(s) that name it") } else { String::new() };
                self.note = format!("Renamed {old} to {new}{safe}{too}; the old file is in trash/");
                // If it is the one open, its name changes with it.
                let m = tab_of(cat);
                if self.origin[m.i()].as_deref() == Some(old) {
                    self.origin[m.i()] = Some(new.clone());
                    match cat {
                        Cat::Part => self.part.bp.name = new.clone(),
                        Cat::Assembly => self.board.asm.name = new.clone(),
                        Cat::World => self.world.atlas.name = new.clone(),
                        _ => self.art.name = new.clone(),
                    }
                }
            }
        }
        self.scan_assets();
        if let Some(i) = self.assets.rows.iter().position(|x| x.cat == cat && x.name == new) {
            self.assets.sel = i;
        }
    }

    pub fn draw_assets(&mut self, f: &mut Frame, r: Rect) {
        let vis = self.assets.visible();
        // Section titles and rows, in order.
        enum Line {
            Head(Cat, usize),
            Row(usize),
        }
        let mut lines: Vec<Line> = Vec::new();
        for c in CATS {
            let rows: Vec<usize> = vis.iter().copied().filter(|&i| self.assets.rows[i].cat == c).collect();
            if rows.is_empty() {
                continue;
            }
            lines.push(Line::Head(c, rows.len()));
            lines.extend(rows.into_iter().map(Line::Row));
        }
        let win = (r.h - 3).max(1);
        let at = lines.iter().position(|l| matches!(l, Line::Row(i) if *i == self.assets.sel)).unwrap_or(0) as i32;
        self.assets.off = follow(self.assets.off, at, lines.len() as i32, win);
        let head = format!(
            "{} asset(s){}{}",
            self.assets.rows.len(),
            if self.assets.problems() > 0 { format!(", {} with something wrong (n: next)", self.assets.problems()) } else { String::new() },
            if self.assets.filter.is_empty() { String::new() } else { format!("   filter: {}", self.assets.filter) }
        );
        f.text_clip(r.x + 1, r.y, r.w - 2, &head, if self.assets.problems() > 0 { GOLD } else { DIM }, BG);
        if lines.is_empty() {
            let msg = if self.assets.rows.is_empty() { "Nothing in this project yet. K adds a starter kit of parts; Ctrl+N makes one." } else { "Nothing matches the filter (/ changes it)." };
            f.text_clip(r.x + 2, r.y + 2, r.w - 4, msg, DIM, BG);
        }
        for (row, line) in lines.iter().enumerate().skip(self.assets.off as usize).take(win as usize) {
            let y = r.y + 2 + row as i32 - self.assets.off;
            match line {
                Line::Head(c, n) => {
                    f.text_clip(r.x + 1, y, r.w - 2, &format!("{} ({n})", c.plural()), GOLD, BG);
                }
                Line::Row(i) => {
                    let row = &self.assets.rows[*i];
                    let on = *i == self.assets.sel;
                    let mark = if row.bad.is_empty() { ' ' } else { '!' };
                    f.set(r.x + 1, y, Cell::new(mark, RED, BG));
                    let mut x = r.x + 3;
                    if matches!(row.cat, Cat::Material | Cat::Kind) {
                        if let Some(e) = self.entry(&row.name, row.cat == Cat::Kind) {
                            f.set(x, y, Cell::new(e.glyph, e.fg, if e.kind { BG } else { e.bg }));
                            if !e.kind {
                                f.set(x + 1, y, Cell::new(e.floor, e.fg.lerp(e.bg, 0.35), e.bg));
                            }
                        }
                        x += 3;
                    }
                    let text = format!("{}{:<20} {}", if on { "> " } else { "  " }, row.name, row.info);
                    f.text_clip(x, y, r.x + r.w - x - 1, &text, if on { INK } else { DIM }, BG);
                    self.hits.push((r.x + 1, y, r.w - 2, Hit::Asset(*i)));
                }
            }
        }

        // The panel: the selected asset up close.
        let mut y = r.y;
        if let Some(row) = self.assets.selected().cloned() {
            self.panel_text(f, &mut y, &format!("{} ({})", row.name, row.cat.single()), GOLD);
            self.panel_text(f, &mut y, &row.info, DIM);
            match row.cat {
                Cat::Material | Cat::Kind => {
                    let used = self.assets.used_by(row.cat == Cat::Kind, &row.name).to_vec();
                    self.panel_text(f, &mut y, &if used.is_empty() { "used by no part".to_string() } else { format!("used by {} part(s):", used.len()) }, INK);
                    for u in used.iter().take(6) {
                        self.panel_text(f, &mut y, &format!("  {u}"), DIM);
                    }
                }
                Cat::Part => self.panel_text(f, &mut y, "Enter opens it in the Part tab", DIM),
                Cat::Assembly => self.panel_text(f, &mut y, "Enter: open in the Assembly tab", DIM),
                Cat::World => self.panel_text(f, &mut y, "Enter opens it in the World tab", DIM),
                Cat::Art => self.panel_text(f, &mut y, "Enter opens it in the Art tab", DIM),
            }
            let wrapped = |s: &str| tachyon::ui::wrap(s, (PANEL_W - 4) as usize);
            for b in row.bad.iter().take(6) {
                // Long sentences wrap over a few panel lines.
                for (k, line) in wrapped(b).iter().take(3).enumerate() {
                    self.panel_text(f, &mut y, &format!("{}{line}", if k == 0 { "! " } else { "  " }), RED);
                }
            }
            for line in row.hint.iter().flat_map(|h| wrapped(h)) {
                self.panel_text(f, &mut y, &line, DIM);
            }
            y += 1;
        }
        for help in ["Up Down pick    Enter open", "/ filter    n next problem", "r rename  d copy  Del trash", "K starter kit    c read again", "Del of a file: to trash/"] {
            self.panel_text(f, &mut y, help, DIM);
        }
    }
}
