//! The look dialog: how a material, a thing or the art brush looks, chosen in one place.
//!
//! Glyph: every glyph the engine offers ([`tachyon::glyphs`]) in tabs, picked with the arrows or
//! the mouse, or by typing a character, or by its code, or searched by name (Ctrl+F: "tree",
//! "water", "heart"). For each one the dialog says what it becomes in pure ASCII mode, and marks
//! the ones that become `?`.
//! Floor glyph (materials): the glyph a floor of this material shows.
//! Ink and paper: the engine's 16 inks, so the colour shows exactly in the default scheme;
//! `r g b` nudge a colour off the swatches, and the dialog says which ink it snaps to.
//! Below, the result drawn twice: as chosen, and as the default scheme will show it.
//!
//! The dialog edits a copy; Enter applies it (one undo step), Esc throws it away.

use super::*;
use tachyon::glyphs;
use tachyon::palette as inks;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Focus {
    Glyph,
    Floor,
    Ink,
    Paper,
}

/// What the dialog is changing.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum LookFor {
    /// The library entry at this index.
    Entry(usize),
    /// The art brush.
    Brush,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Done {
    Open,
    Accept,
    Cancel,
}

/// Swatches in a row of the ink and paper grids.
const PER_ROW: i32 = 8;

/// The search over the glyph names, while it is open.
#[derive(Clone, Debug, Default)]
pub struct Search {
    pub query: String,
    pub sel: usize,
    /// The first result shown.
    pub off: usize,
}

/// The glyphs a search finds: the character typed (or the code, `2665`), then those whose names
/// or other words match. Nothing typed lists them all.
pub fn results(query: &str) -> Vec<char> {
    let q = query.trim();
    if q.is_empty() {
        return glyphs::all();
    }
    let mut out: Vec<char> = Vec::new();
    if q.chars().count() == 1 {
        out.extend(q.chars());
    } else if q.len() >= 4 && q.chars().any(|c| c.is_ascii_digit()) {
        out.extend(glyphs::from_code(q));
    }
    for c in glyphs::find(q) {
        if !out.contains(&c) {
            out.push(c);
        }
    }
    out
}

#[derive(Clone, Debug)]
pub struct Look {
    pub what: LookFor,
    pub title: String,
    /// A thing or the art brush: one glyph, no floor glyph.
    pub thing: bool,
    pub glyph: char,
    pub floor: char,
    pub ink: Rgb,
    pub paper: Rgb,
    pub focus: Focus,
    pub group: usize,
    /// The colours ink and paper are chosen from.
    pub swatches: Vec<Rgb>,
    /// Whether `r g b` may move a colour off the swatches.
    pub fine: bool,
    /// Hex digits being typed after Ctrl+U.
    pub code: Option<String>,
    pub search: Option<Search>,
    /// Glyphs per row of the grid, as last drawn.
    pub cols: usize,
    /// First grid row shown.
    pub row0: usize,
    pub note: String,
}

fn closest(swatches: &[Rgb], c: Rgb) -> usize {
    let d = |p: &Rgb| (p.0 as i32 - c.0 as i32).pow(2) + (p.1 as i32 - c.1 as i32).pow(2) + (p.2 as i32 - c.2 as i32).pow(2);
    (0..swatches.len()).min_by_key(|&i| d(&swatches[i])).unwrap_or(0)
}

impl Look {
    pub fn for_entry(i: usize, e: &Entry, floor_first: bool) -> Look {
        let mut l = Look {
            what: LookFor::Entry(i),
            title: format!("{} ({})", e.name, if e.kind { "thing" } else { "material" }),
            thing: e.kind,
            glyph: e.glyph,
            floor: e.floor,
            ink: e.fg,
            paper: e.bg,
            focus: if floor_first && !e.kind { Focus::Floor } else { Focus::Glyph },
            group: 0,
            swatches: inks::PALETTE.to_vec(),
            fine: true,
            code: None,
            search: None,
            cols: 16,
            row0: 0,
            note: String::new(),
        };
        l.locate();
        l
    }

