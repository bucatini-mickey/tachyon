//! A small form: a few labelled fields on one screen, for things that are several answers at
//! once (what a part is for, a new size) rather than one typed line.
//!
//! Up and Down (or Tab) move between fields; type to change a text or number field (Backspace
//! deletes, Ctrl+U clears it); Space or Left and Right flip a yes/no; Enter applies, Esc leaves.

use super::*;
use tachyon::geom::Pos;
use tachyon::library::MAX_WEIGHT;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FormFor {
    PartInfo,
    Resize,
    ArtSize,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Text,
    /// Whole numbers; a minus sign is allowed where `signed`.
    Number { signed: bool },
    Toggle,
}

#[derive(Clone, Debug)]
pub struct Field {
    pub label: &'static str,
    pub value: String,
    pub kind: Kind,
    pub hint: &'static str,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Done {
    Open,
    Accept,
    Cancel,
}

#[derive(Clone, Debug)]
pub struct Form {
    pub what: FormFor,
    pub title: String,
    pub fields: Vec<Field>,
    pub sel: usize,
    pub note: String,
}

fn field(label: &'static str, value: impl ToString, kind: Kind, hint: &'static str) -> Field {
    Field { label, value: value.to_string(), kind, hint }
}

impl Form {
    /// What a part is for, so a generator can choose it.
    pub fn part_info(p: &Part) -> Form {
        let m = &p.meta;
        Form {
            what: FormFor::PartInfo,
            title: format!("What {} is for", p.bp.name),
            fields: vec![
                field("Role", &m.role, Kind::Text, "one word: house, tower, wall, gate, ship..."),
                field("Tags", m.tags.join(" "), Kind::Text, "words to filter on, spaces between: small stone poor"),
                field("Weight", m.weight, Kind::Number { signed: false }, "how often it is picked among its role (0 never, 1 usual)"),
                field("Fixed", if m.fixed { "yes" } else { "no" }, Kind::Toggle, "yes: never turned or mirrored when placed"),
            ],
            sel: 0,
            note: String::new(),
        }
    }

    /// A new size, and where what is built goes in the new box.
    pub fn resize(p: &Part) -> Form {
        let n = Kind::Number { signed: false };
        let s = Kind::Number { signed: true };
        Form {
            what: FormFor::Resize,
            title: format!("Size of {}", p.bp.name),
            fields: vec![
                field("Width", p.bp.w, n, "cells across"),
                field("Height", p.bp.h, n, "cells down"),
                field("Levels", p.bp.d, n, "floors"),
                field("Shift x", 0, s, "move what is built right (or left, with a minus)"),
                field("Shift y", 0, s, "move what is built down (or up)"),
                field("Shift level", 0, s, "move what is built up (add floors below with 1)"),
            ],
            sel: 0,
            note: String::new(),
        }
    }

    /// A new size for art, and where the picture goes in it.
    pub fn art_size(a: &Art) -> Form {
        let n = Kind::Number { signed: false };
        let s = Kind::Number { signed: true };
        Form {
            what: FormFor::ArtSize,
            title: format!("Size of {}", a.name),
            fields: vec![
                field("Width", a.w, n, "cells across (up to 300)"),
                field("Height", a.h, n, "cells down (up to 200)"),
                field("Shift x", 0, s, "move the picture right (or left, with a minus)"),
                field("Shift y", 0, s, "move the picture down (or up)"),
            ],
            sel: 0,
            note: String::new(),
        }
    }

    pub fn text(&self, i: usize) -> &str {
        self.fields.get(i).map_or("", |f| f.value.trim())
    }

    pub fn number(&self, i: usize) -> Option<i32> {
        self.text(i).parse().ok()
    }

    pub fn on(&self, i: usize) -> bool {
        self.text(i) == "yes"
    }

