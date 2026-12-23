//! The glyphs an author can choose from, in groups, with what each one shows
//! as in pure ASCII.
//!
//! Games draw with any glyph, but the default `Display` folds every glyph to
//! 7-bit ASCII ([`crate::display::ascii`]): box lines become `+ - |`, shades
//! become `: % #`, and a glyph with no fold shows as `?`. A picker (the
//! Tokamak's look dialog) needs to offer glyphs that draw one column wide in
//! common terminal fonts, group them so they can be found, and say what each
//! becomes in ASCII. This is that list: the printable ASCII set, and the
//! Dwarf Fortress / code page 437 pictures and symbols, plus the few other
//! glyphs the engine's own fold knows (`ψ`, `×`).
//!
//! Rust notes for the reader:
//! - A `const` of `&str` slices lives in the program's read-only memory for the
//!   whole run, so `&'static str` (the `'static` lifetime) is the right type for
//!   the names: nothing is copied or freed.
//! - A `match` on a `char` can list several characters with `|` and a range with
//!   `..=`, which is how [`name`] stays short.

use crate::display::ascii;

/// One group of glyphs: a name for its tab, and its glyphs as a string (a
/// `str` is a row of characters, so `chars()` walks the glyphs in order).
#[derive(Clone, Copy, Debug)]
pub struct Group {
    pub name: &'static str,
    pub glyphs: &'static str,
}

impl Group {
    /// The glyphs as a list, for indexing from a cursor.
    pub fn list(&self) -> Vec<char> {
        self.glyphs.chars().collect()
    }
}

/// Every group, in the order the picker shows its tabs.
pub const GROUPS: [Group; 7] = [
    Group { name: "ASCII", glyphs: "!\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~" },
    Group { name: "Faces & suits", glyphs: "☺☻♥♦♣♠•◘○◙♂♀♪♫☼⌂" },
    Group { name: "Arrows", glyphs: "▲►▼◄↑→↓←↔↕↨∟" },
    Group { name: "Lines", glyphs: "─│┌┐└┘├┤┬┴┼═║╔╗╚╝╠╣╦╩╬╒╓╕╖╘╙╛╜╞╟╡╢╤╥╧╨╪╫" },
    Group { name: "Blocks", glyphs: "█▓▒░▀▄▌▐■▬‼" },
    Group { name: "Maths", glyphs: "αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²×ψΨ" },
    Group { name: "Letters", glyphs: "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»¶§" },
];

/// Every glyph in the catalogue, group by group.
pub fn all() -> Vec<char> {
    GROUPS.iter().flat_map(|g| g.glyphs.chars()).collect()
}

/// The index of the first group holding `c`.
pub fn group_of(c: char) -> Option<usize> {
    GROUPS.iter().position(|g| g.glyphs.contains(c))
}

/// Whether the catalogue offers `c`.
pub fn is_listed(c: char) -> bool {
    group_of(c).is_some()
}

/// What `c` shows as in pure ASCII mode (the default `Display`).
pub fn fold(c: char) -> char {
    ascii(c)
}

/// Whether `c` has an ASCII form. A glyph without one shows as `?` in ASCII
/// mode, so a game that wants to look right by default should avoid it (or
/// the engine's fold should learn it).
pub fn has_fold(c: char) -> bool {
    c.is_ascii() || ascii(c) != '?'
}