    /// The art brush: a glyph and an ink and a paper from the art palette.
    pub fn for_brush(glyph: char, ink: Rgb, paper: Rgb) -> Look {
        let mut l = Look {
            what: LookFor::Brush,
            title: "art brush".into(),
            thing: true,
            glyph,
            floor: '.',
            ink,
            paper,
            focus: Focus::Glyph,
            group: 0,
            swatches: PALETTE.to_vec(),
            fine: false,
            code: None,
            search: None,
            cols: 16,
            row0: 0,
            note: String::new(),
        };
        l.locate();
        l
    }

    /// The glyph the focus is on.
    pub fn current(&self) -> char {
        if self.focus == Focus::Floor { self.floor } else { self.glyph }
    }

    /// Puts the tab on the group holding the focused glyph (if the catalogue has it).
    fn locate(&mut self) {
        if let Some(g) = glyphs::group_of(self.current()) {
            self.group = g;
        }
    }

    fn list(&self) -> Vec<char> {
        glyphs::GROUPS[self.group].list()
    }

    /// The focus order: the glyph, the floor glyph if there is one, ink, paper.
    fn order(&self) -> Vec<Focus> {
        if self.thing { vec![Focus::Glyph, Focus::Ink, Focus::Paper] } else { vec![Focus::Glyph, Focus::Floor, Focus::Ink, Focus::Paper] }
    }

    pub fn set_focus(&mut self, f: Focus) {
        if self.order().contains(&f) {
            self.focus = f;
            self.locate();
        }
    }

    /// Sets the focused glyph, unless it would not read back from a library file.
    pub fn set_glyph(&mut self, c: char) -> bool {
        match check_glyph(c, self.focus == Focus::Floor) {
            Err(note) => {
                self.note = note;
                false
            }
            Ok(()) => {
                if self.focus == Focus::Floor { self.floor = c } else { self.glyph = c }
                self.note.clear();
                self.locate();
                true
            }
        }
    }

    /// Shows another group. What is chosen stays chosen until another glyph is picked.
    pub fn set_group(&mut self, g: usize) {
        self.group = g % glyphs::GROUPS.len();
        self.row0 = 0;
    }

    /// A glyph found by searching goes to the glyph (or floor glyph) in focus.
    fn take_glyph(&mut self, c: char) {
        if !matches!(self.focus, Focus::Glyph | Focus::Floor) {
            self.focus = Focus::Glyph;
        }
        self.set_glyph(c);
    }

    /// The mouse wheel: through the results while searching, through the groups otherwise.
    pub fn scroll(&mut self, up: i32) {
        match &mut self.search {
            Some(s) => {
                let n = results(&s.query).len();
                s.sel = if up > 0 { s.sel.saturating_sub(3) } else { (s.sel + 3).min(n.saturating_sub(1)) };
            }
            None => self.set_group((self.group as i32 - up).rem_euclid(glyphs::GROUPS.len() as i32) as usize),
        }
    }

    fn colour_mut(&mut self) -> &mut Rgb {
        if self.focus == Focus::Paper { &mut self.paper } else { &mut self.ink }
    }

    pub fn set_swatch(&mut self, which: Focus, i: usize) {
        if let Some(&c) = self.swatches.get(i) {
            self.focus = which;
            *self.colour_mut() = c;
        }
    }

    /// One step: in the glyph grid by cell and row, in the swatches by swatch and row.
    fn step(&mut self, dx: i32, dy: i32) {
        match self.focus {
            Focus::Glyph | Focus::Floor => {
                let list = self.list();
                let at = list.iter().position(|&c| c == self.current());
                let cols = self.cols.max(1) as i32;
                let next = match at {
                    Some(p) => (p as i32 + dx + dy * cols).clamp(0, list.len() as i32 - 1),
                    None => 0,
                };
                let keep = self.group;
                self.set_glyph(list[next as usize]);
                self.group = keep;
            }
            Focus::Ink | Focus::Paper => {
                let cur = if self.focus == Focus::Ink { self.ink } else { self.paper };
                let at = closest(&self.swatches, cur) as i32;
                let next = (at + dx + dy * PER_ROW).clamp(0, self.swatches.len() as i32 - 1);
                let which = self.focus;
                self.set_swatch(which, next as usize);
            }
        }
    }

