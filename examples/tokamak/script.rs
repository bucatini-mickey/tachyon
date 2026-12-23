//! Key scripts: a line of text that stands for keys and clicks, so the Tokamak can be driven
//! without a terminal (`--snapshot out.html --keys "..."`, and the tests).
//!
//! Words are separated by spaces:
//!   Enter Esc Tab BackTab Space Bksp Del Up Down Left Right PgUp PgDn Home End F1
//!   a single character                     that key
//!   ^s  S-Right  A-x                       with Ctrl, Shift or Alt held
//!   word:text                              types the text, a key for each character (no spaces in it)
//!   click:x,y  rclick:x,y  wheel:up        a click on a screen cell (right button), or the wheel over the view
//!   any of these followed by *n            n times, e.g. Down*4
//! Underscore stands for a space inside `word:` text (`word:stone_block`).

use super::*;

#[derive(Clone, Copy, Debug)]
pub enum Ev {
    Key(KeyEvent),
    Mouse(MouseEvent),
    /// The wheel, over the middle of the view.
    Wheel(bool),
}

fn key_named(name: &str) -> Option<Key> {
    Some(match name {
        "Enter" => Key::Enter,
        "Esc" => Key::Esc,
        "Tab" => Key::Tab,
        "BackTab" => Key::BackTab,
        "Space" => Key::Char(' '),
        "Bksp" => Key::Backspace,
        "Del" => Key::Delete,
        "Up" => Key::Up,
        "Down" => Key::Down,
        "Left" => Key::Left,
        "Right" => Key::Right,
        "PgUp" => Key::PageUp,
        "PgDn" => Key::PageDown,
        "Home" => Key::Home,
        "End" => Key::End,
        "F1" => Key::F(1),
        s if s.chars().count() == 1 => Key::Char(s.chars().next()?),
        _ => return None,
    })
}

fn click(x: &str, right: bool) -> Result<Ev, String> {
    let (a, b) = x.split_once(',').ok_or(format!("a click wants x,y, not {x:?}"))?;
    let num = |s: &str| s.parse::<i32>().map_err(|e| format!("bad click position {s:?}: {e}"));
    let button = if right { MouseButton::Right } else { MouseButton::Left };
    Ok(Ev::Mouse(MouseEvent { kind: MouseKind::Down(button), x: num(a)?, y: num(b)?, ctrl: false, shift: false, alt: false }))
}

/// Reads a script into events, or says which word it did not understand.
pub fn parse(script: &str) -> Result<Vec<Ev>, String> {
    let mut out = Vec::new();
    for word in script.split_whitespace() {
        let (body, times) = match word.rsplit_once('*') {
            Some((b, n)) if !b.is_empty() && n.parse::<u32>().is_ok() => (b, n.parse::<u32>().unwrap_or(1)),
            _ => (word, 1),
        };
        let mut evs = Vec::new();
        if let Some(text) = body.strip_prefix("word:") {
            for c in text.chars() {
                evs.push(Ev::Key(KeyEvent::plain(Key::Char(if c == '_' { ' ' } else { c }))));
            }
        } else if let Some(p) = body.strip_prefix("click:") {
            evs.push(click(p, false)?);
        } else if let Some(p) = body.strip_prefix("rclick:") {
            evs.push(click(p, true)?);
        } else if let Some(dir) = body.strip_prefix("wheel:") {
            evs.push(Ev::Wheel(match dir {
                "up" => true,
                "down" => false,
                _ => return Err(format!("wheel:up or wheel:down, not {body:?}")),
            }));
        } else {
            let (mut ctrl, mut shift, mut alt) = (false, false, false);
            let mut rest = body;
            loop {
                if let Some(r) = rest.strip_prefix('^').filter(|r| !r.is_empty()) {
                    (ctrl, rest) = (true, r);
                } else if let Some(r) = rest.strip_prefix("S-").filter(|r| !r.is_empty()) {
                    (shift, rest) = (true, r);
                } else if let Some(r) = rest.strip_prefix("A-").filter(|r| !r.is_empty()) {
                    (alt, rest) = (true, r);
                } else {
                    break;
                }
            }
            let key = key_named(rest).ok_or(format!("the script word {word:?} is not a key"))?;
            evs.push(Ev::Key(KeyEvent { key, ctrl, alt, shift, repeat: false }));
        }
        for _ in 0..times {
            out.extend(evs.iter().copied());
        }
    }
    Ok(out)
}

/// What the main loop tells the game while it draws; here the terminal shows glyphs as they are.
fn stats() -> LoopStats {
    LoopStats { display: Display { charset: Charset::Extended, ..Display::default() }, ..LoopStats::default() }
}

impl Tokamak {
    /// Draws one screen of `w` x `h` cells.
    pub fn screen(&mut self, w: u16, h: u16) -> Frame {
        let mut f = Frame::new(w, h);
        self.draw(&mut f, &stats());
        f
    }

    /// Plays a script into the editor, drawing after every event (the mouse needs where things
    /// were drawn, and drawing is also what scrolls the views). Stops at once if the editor quits.
    pub fn run_script(&mut self, script: &str, f: &mut Frame) -> Result<Flow, String> {
        for ev in parse(script)? {
            let flow = match ev {
                Ev::Key(k) => self.on_key(k),
                Ev::Mouse(m) => self.on_mouse(m),
                Ev::Wheel(up) => {
                    let (vx, vy, vw, vh) = self.view;
                    let kind = if up { MouseKind::ScrollUp } else { MouseKind::ScrollDown };
                    self.on_mouse(MouseEvent { kind, x: vx + vw / 2, y: vy + vh / 2, ctrl: false, shift: false, alt: false })
                }
            };
            self.draw(f, &stats());
            if flow == Flow::Quit {
                return Ok(Flow::Quit);
            }
        }
        Ok(Flow::Continue)
    }
}
