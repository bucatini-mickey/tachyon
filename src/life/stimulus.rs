//! Things worth noticing: a blow, a death, someone collapsing, a fire taking
//! hold (docs/design/NPC_MINDS.md section 6; build step 3, the seeing half;
//! hearing is `ai::react`).
//!
//! Each happening leaves a [`Stimulus`] where it was, kept for about a game
//! minute in a small fixed buffer for that 16 x 16 square. On its think tick a
//! creature looks through the squares round it for ones it can see (range,
//! line of sight, enough light) and a table of [`Rule`]s says what it does.
//! A game may replace `Life::reactions`; the engine knows nothing of its own
//! but factions and courage.

use crate::geom::Pos;
use crate::things::ThingId;
use std::collections::HashMap;

/// How long a happening can still be noticed, game seconds.
pub const KEEP_SECS: f64 = 60.0;
/// The same happening again within this long is not news a second time.
const REPEAT_SECS: f64 = 10.0;
/// Happenings one square remembers; the oldest makes way.
const PER_SQUARE: usize = 8;
/// Edge of a square, cells.
const SQUARE: i32 = 16;
/// How many happenings a creature remembers having seen.
const REMEMBERED: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StimKind {
    /// A blow, landed or not.
    Struck,
    Died,
    Collapsed,
    /// A fire starting (not one spreading).
    Fire,
}

impl StimKind {
    /// How far off it can be seen, cells.
    pub fn range(self) -> i32 {
        match self {
            StimKind::Fire => 20,
            _ => super::ai::SIGHT,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Stimulus {
    /// Counts up from 1, so a creature can tell which it has seen.
    pub id: u32,
    pub kind: StimKind,
    pub at: Pos,
    /// Clock time in game seconds.
    pub time: f64,
    /// Who did it, if anyone.
    pub by: Option<ThingId>,
    /// Whom it happened to.
    pub to: Option<ThingId>,
}

/// One square's buffer: a fixed array and the slot to write next, so adding a
/// happening allocates nothing.
#[derive(Clone, Copy, Debug, Default)]
struct Square {
    slots: [Option<Stimulus>; PER_SQUARE],
    next: usize,
}

/// Every recent happening, by square.
#[derive(Clone, Debug, Default)]
pub struct Stimuli {
    squares: HashMap<(i32, i32, i32), Square>,
    last_id: u32,
    /// Game time now, as of the last `Life::step`.
    pub(super) now: f64,
    /// When the newest happening was added.
    latest: f64,
}

fn square(p: Pos) -> (i32, i32, i32) {
    (p.x.div_euclid(SQUARE), p.y.div_euclid(SQUARE), p.z)
}

impl Stimuli {
    /// Note a happening at `at`, now.
    pub fn add(&mut self, kind: StimKind, at: Pos, by: Option<ThingId>, to: Option<ThingId>) {
        let now = self.now;
        self.latest = now;
        let sq = self.squares.entry(square(at)).or_default();
        // More of the same (another blow on the same victim) only moves the
        // old note along.
        let same = |s: &&mut Stimulus| s.kind == kind && s.to == to && (to.is_some() || s.at.dist2d(at) <= 3) && now - s.time < REPEAT_SECS;
        // `flatten` walks only the filled slots.
        if let Some(s) = sq.slots.iter_mut().flatten().find(same) {
            s.at = at;
            s.by = by;
            return;
        }
        self.last_id += 1;
        sq.slots[sq.next] = Some(Stimulus { id: self.last_id, kind, at, time: now, by, to });
        sq.next = (sq.next + 1) % PER_SQUARE;
    }

    /// Is there anything recent enough to notice anywhere?
    pub fn any(&self) -> bool {
        self.last_id > 0 && self.now - self.latest <= KEEP_SECS
    }

    /// Recent happenings in the squares within `radius` cells of `p`, on its
    /// level and the ones just above and below, in a fixed order.
    pub fn near(&self, p: Pos, radius: i32) -> impl Iterator<Item = &Stimulus> + '_ {
        let (lo, hi) = (square(p.offset(-radius, -radius, 0)), square(p.offset(radius, radius, 0)));
        (p.z - 1..=p.z + 1)
            .flat_map(move |z| (lo.1..=hi.1).flat_map(move |y| (lo.0..=hi.0).map(move |x| (x, y, z))))
            .filter_map(move |key| self.squares.get(&key))
            .flat_map(|sq| sq.slots.iter().flatten())
            .filter(move |s| self.now - s.time <= KEEP_SECS)
    }
}

/// Which happenings a creature has already seen (the last few dozen).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Witnessed {
    ids: [u32; REMEMBERED],
    next: usize,
}

impl Witnessed {
    pub fn knows(&self, id: u32) -> bool {
        self.ids.contains(&id)
    }

    pub fn remember(&mut self, id: u32) {
        self.ids[self.next] = id;
        self.next = (self.next + 1) % REMEMBERED;
    }
}

/// What a creature does about what it sees. In rising order of urgency: with
/// several to answer at once, the last of these wins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Response {
    Ignore,
    /// Stop and watch.
    Look,
    /// Walk over and stay a while.
    Investigate,
    /// Get away from the spot.
    Flee,
}

/// Whose misfortune it is, compared with the one watching.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    /// It happened to one of its own faction.
    Own,
    Anyone,
}

/// One line of the reaction table. The first line that fits wins; if none
/// does, the creature ignores it.
#[derive(Clone, Copy, Debug)]
pub struct Rule {
    pub kind: StimKind,
    pub to: Relation,
    /// Only creatures whose courage is below this (above 1: all of them).
    pub courage_below: f32,
    pub response: Response,
}

/// The engine's minimal table.
pub fn default_reactions() -> Vec<Rule> {
    use Response::{Flee, Investigate, Look};
    let rule = |kind, to, courage_below, response| Rule { kind, to, courage_below, response };
    const ALL: f32 = 2.0;
    vec![
        rule(StimKind::Struck, Relation::Anyone, 0.35, Flee),
        rule(StimKind::Struck, Relation::Anyone, ALL, Look),
        rule(StimKind::Died, Relation::Anyone, 0.2, Flee),
        rule(StimKind::Died, Relation::Anyone, 0.3, Look),
        rule(StimKind::Died, Relation::Anyone, ALL, Investigate),
        rule(StimKind::Collapsed, Relation::Own, 0.2, Look),
        rule(StimKind::Collapsed, Relation::Own, ALL, Investigate),
        rule(StimKind::Collapsed, Relation::Anyone, ALL, Look),
        rule(StimKind::Fire, Relation::Anyone, 0.25, Flee),
        rule(StimKind::Fire, Relation::Anyone, ALL, Look),
    ]
}

/// What the table says for a creature of this courage seeing `kind` happen to
/// one of its own (`own`) or not.
pub fn respond(rules: &[Rule], kind: StimKind, own: bool, courage: f32) -> Response {
    rules
        .iter()
        .find(|r| r.kind == kind && (r.to == Relation::Anyone || own) && courage < r.courage_below)
        .map_or(Response::Ignore, |r| r.response)
}