    /// A channel of ink or paper moved by 8 (when `fine`).
    fn nudge(&mut self, channel: usize, up: bool) {
        if !self.fine {
            return;
        }
        let c = self.colour_mut();
        let v = |x: u8| if up { x.saturating_add(8) } else { x.saturating_sub(8) };
        match channel {
            0 => c.0 = v(c.0),
            1 => c.1 = v(c.1),
            _ => c.2 = v(c.2),
        }
    }

    fn search_key(&mut self, k: KeyEvent) {
        let Some(s) = self.search.as_mut() else { return };
        let found = results(&s.query);
        let last = found.len().saturating_sub(1);
        match k.key {
            Key::Esc => self.search = None,
            Key::Enter => {
                let pick = found.get(s.sel).copied();
                self.search = None;
                if let Some(c) = pick {
                    self.take_glyph(c);
                }
            }
            Key::Up => s.sel = s.sel.saturating_sub(1),
            Key::Down => s.sel = (s.sel + 1).min(last),
            Key::PageUp => s.sel = s.sel.saturating_sub(10),
            Key::PageDown => s.sel = (s.sel + 10).min(last),
            Key::Backspace => {
                s.query.pop();
                s.sel = 0;
            }
            Key::Char('u') if k.ctrl => (s.query, s.sel) = (String::new(), 0),
            Key::Char(c) if !k.ctrl && !k.alt => {
                s.query.push(c);
                s.sel = 0;
            }
            _ => {}
        }
    }

