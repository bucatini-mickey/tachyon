//! The Assembly tab: parts placed together on a board and snapped on their sockets, for castles,
//! towns and ships built from parts. The engine does the fitting ([`tachyon::assembly`]); this is
//! the screen for it.
//!
//! Adding a part (`a`) shows it at the first place where one of its sockets meets an open socket
//! already on the board; Space tries the next place (and the next way up it can sit), `m` lets go
//! of the sockets and moves it by hand, Enter (or a second click) puts it down. `B` bakes the whole board into one
//! new part (open in the Part tab), `Ctrl+S` saves the arrangement as a recipe that names its
//! parts, so changing a part changes every assembly that uses it.

use super::*;
use tachyon::assembly::{Assembly, Placed, Snap};
use tachyon::geom::Pos;
use tachyon::library::DIRS;
use tachyon::rng::Rng;
use tachyon::templates::{scatter, Templates};

/// A part being added: where it would go, as a snap on an open socket or by hand.
pub struct Pending {
    pub name: String,
    pub src: Part,
    pub snaps: Vec<Snap>,
    /// The snap in use; `None` while it is being placed by hand.
    pub pick: Option<usize>,
    pub at: Pos,
    pub rot: u8,
    pub flip: bool,
    /// A part taken off the board to be snapped again: its old place, to put back on Esc, and
    /// whether the board was unsaved before.
    pub from: Option<(usize, Placed, bool)>,
    /// A click put it where it is, so another on the same cell puts it down.
    pub clicked: bool,
}

impl Pending {
    /// Where it sits now, and how it is turned.
    pub fn current(&self) -> (Pos, u8, bool) {
        match self.pick.and_then(|i| self.snaps.get(i)) {
            Some(s) => (s.at, s.rot, s.flip),
            None => (self.at, self.rot, self.flip),
        }
    }
    pub fn part(&self) -> Part {
        let (_, rot, flip) = self.current();
        self.src.oriented(rot, flip)
    }
    /// Lets go of the snap it is on, keeping the place and the turn.
    fn by_hand(&mut self) {
        if let Some(i) = self.pick.take() {
            let s = &self.snaps[i];
            (self.at, self.rot, self.flip) = (s.at, s.rot, s.flip);
        }
    }
}

pub struct Board {
    pub asm: Assembly,
    pub sel: usize,
    pub cx: i32,
    pub cy: i32,
    pub z: i32,
    /// The board cell at the top left of the view; `None` until first drawn (then centred).
    pub off: Option<(i32, i32)>,
    pub pending: Option<Pending>,
    /// The arrows move the selected part: where it was, to go back to on Esc, and whether the
    /// board was unsaved before.
    pub moving: Option<(Pos, bool)>,
    /// Which scatter this is (so each press makes a different village).
    pub seed: u64,
}

impl Board {
    pub fn new() -> Board {
        Board { asm: Assembly::new("assembly"), sel: 0, cx: 0, cy: 0, z: 0, off: None, pending: None, moving: None, seed: 1 }
    }
    /// The assembly as it is saved: a part taken off to be snapped again is still where it was.
    pub fn recipe(&self) -> Assembly {
        let mut a = self.asm.clone();
        if let Some((i, item, _)) = self.pending.as_ref().and_then(|p| p.from.as_ref()) {
            a.items.insert((*i).min(a.items.len()), item.clone());
        }
        a
    }
    pub fn pos(&self) -> Pos {
        Pos::new(self.cx, self.cy, self.z)
    }
    pub fn selected(&self) -> Option<&Placed> {
        self.asm.items.get(self.sel)
    }
    fn go(&mut self, p: Pos) {
        (self.cx, self.cy, self.z) = (p.x, p.y, p.z);
    }
}

/// A short word for where a socket points.
fn dir_word(d: usize) -> &'static str {
    ["north", "east", "south", "west", "up", "down"][d.min(5)]
}