/// A short name for a glyph, if it has its own.
pub fn name(c: char) -> Option<&'static str> {
    Some(match c {
        // Pictures and suits.
        '☺' => "smiley",
        '☻' => "dark smiley",
        '♥' => "heart",
        '♦' => "diamond",
        '♣' => "club",
        '♠' => "spade",
        '•' => "bullet",
        '◘' => "inverse bullet",
        '○' => "circle",
        '◙' => "inverse circle",
        '♂' => "male",
        '♀' => "female",
        '♪' => "note",
        '♫' => "notes",
        '☼' => "sun",
        '⌂' => "house",
        // Arrows.
        '▲' => "up triangle",
        '►' => "right triangle",
        '▼' => "down triangle",
        '◄' => "left triangle",
        '↑' => "up arrow",
        '→' => "right arrow",
        '↓' => "down arrow",
        '←' => "left arrow",
        '↔' => "left-right arrow",
        '↕' => "up-down arrow",
        '↨' => "up-down arrow with base",
        '∟' => "right angle",
        // Lines.
        '─' => "line across",
        '│' => "line down",
        '┌' => "corner top left",
        '┐' => "corner top right",
        '└' => "corner bottom left",
        '┘' => "corner bottom right",
        '├' => "tee right",
        '┤' => "tee left",
        '┬' => "tee down",
        '┴' => "tee up",
        '┼' => "cross",
        '═' => "double across",
        '║' => "double down",
        '╔' => "double corner top left",
        '╗' => "double corner top right",
        '╚' => "double corner bottom left",
        '╝' => "double corner bottom right",
        '╠' => "double tee right",
        '╣' => "double tee left",
        '╦' => "double tee down",
        '╩' => "double tee up",
        '╬' => "double cross",
        // Blocks.
        '█' => "full block",
        '▓' => "dark shade",
        '▒' => "medium shade",
        '░' => "light shade",
        '▀' => "upper half",
        '▄' => "lower half",
        '▌' => "left half",
        '▐' => "right half",
        '■' => "square",
        '▬' => "bar",
        '‼' => "double bang",
        // Maths and Greek.
        'α' => "alpha",
        'ß' => "sharp s",
        'Γ' => "gamma",
        'π' => "pi",
        'Σ' => "sigma",
        'σ' => "small sigma",
        'µ' => "mu",
        'τ' => "tau",
        'Φ' => "phi",
        'Θ' => "theta",
        'Ω' => "omega",
        'δ' => "delta",
        '∞' => "infinity",
        'φ' => "small phi",
        'ε' => "epsilon",
        '∩' => "arch",
        '≡' => "triple bar",
        '±' => "plus minus",
        '≥' => "at least",
        '≤' => "at most",
        '⌠' => "integral top",
        '⌡' => "integral bottom",
        '÷' => "divide",
        '≈' => "waves",
        '°' => "degree",
        '∙' => "small dot",
        '·' => "middle dot",
        '√' => "root",
        'ⁿ' => "power n",
        '²' => "squared",
        '×' => "times",
        'ψ' => "psi",
        'Ψ' => "capital psi",
        // Letters and signs.
        '¢' => "cent",
        '£' => "pound",
        '¥' => "yen",
        '₧' => "peseta",
        'ƒ' => "florin",
        '¿' => "inverted question",
        '¡' => "inverted bang",
        '⌐' => "reversed not",
        '¬' => "not",
        '½' => "half",
        '¼' => "quarter",
        '«' => "left guillemet",
        '»' => "right guillemet",
        '¶' => "paragraph",
        '§' => "section",
        'ª' => "feminine ordinal",
        'º' => "masculine ordinal",
        // ASCII signs (letters and digits are named by `describe`).
        '!' => "bang",
        '"' => "double quote",
        '#' => "hash",
        '$' => "dollar",
        '%' => "percent",
        '&' => "ampersand",
        '\'' => "apostrophe",
        '(' => "open paren",
        ')' => "close paren",
        '*' => "star",
        '+' => "plus",
        ',' => "comma",
        '-' => "hyphen",
        '.' => "full stop",
        '/' => "slash",
        ':' => "colon",
        ';' => "semicolon",
        '<' => "less than",
        '=' => "equals",
        '>' => "greater than",
        '?' => "question mark",
        '@' => "at",
        '[' => "open bracket",
        '\\' => "backslash",
        ']' => "close bracket",
        '^' => "caret",
        '_' => "underscore",
        '`' => "backtick",
        '{' => "open brace",
        '|' => "bar",
        '}' => "close brace",
        '~' => "tilde",
        _ => return None,
    })
}