    pub fn key(&mut self, k: KeyEvent) -> Done {
        if self.search.is_some() {
            self.search_key(k);
            return Done::Open;
        }
        if let Some(code) = self.code.as_mut() {
            match k.key {
                Key::Enter => {
                    let text = self.code.take().unwrap_or_default();
                    match glyphs::from_code(&text) {
                        Some(c) if matches!(self.focus, Focus::Glyph | Focus::Floor) => {
                            self.set_glyph(c);
                        }
                        Some(_) => {}
                        None => self.note = format!("{text:?} is not the code of a glyph (try 2665)"),
                    }
                }
                Key::Esc => self.code = None,
                Key::Backspace => {
                    code.pop();
                }
                Key::Char(c) if !k.ctrl && (c.is_ascii_hexdigit() || c == '+' || c == 'x' || c == 'u' || c == 'U') && code.len() < 8 => code.push(c),
                _ => {}
            }
            return Done::Open;
        }
        let glyph_focus = matches!(self.focus, Focus::Glyph | Focus::Floor);
        match k.key {
            Key::Esc => return Done::Cancel,
            Key::Enter => return Done::Accept,
            Key::Tab | Key::BackTab => {
                let order = self.order();
                let at = order.iter().position(|f| *f == self.focus).unwrap_or(0);
                let back = k.key == Key::BackTab || k.shift;
                let next = if back { (at + order.len() - 1) % order.len() } else { (at + 1) % order.len() };
                self.set_focus(order[next]);
            }
            Key::Left => self.step(-1, 0),
            Key::Right => self.step(1, 0),
            Key::Up => self.step(0, -1),
            Key::Down => self.step(0, 1),
            Key::Home if glyph_focus => {
                let first = self.list()[0];
                let keep = self.group;
                self.set_glyph(first);
                self.group = keep;
            }
            Key::End if glyph_focus => {
                let last = *self.list().last().unwrap_or(&'#');
                let keep = self.group;
                self.set_glyph(last);
                self.group = keep;
            }
            Key::PageUp => self.set_group(self.group + glyphs::GROUPS.len() - 1),
            Key::PageDown => self.set_group(self.group + 1),
            Key::Char('u') if k.ctrl => self.code = Some(String::new()),
            Key::Char('f') if k.ctrl => {
                self.search = Some(Search::default());
                self.note.clear();
            }
            Key::Char(c) if !k.ctrl && !k.alt => {
                if glyph_focus {
                    self.set_glyph(c);
                } else {
                    match c {
                        'r' => self.nudge(0, false),
                        'R' => self.nudge(0, true),
                        'g' => self.nudge(1, false),
                        'G' => self.nudge(1, true),
                        'b' => self.nudge(2, false),
                        'B' => self.nudge(2, true),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        Done::Open
    }

    /// What the current glyph is called, and what it shows as in ASCII mode.
    pub fn describe(c: char) -> String {
        let fold = glyphs::fold(c);
        let ascii = if glyphs::has_fold(c) { format!("ASCII mode shows {fold}") } else { "no ASCII form: ASCII mode shows ?".to_string() };
        format!("{c}  {}  {}  ·  {ascii}", glyphs::code(c), glyphs::describe(c))
    }
}

/// The ink a colour snaps to in the default scheme, as a short phrase.
fn ink_words(c: Rgb, swatches: &[Rgb]) -> String {
    let exact = swatches.contains(&c);
    let name = inks::name(c);
    if exact && swatches.len() == 16 && swatches == &inks::PALETTE[..] {
        format!("{name}  {} {} {}", c.0, c.1, c.2)
    } else {
        format!("{} {} {}  ·  default scheme shows {name}", c.0, c.1, c.2)
    }
}

impl Tokamak {
    /// Opens the look dialog on a library entry (`floor_first` puts the focus on its floor glyph).
    pub fn open_look(&mut self, i: usize, floor_first: bool) {
        if let Some(e) = self.lib.get(i) {
            self.look = Some(Look::for_entry(i, e, floor_first));
        }
    }

    /// The dialog was accepted: apply what it holds to the thing it was for (one undo step).
    pub fn apply_look(&mut self, l: Look) {
        match l.what {
            LookFor::Entry(i) => {
                let Some(e) = self.lib.get(i) else { return };
                if (e.glyph, e.floor, e.fg, e.bg) == (l.glyph, if l.thing { e.floor } else { l.floor }, l.ink, l.paper) {
                    self.note = "Looks the same: nothing changed".into();
                    return;
                }
                self.checkpoint_in(Mode::Library);
                let e = &mut self.lib[i];
                e.glyph = l.glyph;
                if !l.thing {
                    e.floor = l.floor;
                }
                e.fg = l.ink;
                e.bg = l.paper;
                let probs = e.problems();
                self.note = if probs.is_empty() { format!("{} looks different now (Ctrl+S saves the library)", e.name) } else { probs[0].clone() };
            }
            LookFor::Brush => {
                self.aglyph = l.glyph;
                self.ink = closest(&PALETTE, l.ink);
                self.paper = closest(&PALETTE, l.paper);
            }
        }
    }

    /// Mouse: a click inside the dialog.
    pub fn look_hit(&mut self, hit: Hit) -> Done {
        let Some(l) = self.look.as_mut() else { return Done::Open };
        match hit {
            Hit::LookGroup(g) => l.set_group(g),
            Hit::LookFocus(f) => l.set_focus(f),
            Hit::LookGlyph(i) => {
                if !matches!(l.focus, Focus::Glyph | Focus::Floor) {
                    l.set_focus(Focus::Glyph);
                }
                if let Some(&c) = l.list().get(i) {
                    l.set_glyph(c);
                }
            }
            Hit::LookInk(i) => l.set_swatch(Focus::Ink, i),
            Hit::LookPaper(i) => l.set_swatch(Focus::Paper, i),
            Hit::SearchHit(i) => {
                if let Some(s) = l.search.take() {
                    if let Some(&c) = results(&s.query).get(i) {
                        l.take_glyph(c);
                    }
                }
            }
            Hit::LookOk => return Done::Accept,
            Hit::LookCancel => return Done::Cancel,
            _ => {}
        }
        Done::Open
    }

    pub fn draw_look(&mut self, f: &mut Frame, ascii_view: bool) {
        let Some(mut l) = self.look.take() else { return };
        let (fw, fh) = (f.width(), f.height());
        self.hits.clear();
        let (w, h) = ((fw - 2).min(74), (fh - 2).min(28));
        if w < 46 || h < 15 {
            let b = Rect { x: 0, y: (fh / 2 - 2).max(0), w: fw, h: 4.min(fh) };
            f.fill(b, Cell::new(' ', INK, BG));
            f.text_clip(1, b.y + 1, fw - 2, "The look dialog needs a bigger window (48 x 17).", GOLD, BG);
            f.text_clip(1, b.y + 2, fw - 2, "Enlarge it, or press Esc.", DIM, BG);
            self.look = Some(l);
            return;
        }
        let b = Rect { x: (fw - w) / 2, y: ((fh - h) / 2).max(0), w, h };
        f.fill(b, Cell::new(' ', INK, BG));
        f.border(b, GOLD, BG, &format!(" Look: {} ", l.title));
        let (x0, iw) = (b.x + 2, w - 4);
        let end = b.bottom() - 1;
        let mut y = b.y + 1;

        if l.search.is_some() {
            self.draw_search(f, &mut l, x0, y, iw, end);
            self.look = Some(l);
            return;
        }

        // The glyph groups, as tabs (on a second line if they do not fit on one).
        let mut x = x0;
        for (g, grp) in glyphs::GROUPS.iter().enumerate() {
            let label = format!(" {} ", grp.name);
            let lw = label.chars().count() as i32;
            if x + lw > x0 + iw {
                (x, y) = (x0, y + 1);
            }
            let on = g == l.group;
            f.text_clip(x, y, lw, &label, if on { BG } else { DIM }, if on { GOLD } else { BG });
            self.hits.push((x, y, lw, Hit::LookGroup(g)));
            x += lw + 1;
        }
        let tab_rows = y - b.y;
        y += 2;

        // The glyph grid: two columns a glyph, scrolled to keep the chosen one in view.
        let list = l.list();
        let cols = ((iw / 2).max(1) as usize).min(32);
        l.cols = cols;
        let rows_total = (list.len() + cols - 1) / cols;
        let rows_shown = (h - 20 - tab_rows).clamp(2, 6) as usize;
        if let Some(at) = list.iter().position(|&c| c == l.current()) {
            let r = at / cols;
            if r < l.row0 {
                l.row0 = r;
            } else if r >= l.row0 + rows_shown {
                l.row0 = r + 1 - rows_shown;
            }
        }
        l.row0 = l.row0.min(rows_total.saturating_sub(rows_shown));
        let flagged = Rgb(214, 140, 96);
        for (i, &c) in list.iter().enumerate().skip(l.row0 * cols).take(rows_shown * cols) {
            let (col, row) = ((i % cols) as i32, (i / cols - l.row0) as i32);
            let on = c == l.current();
            let fg = if on { BG } else if glyphs::has_fold(c) { INK } else { flagged };
            f.set(x0 + col * 2, y + row, Cell::new(c, fg, if on { GOLD } else { BG }));
            self.hits.push((x0 + col * 2, y + row, 2, Hit::LookGlyph(i)));
        }
        if rows_total > rows_shown {
            let msg = format!("rows {}-{} of {}", l.row0 + 1, (l.row0 + rows_shown).min(rows_total), rows_total);
            f.text_clip(x0 + iw - msg.chars().count() as i32, y + rows_shown as i32, msg.chars().count() as i32, &msg, DIM, BG);
        }
        y += rows_shown as i32;
        f.text_clip(x0, y, iw, "orange: no ASCII form (shows as ?)   ^F search", flagged, BG);
        y += 2;

        // Which glyph is being chosen, and what it is.
        let mut x = x0;
        let wall_label = if l.thing { "glyph" } else { "wall glyph" };
        for (focus, label, g) in [(Focus::Glyph, wall_label, l.glyph), (Focus::Floor, "floor glyph", l.floor)] {
            if focus == Focus::Floor && l.thing {
                continue;
            }
            let text = format!(" {label}: {g} ");
            let tw = text.chars().count() as i32;
            let on = l.focus == focus;
            f.text_clip(x, y, tw, &text, if on { BG } else { INK }, if on { GOLD } else { BG });
            self.hits.push((x, y, tw, Hit::LookFocus(focus)));
            x += tw + 2;
        }
        y += 1;
        if let Some(code) = &l.code {
            f.text_clip(x0, y, iw, &format!("Code point in hex (2665 for a heart), Enter, Esc > {code}_"), GOLD, BG);
        } else if matches!(l.focus, Focus::Glyph | Focus::Floor) {
            let c = l.current();
            f.text_clip(x0, y, iw, &Look::describe(c), if glyphs::has_fold(c) { DIM } else { flagged }, BG);
        } else {
            f.text_clip(x0, y, iw, "r g b make the colour darker, R G B lighter (steps of 8)", DIM, BG);
        }
        y += 2;

        // Ink and paper: the swatches, then which ink each snaps to.
        for (focus, label, col) in [(Focus::Ink, "Ink  ", l.ink), (Focus::Paper, "Paper", l.paper)] {
            if y + 1 >= end {
                break;
            }
            let on = l.focus == focus;
            f.text_clip(x0, y, 6, label, if on { GOLD } else { DIM }, BG);
            self.hits.push((x0, y, 6, Hit::LookFocus(focus)));
            let near = closest(&l.swatches, col);
            for (i, s) in l.swatches.iter().enumerate() {
                let sx = x0 + 6 + (i as i32 % 16) * 3;
                let mark = if *s == col { '*' } else if i == near && on { '.' } else { ' ' };
                let lum = s.luma() > 120.0;
                f.text_clip(sx, y, 3, &format!(" {mark} "), if lum { BG } else { INK }, *s);
                self.hits.push((sx, y, 3, if focus == Focus::Ink { Hit::LookInk(i) } else { Hit::LookPaper(i) }));
            }
            f.text_clip(x0 + 6, y + 1, iw - 6, &ink_words(col, &l.swatches), if on { INK } else { DIM }, BG);
            y += 2;
        }

        // The result, drawn as chosen and as the default scheme shows it.
        if y + 6 < end {
            y += 1;
            f.text_clip(x0, y, 26, "As chosen", GOLD, BG);
            f.text_clip(x0 + 28, y, iw - 28, "Pure ASCII, default inks", GOLD, BG);
            y += 1;
            for side in 0..2 {
                let (g, fl, fg, bg) = if side == 0 {
                    (l.glyph, l.floor, l.ink, l.paper)
                } else {
                    (glyphs::fold(l.glyph), glyphs::fold(l.floor), inks::PALETTE[inks::nearest(l.ink)], inks::PALETTE[inks::nearest(l.paper)])
                };
                for sy in 0..3 {
                    for sx in 0..8 {
                        let c = if l.thing {
                            if (sx, sy) == (3, 1) { Cell::new(g, fg, BG) } else { Cell::new('.', FAINT, BG) }
                        } else if sy == 0 || sx == 0 {
                            Cell::new(g, fg, bg)
                        } else {
                            Cell::new(fl, fg.lerp(bg, 0.35), bg)
                        };
                        f.set(x0 + side * 28 + sx, y + sy, c);
                    }
                }
            }
            y += 4;
        }

        // The keys, the buttons, and anything to say.
        let foot = end - 1;
        let tabs = if l.thing { "Tab: glyph, ink, paper" } else { "Tab: wall, floor, ink, paper" };
        let hints = [format!("{tabs}    arrows or click: choose"), "Type a glyph, ^F search by name, ^U by code, PgUp PgDn group".to_string()];
        for (i, hint) in hints.iter().enumerate() {
            let hy = foot - 2 + i as i32;
            if hy >= y {
                f.text_clip(x0, hy, iw, hint, DIM, BG);
            }
        }
        let status = if !l.note.is_empty() {
            l.note.clone()
        } else if ascii_view {
            "Viewing ASCII (Ctrl+G shows glyphs as they are)".to_string()
        } else {
            String::new()
        };
        f.text_clip(x0, foot, iw - 28, &status, if l.note.is_empty() { DIM } else { RED }, BG);
        for (label, hit, fg) in [(" Enter: use ", Hit::LookOk, GOLD), (" Esc: cancel ", Hit::LookCancel, DIM)] {
            let lw = label.chars().count() as i32;
            let bx = if hit == Hit::LookOk { b.right() - 2 - 13 - 1 - 12 } else { b.right() - 2 - 13 };
            f.text_clip(bx, foot, lw, label, if hit == Hit::LookOk { BG } else { fg }, if hit == Hit::LookOk { fg } else { BG });
            self.hits.push((bx, foot, lw, hit));
        }
        self.look = Some(l);
    }

    /// The search, in place of the grid: what is typed, and the glyphs it finds, one to a line.
    fn draw_search(&mut self, f: &mut Frame, l: &mut Look, x0: i32, mut y: i32, iw: i32, end: i32) {
        let Some(s) = l.search.as_mut() else { return };
        let found = results(&s.query);
        f.text_clip(x0, y, iw, &format!("Find a glyph: {}_", s.query), GOLD, BG);
        y += 1;
        f.text_clip(x0, y, iw, "a name or word (tree, water, heart), its code, or the glyph itself", DIM, BG);
        y += 2;
        // Under the results, the chosen one in the colours in use (when there is room for it).
        let preview = end - 8 - y >= 4;
        let room = (end - 3 - y - if preview { 6 } else { 0 }).max(1) as usize;
        s.sel = s.sel.min(found.len().saturating_sub(1));
        s.off = s.off.min(s.sel).max((s.sel + 1).saturating_sub(room));
        if found.is_empty() {
            f.text_clip(x0, y, iw, "Nothing by that name. Try another word, or Esc to go back.", RED, BG);
        }
        for (i, &c) in found.iter().enumerate().skip(s.off).take(room) {
            let on = i == s.sel;
            let ascii = if glyphs::has_fold(c) { format!("ASCII {}", glyphs::fold(c)) } else { "ASCII ? (none)".to_string() };
            let row = format!("     {:<28} {:<8} {ascii}", glyphs::describe(c), glyphs::code(c));
            let (fg, bg) = if on { (BG, GOLD) } else { (INK, BG) };
            f.text_clip(x0, y, iw, &format!("{row:<width$}", width = iw as usize), fg, bg);
            f.set(x0 + 2, y, Cell::new(c, fg, bg));
            self.hits.push((x0, y, iw, Hit::SearchHit(i)));
            y += 1;
        }
        if let (true, Some(&c)) = (preview, found.get(s.sel)) {
            let py = end - 8;
            let floor = l.focus == Focus::Floor;
            f.text_clip(x0, py, iw, if floor { "As the floor, in its colours" } else { "In its colours" }, GOLD, BG);
            for sy in 0..3 {
                for sx in 0..8 {
                    let cell = if l.thing {
                        if (sx, sy) == (3, 1) { Cell::new(c, l.ink, BG) } else { Cell::new('.', FAINT, BG) }
                    } else if sy == 0 || sx == 0 {
                        Cell::new(if floor { l.glyph } else { c }, l.ink, l.paper)
                    } else {
                        Cell::new(if floor { c } else { l.floor }, l.ink.lerp(l.paper, 0.35), l.paper)
                    };
                    f.set(x0 + sx, py + 1 + sy, cell);
                }
            }
        }
        f.text_clip(x0, end - 2, iw, &format!("{} found", found.len()), DIM, BG);
        f.text_clip(x0, end - 1, iw, "Up Down: choose   Enter or click: use it   Esc: back", DIM, BG);
    }
}