impl Tokamak {
    /// Opens an assembly recipe (the parts it names are read from the project's parts folder).
    pub fn open_assembly(&mut self, name: &str) -> bool {
        match tachyon::place::load_assembly(&self.dir, name) {
            Ok(mut asm) => {
                asm.name = name.to_string();
                self.board = Board::new();
                // Start looking at the middle of it.
                if let Some((lo, hi)) = asm.bounds() {
                    (self.board.cx, self.board.cy, self.board.z) = ((lo.x + hi.x) / 2, (lo.y + hi.y) / 2, lo.z.max(0));
                }
                self.board.asm = asm;
                self.reset(Mode::Assembly);
                self.origin[Mode::Assembly.i()] = Some(name.to_string());
                let n = self.board.asm.items.len();
                self.note = format!("Opened assembly {name}: {n} part(s)");
                true
            }
            Err(e) => {
                self.note = format!("Could not open assembly {name}: {e}");
                false
            }
        }
    }

    /// A part was saved: the copies of it on the board take the new plan.
    pub fn refresh_board(&mut self, name: &str) {
        let src = self.part.clone();
        let b = &mut self.board;
        for it in b.asm.items.iter_mut().filter(|it| it.name == name) {
            it.src = src.clone();
            it.orient(it.rot, it.flip);
        }
        if let Some(p) = &mut b.pending {
            if let Some((_, it, _)) = &mut p.from {
                if it.name == name {
                    it.src = src.clone();
                    it.orient(it.rot, it.flip);
                }
            }
            if p.name == name {
                p.src = src.clone();
                if p.pick.is_some() {
                    let prefer = (!b.asm.items.is_empty()).then(|| b.sel.min(b.asm.items.len() - 1));
                    p.snaps = b.asm.snaps(&p.src, prefer);
                    p.pick = (!p.snaps.is_empty()).then_some(0);
                }
            }
        }
    }

    /// A new, empty board.
    pub fn new_assembly(&mut self, name: &str) {
        self.board = Board::new();
        self.board.asm.name = name.to_string();
        self.reset(Mode::Assembly);
        self.origin[Mode::Assembly.i()] = None;
        self.note = format!("New assembly {name}: a adds the first part");
    }

    /// Starts adding the part `name` from the project (the picker's answer).
    pub fn board_add(&mut self, name: &str) {
        // A recipe's line is split at spaces, so it could not name such a part.
        if name.contains(char::is_whitespace) {
            self.note = format!("'{name}' has a space in its name: rename it first (Assets tab, r)");
            return;
        }
        match tachyon::place::load_part(&self.dir, name) {
            Ok(src) => self.board_begin(name, src, None),
            Err(e) => self.note = format!("Could not read {name}: {e}"),
        }
    }

    fn board_begin(&mut self, name: &str, src: Part, from: Option<(usize, Placed, bool)>) {
        let b = &mut self.board;
        let prefer = (!b.asm.items.is_empty()).then(|| b.sel.min(b.asm.items.len() - 1));
        let snaps = b.asm.snaps(&src, prefer);
        let first = snaps.first().map(|s| s.at);
        let clean = snaps.iter().filter(|s| s.overlap == 0).count();
        let at = b.pos();
        b.pending = Some(Pending { name: name.to_string(), src, snaps, pick: first.map(|_| 0), at, rot: 0, flip: false, from, clicked: false });
        b.moving = None;
        if let Some(p) = first {
            b.go(p);
        }
        self.note = if b.asm.items.is_empty() {
            format!("First part, {name}: arrows move it, r turns, Enter puts it down")
        } else if first.is_none() {
            format!("No socket on the board fits {name}: place it by hand (arrows), Enter puts it down")
        } else {
            format!("{name}: {} way(s) to snap it on ({clean} clean). Space tries the next, Enter puts it down", self.board.pending.as_ref().map_or(0, |p| p.snaps.len()))
        };
    }

