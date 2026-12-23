//! The glyph catalogue the Tokamak's picker offers: grouped, named, and honest about ASCII.

use tachyon::display::ascii;
use tachyon::glyphs::{self, GROUPS};
use tachyon::library::check_glyph;

#[test]
fn no_glyph_is_listed_twice_and_every_one_can_be_saved_in_a_library_file() {
    let all = glyphs::all();
    let mut seen = std::collections::HashSet::new();
    for c in &all {
        assert!(seen.insert(*c), "{c} is listed twice");
        // A glyph must read back from a .tlib line (no space, no control character).
        assert!(check_glyph(*c, false).is_ok(), "{c}");
    }
    assert!(all.len() > 250, "ASCII plus the whole of code page 437's pictures: {}", all.len());
    assert!(GROUPS.iter().all(|g| !g.glyphs.is_empty()));
}

#[test]
fn ascii_is_the_printable_ascii_set_and_the_rest_are_not_ascii() {
    let ascii_group = GROUPS[0].list();
    assert_eq!(ascii_group.len(), 94, "! to ~");
    assert!(ascii_group.iter().all(|c| c.is_ascii_graphic()));
    for g in &GROUPS[1..] {
        assert!(g.glyphs.chars().all(|c| !c.is_ascii()), "{} holds an ASCII glyph", g.name);
    }
}

#[test]
fn the_glyphs_the_editors_use_today_are_all_on_offer() {
    // The atlas editor's furniture and biomes, and the Tokamak's seed library.
    for c in "◘πΘ■≡ö¡Ω╤═▬Ä¬¶░╥≈♣ψ∙▲♠♂".chars() {
        assert!(glyphs::is_listed(c), "{c}");
    }
}

#[test]
fn every_glyph_folds_to_ascii_and_the_flag_matches_the_engines_own_fold() {
    for c in glyphs::all() {
        let f = glyphs::fold(c);
        assert!(f.is_ascii(), "{c} folds to {f}");
        assert_eq!(f, ascii(c));
        // "Has no fold" means exactly "shows as ?".
        assert_eq!(glyphs::has_fold(c), c == '?' || f != '?', "{c}");
    }
    assert!(glyphs::has_fold('#') && glyphs::has_fold('█') && glyphs::has_fold('♣'));
    assert_eq!(glyphs::fold('█'), '#');
    assert_eq!(glyphs::fold('═'), '=');
}

#[test]
fn every_glyph_can_be_described_and_named_ones_are_found_by_name() {
    for c in glyphs::all() {
        assert!(!glyphs::describe(c).is_empty(), "{c}");
    }
    for c in "☺♥♦♣♠█▓░".chars() {
        assert!(glyphs::name(c).is_some(), "{c} wants a name");
    }
    assert!(glyphs::find("heart").contains(&'♥'));
    assert!(glyphs::find("HEART").contains(&'♥'));
    assert!(glyphs::find("double tee").len() >= 4);
    assert!(glyphs::find("").is_empty());
    assert!(glyphs::find("zzzz").is_empty());
    assert_eq!(glyphs::describe('q'), "letter q");
    assert_eq!(glyphs::describe('7'), "digit 7");
    assert_eq!(glyphs::describe('#'), "hash");
}

#[test]
fn a_glyph_is_found_in_its_group_and_codes_read_back() {
    assert_eq!(glyphs::group_of('#'), Some(0));
    assert_eq!(glyphs::group_of('♥'), Some(1));
    assert_eq!(glyphs::group_of('█'), Some(4));
    assert_eq!(glyphs::group_of('€'), None);
    assert_eq!(glyphs::code('♥'), "U+2665");
    assert_eq!(glyphs::from_code("2665"), Some('♥'));
    assert_eq!(glyphs::from_code(" u+2665 "), Some('♥'));
    assert_eq!(glyphs::from_code("0x41"), Some('A'));
    // Not a number, a space, a control code, a surrogate, past the end of Unicode.
    for bad in ["zz", "", "20", "7", "d800", "110000", "-5"] {
        assert_eq!(glyphs::from_code(bad), None, "{bad}");
    }
}

#[test]
fn a_search_finds_glyphs_by_what_an_author_would_call_them() {
    assert_eq!(glyphs::find("tree")[0], '♣');
    assert_eq!(glyphs::find("water")[0], '≈');
    assert_eq!(glyphs::find("heart")[0], '♥');
    let walls = glyphs::find("wall");
    assert!(walls.contains(&'#') && walls.contains(&'█'), "{walls:?}");
    assert!(glyphs::find("door").contains(&'∩'));
    assert!(glyphs::find("zzzz").is_empty());
    // Pictures come before punctuation among the ones found by another word.
    let tree = glyphs::find("tree");
    assert!(tree.iter().position(|&c| c == '♠') < tree.iter().position(|&c| c == '&'), "{tree:?}");
}