/// Words for a glyph, always: its own name, or what kind of glyph it is.
pub fn describe(c: char) -> String {
    if let Some(n) = name(c) {
        return n.to_string();
    }
    match c {
        'A'..='Z' => format!("capital {c}"),
        'a'..='z' => format!("letter {c}"),
        '0'..='9' => format!("digit {c}"),
        '╒'..='╬' => "mixed box line".into(),
        c if c.is_alphabetic() => "accented letter".into(),
        _ => "glyph".into(),
    }
}

/// Other words for a glyph: what an author is likely to be looking for when they reach for it
/// (`tree` finds the club, `water` the waves). Plain English, nothing about any one game.
pub fn aliases(c: char) -> &'static str {
    match c {
        '☺' => "person face man npc player",
        '☻' => "person face enemy",
        '♥' => "love life health",
        '♦' => "gem jewel",
        '♣' => "tree bush clover forest",
        '♠' => "tree plant",
        '•' => "item pebble dot",
        '○' => "ring hole well",
        '♂' => "man",
        '♀' => "woman",
        '♪' | '♫' => "music bell song",
        '☼' => "light lamp fire star",
        '⌂' => "home hut building",
        '▲' => "mountain hill roof fire north",
        '▼' => "south",
        '►' => "east",
        '◄' => "west",
        '█' => "wall solid stone",
        '▓' => "rock dense wall",
        '▒' => "soil earth rubble",
        '░' => "sand dust smoke fog",
        '■' => "box crate block chest",
        '≈' => "water sea river liquid",
        '~' => "water wave",
        '"' => "grass plant reeds",
        ',' => "grass ground floor",
        '.' => "floor ground",
        '#' => "wall fence grate",
        '&' => "tree rope knot",
        '*' => "snow spark sparkle",
        '^' => "hill mountain spike trap fire ramp",
        '∩' => "door gate cave",
        '+' => "door grave",
        '|' => "pole mast post",
        '=' => "bridge plank chest",
        '≡' => "shelf ladder stairs books",
        'π' => "table",
        '╥' => "chair",
        'Θ' => "bed wheel shield",
        'Ω' => "brazier bell",
        'ö' => "barrel cask",
        '¡' => "torch candle",
        '╤' => "altar",
        '═' => "bench pew beam rail",
        '▬' => "coffin log ingot",
        'Ä' => "statue",
        'ψ' => "reeds marsh trident",
        '¶' => "sign",
        '§' => "snake worm",
        '$' => "gold coin money",
        '¢' | '£' | '¥' | '₧' => "money coin",
        '!' => "torch warning potion",
        '<' | '>' => "stairs",
        '@' => "person player hero",
        '∙' | '·' => "floor ground speck",
        '÷' => "bridge",
        _ => "",
    }
}

/// The glyphs with every word of `query` in their name, or failing that in their name and
/// [`aliases`] (case ignored): the named ones first, in catalogue order; then those found by their
/// other words, pictures before the ASCII signs (`tree` gives the club before the ampersand).
/// An empty query finds nothing.
pub fn find(query: &str) -> Vec<char> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let has = |text: String| words.iter().all(|w| text.contains(w.as_str()));
    let mut out: Vec<char> = all().into_iter().filter(|&c| has(describe(c).to_lowercase())).collect();
    let mut more: Vec<char> = all().into_iter().filter(|&c| !out.contains(&c) && has(format!("{} {}", describe(c).to_lowercase(), aliases(c)))).collect();
    more.sort_by_key(|c| c.is_ascii()); // stable: catalogue order within each
    out.extend(more);
    out
}

/// `U+2665` style text for a glyph.
pub fn code(c: char) -> String {
    format!("U+{:04X}", c as u32)
}

/// A glyph from typed hex digits (`2665`, `u+2665`, `0x2665`), if they make a printable one.
/// Rust note: `u32::from_str_radix(text, 16)` reads base 16; `char::from_u32` returns `None`
/// for numbers that are not real characters, so a typo cannot make a bad `char`.
pub fn from_code(text: &str) -> Option<char> {
    let t = text.trim().to_ascii_lowercase();
    let t = t.trim_start_matches("u+").trim_start_matches("0x");
    let c = char::from_u32(u32::from_str_radix(t, 16).ok()?)?;
    (!c.is_control() && !c.is_whitespace()).then_some(c)
}