    fn board_accept(&mut self) {
        let Some(p) = self.board.pending.take() else { return };
        let (at, rot, flip) = p.current();
        // A part taken off to be snapped again already has its undo step.
        let i = match &p.from {
            Some((i, ..)) => {
                let i = (*i).min(self.board.asm.items.len());
                self.board.asm.items.insert(i, Placed::new(&p.name, p.src.clone(), at, rot, flip));
                i
            }
            None => {
                self.checkpoint_in(Mode::Assembly);
                self.board.asm.add(&p.name, p.src.clone(), at, rot, flip)
            }
        };
        self.board.sel = i;
        self.board.go(at);
        let problems = self.board.asm.problems();
        self.note = if problems.is_empty() { format!("Placed {}", p.name) } else { format!("Placed {}, but {}", p.name, problems[problems.len() - 1]) };
    }

    fn board_cancel(&mut self) {
        let Some(p) = self.board.pending.take() else { return };
        self.note = "Not placed".into();
        if let Some((i, item, was_dirty)) = p.from {
            let i = i.min(self.board.asm.items.len());
            self.board.asm.items.insert(i, item);
            self.board.sel = i;
            self.drop_checkpoint(Mode::Assembly, was_dirty);
            self.note = "Put back".into();
        }
    }

    /// Lets go of whatever is being placed or moved, leaving the board as it was.
    pub fn board_abandon(&mut self) {
        if self.board.pending.is_some() {
            return self.board_cancel();
        }
        if let Some((at, was_dirty)) = self.board.moving.take() {
            if let Some(it) = self.board.asm.items.get_mut(self.board.sel) {
                it.at = at;
            }
            self.board.go(at);
            self.drop_checkpoint(Mode::Assembly, was_dirty);
            self.note = "Put back".into();
        }
    }

    fn board_pending_key(&mut self, k: KeyEvent) {
        let big = if k.shift { 5 } else { 1 };
        match k.key {
            Key::Enter => return self.board_accept(),
            Key::Esc => return self.board_cancel(),
            _ => {}
        }
        let Some(p) = self.board.pending.as_mut() else { return };
        p.clicked = false;
        let n = p.snaps.len();
        match (k.key, p.pick) {
            (Key::Char(' ') | Key::Char('n') | Key::Right | Key::Down | Key::Tab, Some(i)) => p.pick = Some((i + 1) % n),
            (Key::Char('N') | Key::Left | Key::Up | Key::BackTab, Some(i)) => p.pick = Some((i + n - 1) % n),
            (Key::Char('m'), Some(_)) => p.by_hand(),
            (Key::Char('m') | Key::Char('s'), None) if n > 0 => p.pick = Some(0),
            (Key::Left, None) => p.at.x -= big,
            (Key::Right, None) => p.at.x += big,
            (Key::Up, None) => p.at.y -= big,
            (Key::Down, None) => p.at.y += big,
            (Key::PageUp, _) => {
                p.by_hand();
                p.at.z += 1;
            }
            (Key::PageDown, _) => {
                p.by_hand();
                p.at.z -= 1;
            }
            (Key::Char('r'), _) => {
                p.by_hand();
                p.rot = (p.rot + 1) % 4;
            }
            (Key::Char('f'), _) => {
                p.by_hand();
                p.flip = !p.flip;
            }
            _ => {}
        }
        let (at, ..) = p.current();
        self.board.go(at);
    }