    pub fn key(&mut self, k: KeyEvent) -> Done {
        let n = self.fields.len().max(1);
        let kind = self.fields.get(self.sel).map(|f| f.kind);
        match k.key {
            Key::Esc => return Done::Cancel,
            Key::Enter => return Done::Accept,
            Key::Down | Key::Tab => self.sel = (self.sel + 1) % n,
            Key::Up | Key::BackTab => self.sel = (self.sel + n - 1) % n,
            Key::Left | Key::Right | Key::Char(' ') if kind == Some(Kind::Toggle) => {
                let f = &mut self.fields[self.sel];
                f.value = if f.value == "yes" { "no".into() } else { "yes".into() };
            }
            Key::Backspace => {
                if let Some(f) = self.fields.get_mut(self.sel) {
                    f.value.pop();
                }
            }
            Key::Char('u') if k.ctrl => {
                if let Some(f) = self.fields.get_mut(self.sel) {
                    f.value.clear();
                }
            }
            Key::Char(c) if !k.ctrl && !k.alt => {
                if let Some(f) = self.fields.get_mut(self.sel) {
                    match f.kind {
                        Kind::Text => f.value.push(c),
                        Kind::Number { signed } => {
                            if c.is_ascii_digit() || (signed && c == '-' && f.value.is_empty()) {
                                f.value.push(c);
                            }
                        }
                        Kind::Toggle => {
                            if c == 'y' || c == 'n' {
                                f.value = if c == 'y' { "yes".into() } else { "no".into() };
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        self.note.clear();
        Done::Open
    }
}

impl Tokamak {
    pub fn open_part_info(&mut self) {
        self.form = Some(Form::part_info(&self.part));
    }

    pub fn open_resize(&mut self) {
        self.form = Some(Form::resize(&self.part));
    }

    /// The form was accepted: check what was typed and apply it. On a bad answer the form stays
    /// open with a note, and nothing changes.
    pub fn apply_form(&mut self, f: Form) {
        let fail = |this: &mut Tokamak, mut f: Form, note: String| {
            f.note = note;
            this.form = Some(f);
        };
        match f.what {
            FormFor::PartInfo => {
                let role = f.text(0).to_string();
                if !role.is_empty() {
                    if let Err(note) = check_tag(&role) {
                        return fail(self, f, note);
                    }
                }
                let tags: Vec<String> = f.text(1).split_whitespace().map(String::from).collect();
                if let Some(note) = tags.iter().find_map(|t| check_tag(t).err()) {
                    return fail(self, f, note);
                }
                let weight = match f.number(2) {
                    Some(w) if (0..=MAX_WEIGHT as i32).contains(&w) => w as u32,
                    _ => return fail(self, f, format!("Weight is a whole number from 0 to {MAX_WEIGHT}")),
                };
                let meta = Meta { role, tags, weight, fixed: f.on(3) };
                if meta == self.part.meta {
                    self.note = "Nothing changed".into();
                    return;
                }
                self.checkpoint_in(Mode::Part);
                self.part.meta = meta;
                let m = &self.part.meta;
                self.note = format!(
                    "{}: {}{}",
                    self.part.bp.name,
                    if m.role.is_empty() { "no role yet (a generator cannot pick it)".to_string() } else { format!("a {}", m.role) },
                    if m.weight == 0 { ", never picked (weight 0)" } else { "" }
                );
            }
            FormFor::Resize => {
                let get = |i: usize| f.number(i);
                let (Some(w), Some(h), Some(d)) = (get(0), get(1), get(2)) else {
                    return fail(self, f, "Width, height and levels are whole numbers".into());
                };
                let shift = Pos::new(get(3).unwrap_or(0), get(4).unwrap_or(0), get(5).unwrap_or(0));
                if (w, h, d) == (self.part.bp.w, self.part.bp.h, self.part.bp.d) && shift == Pos::default() {
                    self.note = "Same size: nothing changed".into();
                    return;
                }
                match self.part.resized(w, h, d, shift) {
                    Err(note) => fail(self, f, note),
                    Ok((part, lost)) => {
                        self.checkpoint_in(Mode::Part);
                        self.part = part;
                        self.cx = self.cx.min(w - 1);
                        self.cy = self.cy.min(h - 1);
                        self.z = self.z.min(d - 1);
                        self.anchor = None;
                        self.world.touch();
                        self.note = if lost.cells + lost.sockets == 0 {
                            format!("Now {w} x {h} x {d}")
                        } else {
                            format!("Now {w} x {h} x {d}; {} cell(s) and {} socket(s) fell outside and were dropped (Ctrl+Z brings them back)", lost.cells, lost.sockets)
                        };
                    }
                }
            }
            FormFor::ArtSize => {
                let (Some(w), Some(h)) = (f.number(0), f.number(1)) else {
                    return fail(self, f, "Width and height are whole numbers".into());
                };
                if !(1..=300).contains(&w) || !(1..=200).contains(&h) {
                    return fail(self, f, "Art is 1 to 300 wide and 1 to 200 high".into());
                }
                let (dx, dy) = (f.number(2).unwrap_or(0), f.number(3).unwrap_or(0));
                if (w, h) == (self.art.w, self.art.h) && (dx, dy) == (0, 0) {
                    self.note = "Same size: nothing changed".into();
                    return;
                }
                let mut art = Art::new(&self.art.name, w, h);
                let mut lost = 0;
                for y in 0..self.art.h {
                    for x in 0..self.art.w {
                        let c = self.art.cells[(y * self.art.w + x) as usize];
                        if art.inside(x + dx, y + dy) {
                            art.cells[((y + dy) * w + x + dx) as usize] = c;
                        } else if c.ch != ' ' || c.bg != PALETTE[0] {
                            lost += 1;
                        }
                    }
                }
                self.checkpoint_in(Mode::Art);
                self.art = art;
                (self.ax, self.ay) = (self.ax.min(w - 1), self.ay.min(h - 1));
                self.anchor = None;
                self.note = if lost == 0 { format!("Now {w} x {h}") } else { format!("Now {w} x {h}; {lost} painted cell(s) fell outside (Ctrl+Z brings them back)") };
            }
        }
    }

    pub fn draw_form(&mut self, f: &mut Frame) {
        let Some(form) = self.form.take() else { return };
        let (fw, fh) = (f.width(), f.height());
        self.hits.clear();
        let w = (fw - 2).min(72);
        let h = (form.fields.len() as i32 * 2 + 5).min(fh - 2);
        if w < 30 || h < 7 {
            f.text_clip(1, fh / 2, fw - 2, "Window too small for this form: enlarge it, or Esc", GOLD, BG);
            self.form = Some(form);
            return;
        }
        let b = Rect { x: (fw - w) / 2, y: ((fh - h) / 2).max(0), w, h };
        f.fill(b, Cell::new(' ', INK, BG));
        f.border(b, GOLD, BG, &format!(" {} ", form.title));
        let mut y = b.y + 1;
        for (i, fld) in form.fields.iter().enumerate() {
            if y + 1 >= b.bottom() - 2 {
                break;
            }
            let on = i == form.sel;
            let text = if fld.kind == Kind::Toggle {
                format!(" {:<12} < {} >", fld.label, fld.value)
            } else {
                format!(" {:<12} {}{}", fld.label, fld.value, if on { "_" } else { "" })
            };
            f.text_clip(b.x + 2, y, w - 4, &text, if on { BG } else { INK }, if on { GOLD } else { BG });
            self.hits.push((b.x + 2, y, w - 4, Hit::FormField(i)));
            f.text_clip(b.x + 4, y + 1, w - 6, fld.hint, DIM, BG);
            y += 2;
        }
        let foot = b.bottom() - 2;
        let msg = if form.note.is_empty() { "Up Down: field   type: change it   Enter: apply   Esc: leave" } else { form.note.as_str() };
        f.text_clip(b.x + 2, foot, w - 4, msg, if form.note.is_empty() { DIM } else { RED }, BG);
        self.form = Some(form);
    }
}
