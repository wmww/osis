//! Which key each held content part came under (spec/keys.md §8, §10 Passing on): the key its section
//! opened under, or, for this node's own write, the one it was made under. A part's floor follows from
//! it, so that no fresh encryption and no snapshot brings a part to an actor whose floor is above it;
//! and a key a held section names is kept and carried on though it counts no more (§7, §9).
//!
//! Only this node writes it, from sections it opened whose delta hashes as the header says. A part with
//! no note is of floor 0. Notes of a commit on its way in wait in memory (`per_unit::Carried::openings`)
//! until its ingest holds it.

use crate::engine::facts::{Fact, KeyOf, ValOf};
use crate::engine::maps::{JMap, JSetMap};
use crate::engine::{Engine, Hold, State, Tx, thing_run};
use osis_base::{CommitId, KeyId, Tid};
use osis_schema::core_types::is_content;
use std::collections::BTreeSet;

/// Part, thing and key of each opening of a commit.
pub type Under = BTreeSet<(u32, Tid, KeyId)>;

/// Per commit, held or pending, what its content parts came under; by thing and key.
pub struct OpenedUnder(());

impl Fact for OpenedUnder {
    const PREFIX: &'static [u8] = b"ou/";
    type Map = JMap<CommitId, Under>;
    type By = JSetMap<(Tid, KeyId), CommitId>;
    fn by(c: &KeyOf<Self>, u: &ValOf<Self>) -> Vec<((Tid, KeyId), CommitId)> {
        u.iter().map(|(_, t, k)| ((*t, *k), *c)).collect()
    }
    fn by_map() -> Self::By {
        JSetMap::by_run(|k: &(Tid, KeyId)| thing_run(&k.0))
    }
}

fn part_index(ai: usize) -> u32 {
    u32::try_from(ai).unwrap_or(u32::MAX)
}

fn put(tx: &mut Tx<'_>, c: &CommitId, more: impl IntoIterator<Item = (u32, Tid, KeyId)>) {
    let mut now = tx.core.ix.opened_under.get(c).cloned().unwrap_or_default();
    now.extend(more);
    if !now.is_empty() {
        tx.core.ix.opened_under.put(OpenedUnder(()), *c, now);
    }
}

fn keep(tx: &mut Tx<'_>, c: &CommitId, stays: impl Fn(&(u32, Tid, KeyId)) -> bool) {
    let Some(was) = tx.core.ix.opened_under.get(c).cloned() else { return };
    let now: Under = was.iter().filter(|x| stays(x)).copied().collect();
    if now.is_empty() {
        tx.core.ix.opened_under.take(OpenedUnder(()), c);
    } else if now != was {
        tx.core.ix.opened_under.put(OpenedUnder(()), *c, now);
    }
}

/// The content parts of `c`, this node's own new commit, were made under the key it writes now.
pub(crate) fn note_own(tx: &mut Tx<'_>, c: &osis_commit::CommitBlob) {
    let parts = c.parts.iter().filter_map(|p| Some((p.ai, c.header.aspects.get(p.ai)?))).filter(|(_, a)| is_content(a.ak.as_str()));
    let under: Vec<_> = parts.filter_map(|(ai, a)| Some((part_index(ai), a.tid, tx.core.write_key(&a.tid)?.0))).collect();
    put(tx, &c.id(), under);
}

/// Writes what waits of commit `c` where it is held or pending: the end of its ingest's transaction.
pub(crate) fn persist(tx: &mut Tx<'_>, c: &CommitId) {
    if tx.core.ix.commits.contains_key(c) || tx.core.ix.pending.contains_key(c) {
        let more = tx.core.units.openings.get(c).cloned().unwrap_or_default();
        put(tx, c, more);
    }
}