    pub fn board_key(&mut self, k: KeyEvent) {
        if self.board.pending.is_some() {
            return self.board_pending_key(k);
        }
        let big = if k.shift { 5 } else { 1 };
        let n = self.board.asm.items.len();
        let sel = self.board.sel.min(n.saturating_sub(1));
        if let Some((was_at, was_dirty)) = self.board.moving {
            let Some(it) = self.board.asm.items.get_mut(sel) else {
                self.board.moving = None;
                return;
            };
            match k.key {
                Key::Left => it.at.x -= big,
                Key::Right => it.at.x += big,
                Key::Up => it.at.y -= big,
                Key::Down => it.at.y += big,
                Key::PageUp => it.at.z += 1,
                Key::PageDown => it.at.z -= 1,
                Key::Esc => return self.board_abandon(),
                Key::Enter | Key::Char('m') => {
                    // Not moved at all: there is nothing to undo.
                    if it.at == was_at {
                        self.drop_checkpoint(Mode::Assembly, was_dirty);
                    }
                    self.board.moving = None;
                    self.note = "Put down".into();
                    return;
                }
                _ => {}
            }
            let at = self.board.asm.items[sel].at;
            self.board.go(at);
            return;
        }
        match k.key {
            Key::Left => self.board.cx -= big,
            Key::Right => self.board.cx += big,
            Key::Up => self.board.cy -= big,
            Key::Down => self.board.cy += big,
            Key::PageUp => self.board.z += 1,
            Key::PageDown => self.board.z -= 1,
            Key::Char('a') => self.open_picker(Listing::AddPart),
            Key::Char('[') => self.board.sel = (sel + n.max(1) - 1) % n.max(1),
            Key::Char(']') => self.board.sel = (sel + 1) % n.max(1),
            Key::Char('m') if n > 0 => {
                let was_dirty = self.dirty[Mode::Assembly.i()];
                self.checkpoint_in(Mode::Assembly);
                self.board.sel = sel;
                self.board.moving = Some((self.board.asm.items[sel].at, was_dirty));
                self.note = "Moving: arrows (Shift 5), PgUp PgDn level, Enter puts it down, Esc puts it back".into();
            }
            Key::Char(c @ ('r' | 'f')) if n > 0 => {
                self.checkpoint_in(Mode::Assembly);
                let it = &mut self.board.asm.items[sel];
                if c == 'r' {
                    it.orient(it.rot + 1, it.flip);
                } else {
                    it.orient(it.rot, !it.flip);
                }
                self.note = format!("{} turned {} quarter(s){}", it.name, it.rot, if it.flip { ", mirrored" } else { "" });
            }
            Key::Delete if n > 0 => {
                self.checkpoint_in(Mode::Assembly);
                let gone = self.board.asm.items.remove(sel);
                self.board.sel = sel.min(self.board.asm.items.len().saturating_sub(1));
                self.note = format!("Removed {} (Ctrl+Z brings it back)", gone.name);
            }
            Key::Char('d') if n > 0 => {
                self.checkpoint_in(Mode::Assembly);
                let mut copy = self.board.asm.items[sel].clone();
                copy.at.x += copy.size().0 + 1;
                self.board.asm.items.push(copy);
                self.board.sel = self.board.asm.items.len() - 1;
                let at = self.board.asm.items[self.board.sel].at;
                self.board.go(at);
                self.note = "Copied it to the right: m moves it".into();
            }
            Key::Char('s') if n > 0 => {
                // Take it off the board and snap it on again somewhere else.
                let was_dirty = self.dirty[Mode::Assembly.i()];
                self.checkpoint_in(Mode::Assembly);
                let item = self.board.asm.items.remove(sel);
                let (name, src) = (item.name.clone(), item.src.clone());
                self.board_begin(&name, src, Some((sel, item, was_dirty)));
            }
            Key::Char('o') if n > 0 => {
                let name = self.board.asm.items[sel].name.clone();
                self.mode = Mode::Part;
                self.guard(Act::OpenPart(name));
            }
            Key::Char('B') => {
                self.guard(Act::Bake);
            }
            Key::Char('G') => self.ask = Some((Ask::Scatter, "house 6".into())),
            _ => {}
        }
        // The cursor picks the part under it.
        if matches!(k.key, Key::Left | Key::Right | Key::Up | Key::Down | Key::PageUp | Key::PageDown) {
            if let Some(i) = self.board.asm.item_at(self.board.pos()) {
                self.board.sel = i;
            }
        }
    }

    /// A click on the board: put the cursor there and pick the part under it. While a part is
    /// being placed, a click moves it there, a second click on the same cell puts it down and a
    /// right click lets it go.
    pub fn board_click(&mut self, m: MouseEvent, right: bool) {
        let (vx, vy, ..) = self.view;
        let off = self.board.off.unwrap_or((0, 0));
        let (bx, by) = (m.x - vx + off.0, m.y - vy + off.1);
        let z = self.board.z;
        let same = (bx, by) == (self.board.cx, self.board.cy);
        if let Some(p) = self.board.pending.as_mut() {
            if right {
                return self.board_cancel();
            }
            if same && p.clicked {
                return self.board_accept();
            }
            p.by_hand();
            (p.at.x, p.at.y) = (bx, by);
            p.clicked = true;
            self.board.go(Pos::new(bx, by, z));
            return;
        }
        if right {
            return;
        }
        self.board.go(Pos::new(bx, by, z));
        if let Some(i) = self.board.asm.item_at(Pos::new(bx, by, z)) {
            self.board.sel = i;
        }
    }

    /// Bakes the board into one part and opens it in the Part tab.
    pub fn bake(&mut self) {
        if self.board.asm.items.is_empty() {
            self.note = "Nothing to bake: add parts first".into();
            return;
        }
        let (name, _) = clean_file_name(&self.board.asm.name);
        let part = self.board.asm.flatten(&name);
        let (w, h, d) = (part.bp.w, part.bp.h, part.bp.d);
        let open = part.sockets.len();
        self.part = part;
        (self.cx, self.cy, self.z) = (0, 0, 0);
        self.reset(Mode::Part);
        self.dirty[Mode::Part.i()] = true;
        self.origin[Mode::Part.i()] = None;
        self.mode = Mode::Part;
        self.note = format!("Baked into one part, {name}: {w} x {h} x {d}, {open} open socket(s). It is in the Part tab; Ctrl+S saves it, i says what it is for");
    }

    /// Fills a plot with parts of a role, as a generator would ("house 6", or "house 6 40 30").
    pub fn board_scatter(&mut self, text: &str) {
        let v: Vec<&str> = text.split_whitespace().collect();
        let Some(role) = v.first() else { return };
        let num = |i: usize, d: i32| v.get(i).and_then(|s| s.parse::<i32>().ok()).unwrap_or(d);
        let (count, w, h) = (num(1, 6).clamp(1, 200) as usize, num(2, 48).clamp(4, 400), num(3, 32).clamp(4, 400));
        let (templates, errors) = Templates::load_dir(&self.dir.join("parts"));
        if templates.with_role(role).is_empty() {
            let roles = templates.roles();
            self.note = if roles.is_empty() { "No part in this project says what it is for yet: i in the Part tab sets a role".to_string() } else { format!("No part has the role '{role}'. Roles in use: {}", roles.join(", ")) };
            return;
        }
        self.board.seed += 1;
        let mut rng = Rng::new(self.board.seed * 7919);
        let village = scatter(&templates, role, count, (w, h), 2, &mut rng);
        if village.items.is_empty() {
            self.note = format!("No room: a plot {w} x {h} is too small for any {role}");
            return;
        }
        self.checkpoint_in(Mode::Assembly);
        let (ox, oy, oz) = (self.board.cx, self.board.cy, self.board.z);
        let n = village.items.len();
        for mut it in village.items {
            it.at = it.at.offset(ox, oy, oz);
            self.board.asm.items.push(it);
        }
        self.board.sel = self.board.asm.items.len() - 1;
        self.note = format!("Scattered {n} of {count} {role} part(s) over {w} x {h}{} (G again for another)", if errors.is_empty() { String::new() } else { format!("; {} part file(s) could not be read", errors.len()) });
    }