/// The parts of `c`, with its record `m`, whose content is held no more go.
pub(crate) fn prune(tx: &mut Tx<'_>, c: &CommitId, m: &crate::engine::Meta) {
    keep(tx, c, |x| !matches!(m.hold(x.0 as usize), Some(Hold::Leftover { own_live: false } | Hold::Dropped(_))));
}

/// Thing `t` goes, with what came under its keys.
pub(crate) fn forget_thing(tx: &mut Tx<'_>, t: &Tid) {
    let on: BTreeSet<CommitId> = tx.core.ix.opened_under.by().run(thing_run(t), (*t, KeyId([0; 32]))..).take_while(|(k, _)| k.0 == *t).flat_map(|(_, cs)| cs.iter().copied()).collect();
    on.iter().for_each(|c| keep(tx, c, |x| x.1 != *t));
}

/// Commit `c` is held and pends no more.
pub(crate) fn forget(tx: &mut Tx<'_>, c: &CommitId) {
    tx.core.ix.opened_under.take(OpenedUnder(()), c);
    tx.core.forget_opened_under(c);
}

impl State {
    /// The floor of part `ai` on `t` of commit `c` (spec/keys.md §11): the greatest of a key it came
    /// under.
    pub(crate) fn part_floor(&self, c: &CommitId, ai: usize, t: &Tid) -> u64 {
        let ai = part_index(ai);
        self.ix.opened_under.get(c).into_iter().flatten().filter(|x| x.0 == ai && x.1 == *t).map(|x| self.key_floor(t, &x.2)).max().unwrap_or(0)
    }

    /// Whether part `ai` on aspect `ak` of `t` of commit `c` may be encrypted afresh under a key of
    /// floor `floor` (spec/keys.md §10 Passing on).
    /// Invariant: an actor granted without history opens no commit from before its grant, and one a
    /// side of a fork removed is handed nothing written under that side's keys.
    pub(crate) fn passes_on(&self, c: &CommitId, ai: usize, t: &Tid, ak: &str, floor: u64) -> bool {
        !is_content(ak) || (floor == 0 || self.part_floor(c, ai, t) >= floor) && !self.waits_for_side(c, ai, t)
    }

    /// Whether part `ai` on `t` of commit `c` came under keys of another side of a fork alone: held, read
    /// nowhere and handed to nobody, until that side is taken or the fork ends (spec/keys.md §10).
    /// Invariant: the nodes of one side read alike, whoever of them opens the other's keys.
    pub(crate) fn waits_for_side(&self, c: &CommitId, ai: usize, t: &Tid) -> bool {
        if self.forks_reaching(t).is_empty() {
            return false;
        }
        let ai = part_index(ai);
        let under: Vec<KeyId> = self.ix.opened_under.get(c).into_iter().flatten().filter(|x| x.0 == ai && x.1 == *t).map(|x| x.2).collect();
        !under.is_empty() && under.iter().all(|k| self.key_of_another_side(t, k))
    }
}

impl Engine {
    /// Notes the key each opened content part of a received commit came under, until its ingest.
    pub(crate) fn note_opened(&mut self, header: &osis_commit::Header, opened: &[(Tid, KeyId, Vec<&osis_commit::Part>)]) {
        let genuine = |p: &osis_commit::Part| {
            let a = header.aspects.get(p.ai).filter(|a| is_content(a.ak.as_str()))?;
            let dedup = self.core.dedup(&a.tid)?;
            (osis_crypto::delta_hash(&dedup, &p.delta) == a.hash).then(|| part_index(p.ai))
        };
        let under: Under = opened.iter().flat_map(|(t, k, parts)| parts.iter().filter_map(|p| Some((genuine(p)?, *t, *k))).collect::<Vec<_>>()).collect();
        if !under.is_empty() {
            self.core.units.came_under(header.id(), under);
        }
    }

    /// Lets go of commit `c`'s notes not written: its ingest wrote them or kept nothing of it.
    pub fn openings_done(&mut self, c: &CommitId) {
        self.core.units.openings.remove(c);
    }
}