    pub fn draw_board(&mut self, f: &mut Frame, r: Rect) {
        let (vw, vh) = ((r.w - 2).max(1), (r.h - 2).max(1));
        // The board has no edges: the view starts centred on the cursor and follows it, keeping a
        // few cells to see round it.
        let (offx, offy) = {
            let b = &mut self.board;
            let (mut x, mut y) = b.off.unwrap_or((b.cx - vw / 2, b.cy - vh / 2));
            let (mx, my) = (6.min((vw - 1) / 2), 4.min((vh - 1) / 2));
            x = x.min(b.cx - mx).max(b.cx - vw + 1 + mx);
            y = y.min(b.cy - my).max(b.cy - vh + 1 + my);
            b.off = Some((x, y));
            (x, y)
        };
        let (ox, oy) = (r.x + 1, r.y + 1);
        self.view = (ox, oy, vw, vh);
        let b = &self.board;
        let z = b.z;
        let levels = b.asm.bounds().map_or(1, |(lo, hi)| (hi.z - lo.z).max(1));
        f.border(Rect { x: r.x, y: r.y, w: vw + 2, h: vh + 2 }, DIM, BG, &format!(" {} · level {} · {} part(s) ", b.asm.name, z + 1, b.asm.items.len()));
        let ghost = b.pending.as_ref().map(|p| (p.part(), p.current().0));
        for sy in 0..vh {
            for sx in 0..vw {
                let p = Pos::new(offx + sx, offy + sy, z);
                let cell = match b.asm.content_at(p) {
                    Some((i, c)) => {
                        let cell = self.look(c);
                        if i == b.sel && b.pending.is_none() { Cell::new(cell.ch, cell.fg, cell.bg.lerp(GOLD, 0.3)) } else { cell }
                    }
                    None => match (z > 0).then(|| b.asm.content_at(p.down())).flatten() {
                        Some((_, below)) => {
                            let c = self.look(below);
                            Cell::new(c.ch, c.fg.lerp(BG, 0.7), c.bg.lerp(BG, 0.7))
                        }
                        // A dot every 4 cells: the module the starter kit's castle pieces are built on.
                        None => Cell::new(if p.x.rem_euclid(4) == 0 && p.y.rem_euclid(4) == 0 { '·' } else { ' ' }, FAINT, BG),
                    },
                };
                f.set(ox + sx, oy + sy, cell);
            }
        }
        // The sockets: open ones gold, joined ones green.
        for (i, it) in b.asm.items.iter().enumerate() {
            for (k, s) in it.part.sockets.iter().enumerate() {
                let p = it.socket_pos(k);
                if p.z != z || p.x < offx || p.y < offy || p.x >= offx + vw || p.y >= offy + vh {
                    continue;
                }
                let joined = b.asm.partner_of(i, k).is_some();
                f.set(ox + p.x - offx, oy + p.y - offy, Cell::new(['^', '>', 'v', '<', '+', '-'][s.dir.min(5)], Rgb(20, 16, 10), if joined { Rgb(110, 170, 90) } else { GOLD }));
            }
        }
        // The part being placed, over everything: gold, or red where it lands on built cells.
        if let Some((part, at)) = &ghost {
            for y in 0..part.bp.h {
                for x in 0..part.bp.w {
                    let p = Pos::new(at.x + x, at.y + y, z);
                    let (sx, sy) = (p.x - offx, p.y - offy);
                    if sx < 0 || sy < 0 || sx >= vw || sy >= vh {
                        continue;
                    }
                    let Some(c) = part.content(x, y, z - at.z) else { continue };
                    let hit = b.asm.content_at(p).is_some();
                    let cell = self.look(c);
                    f.set(ox + sx, oy + sy, Cell::new(cell.ch, cell.fg, cell.bg.lerp(if hit { RED } else { Rgb(120, 220, 120) }, 0.45)));
                }
            }
            for s in &part.sockets {
                let p = Pos::new(at.x + s.x, at.y + s.y, at.z + s.z);
                let (sx, sy) = (p.x - offx, p.y - offy);
                if p.z == z && sx >= 0 && sy >= 0 && sx < vw && sy < vh {
                    f.set(ox + sx, oy + sy, Cell::new(['^', '>', 'v', '<', '+', '-'][s.dir.min(5)], Rgb(20, 16, 10), Rgb(150, 230, 150)));
                }
            }
        }
        let (cx, cy) = (b.cx - offx, b.cy - offy);
        if cx >= 0 && cy >= 0 && cx < vw && cy < vh {
            let cur = f.get(ox + cx, oy + cy);
            f.set(ox + cx, oy + cy, Cell::new(if cur.ch == ' ' { '+' } else { cur.ch }, BG, INK));
        }

        // The panel.
        let mut y = r.y;
        let open = b.asm.open_sockets().len();
        self.panel_text(f, &mut y, &format!("Cursor {},{}  level {} of {}", b.cx, b.cy, z + 1, levels.max(z + 1)), INK);
        self.panel_text(f, &mut y, &format!("{} part(s), {} open socket(s)", b.asm.items.len(), open), DIM);
        let problems = b.asm.problems();
        for line in problems.iter().take(2) {
            self.panel_text(f, &mut y, line, RED);
        }
        y += 1;
        if let Some(p) = &b.pending {
            self.panel_text(f, &mut y, &format!("Placing {}", p.name), GOLD);
            let (at, rot, flip) = p.current();
            match p.pick.and_then(|i| p.snaps.get(i).map(|s| (i, s))) {
                Some((i, s)) => {
                    let host = &b.asm.items[s.item];
                    self.panel_text(f, &mut y, &format!("Snap {} of {}{}", i + 1, p.snaps.len(), if s.overlap > 0 { " (overlaps)" } else { "" }), if s.overlap > 0 { RED } else { INK });
                    self.panel_text(f, &mut y, &format!("{} {} socket ({})", host.name, dir_word(host.part.sockets[s.socket].dir), host.part.sockets[s.socket].tag), DIM);
                    self.panel_text(f, &mut y, &format!("meets its {} socket", dir_word(p.src.oriented(s.rot, s.flip).sockets[s.own].dir)), DIM);
                }
                None => self.panel_text(f, &mut y, "By hand (arrows)", INK),
            }
            self.panel_text(f, &mut y, &format!("at {},{},{} turned {}{}", at.x, at.y, at.z, rot, if flip { " mirrored" } else { "" }), DIM);
            y += 1;
            let how = match (p.pick, p.snaps.is_empty()) {
                (Some(_), _) => ["Space: next way to fit", "m: by hand  r turn  f mirror"],
                (None, false) => ["arrows move  r turn  f mirror", "m: back to the sockets"],
                (None, true) => ["arrows move", "r turn  f mirror"],
            };
            for h in how.iter().chain(&["Enter: put down  Esc: cancel"]) {
                self.panel_text(f, &mut y, h, DIM);
            }
            return;
        }
        self.panel_text(f, &mut y, "Parts", GOLD);
        let n = b.asm.items.len();
        let room = ((r.bottom() - y - 11).max(3)) as usize;
        let first = b.sel.saturating_sub(room - 1).min(n.saturating_sub(room));
        if n == 0 {
            self.panel_text(f, &mut y, "none yet: a adds one", DIM);
        }
        for (i, it) in b.asm.items.iter().enumerate().skip(first).take(room) {
            let on = i == b.sel;
            let line = format!("{}{:>2} {} {},{},{}{}", if on { ">" } else { " " }, i + 1, it.name, it.at.x, it.at.y, it.at.z, if it.rot > 0 || it.flip { format!(" r{}{}", it.rot, if it.flip { "m" } else { "" }) } else { String::new() });
            self.panel_text(f, &mut y, &line, if on { INK } else { DIM });
        }
        if let Some(it) = b.selected() {
            y += 1;
            let socks: Vec<String> = (0..it.part.sockets.len())
                .map(|k| format!("{}{}", DIRS[it.part.sockets[k].dir], if b.asm.partner_of(b.sel, k).is_some() { "=" } else { "?" }))
                .collect();
            self.panel_text(f, &mut y, &format!("sockets: {}", if socks.is_empty() { "none".to_string() } else { socks.join(" ") }), DIM);
            self.panel_text(f, &mut y, "(= joined, ? open)", FAINT.lerp(INK, 0.4));
        }
        y += 1;
        for h in ["a add  [ ] pick  m move", "r turn  f mirror  d copy", "s snap again  Del remove", "o open part  B bake  G scatter", "^S save  ^N new  ^O open"] {
            self.panel_text(f, &mut y, h, DIM);
        }
    }
}
