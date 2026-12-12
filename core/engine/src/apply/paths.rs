//! The paths of split commits as this node knows them (spec/wire.md §4 `Split`; notes/path-form.md
//! Per consumer). A thing's path is header data: a node judging the thing's parts opens its entry
//! with the path key an encryption of the thing's parts carried (`CommitBlob::keys`), else with
//! the read roles secrets it holds of the things up the thing's record chain. A thing whose path
//! opens to a bad list, or opens nowhere here, has its parts judged invalid (`View::paths`); what
//! a node decides of each held split commit's paths is a verdict over what it holds (`Table`),
//! so one opening nowhere waits until a key, roles secret or record opens it, and one opened goes
//! back to waiting as what opened it goes.

use crate::engine::judge::Judge;
use crate::engine::{Decided, State, Tx};
use osis_base::{CommitId, Tid};
use osis_commit::{Header, ThingPath};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The path commit header `h` states for the thing `t` at place `i`, opened here: under `key`
/// where an encryption carried it, else under the read roles secrets held of the things up `t`'s
/// record chain (`t` itself, its mint admin, …), newest first. `None`: nothing held is the key
/// the entry commits to. Every route gives that one key (`Split::open`), so which route or roles
/// secret found it changes nothing.
pub(crate) fn open(core: &crate::engine::State, h: &Header, key: Option<&[u8; 32]>, i: usize, t: &Tid) -> Option<ThingPath> {
    if let Some(k) = key {
        return h.open_path(i, k);
    }
    // the roles secrets held (spec/crypto.md §4: a reader tries every one), read from the held
    // secrets alone, never the established view: a load decides paths before the walk is given
    // what it loaded. Of each thing up the chain, and of `t` derived from the
    // first one whose secrets are held (a thing nothing rotated has no secrets of its own,
    // spec/keys.md §3 Derived epochs)
    let try_all = |e: &osis_keys::ThingEpochs| {
        let mut eps: Vec<_> = e.read.epochs().map(|(ep, _)| *ep).collect();
        eps.reverse();
        eps.into_iter().find_map(|ep| e.read.roles_secret(&ep).and_then(|s| h.open_path(i, &osis_commit::path_key(&s, &h.blind, t))))
    };
    // the things below the first one whose secrets are held, `t` first; `None` once past it
    let mut below = Some(Vec::new());
    for cur in up_chain(core, t) {
        match core.ix.secrets.get(&cur).cloned().or_else(|| core.link_key_epochs(&cur)) {
            Some(e) => {
                if let Some(p) = try_all(&e) {
                    return Some(p);
                }
                if let Some(b) = below.take().filter(|b| !b.is_empty()) {
                    let derived = b.iter().rev().fold(e, |e, x| osis_keys::ThingEpochs::derived(&e, x));
                    if let Some(p) = try_all(&derived) {
                        return Some(p);
                    }
                }
            }
            None => below.iter_mut().for_each(|b| b.push(cur)),
        }
    }
    None
}

/// The things up `t`'s record chain as held, `t` first (`osis_base::record_chain`).
fn up_chain<'a>(core: &'a State, t: &Tid) -> impl Iterator<Item = Tid> + 'a {
    osis_base::record_chain(*t, |x| core.created(x).map(osis_base::CreationRecord::record_link)).filter_map(|s| s.thing())
}

/// What this node decided of the path split commit header `h` states for each thing: its path,
/// `None` where bad; a thing whose path opens nowhere here yet is absent. `keys`: the path
/// keys its held encryptions carried. `None` where its path is in the clear (`View::paths`).
pub(crate) fn decided(core: &State, h: &Header, keys: &BTreeMap<usize, [u8; 32]>) -> Option<Arc<Decided>> {
    if !h.is_split() {
        return None;
    }
    let out = h.things().into_iter().enumerate().filter_map(|(i, t)| Some((t, known(open(core, h, keys.get(&i), i, &t)?)))).collect();
    Some(Arc::new(out))
}

/// An opened entry as `Decided` keeps it.
fn known(p: ThingPath) -> Option<osis_commit::Path> {
    match p {
        ThingPath::Known(p) => Some(p),
        ThingPath::Bad => None,
    }
}

/// The paths table's place in the fixed order (`memo::Verdicts`): beside validity, which reads
/// what it decides.
pub(crate) const STRATUM: u8 = 3;

/// The paths table (`Tables::paths`): what this node decides of each held split commit's paths
/// (`decided`).
pub(crate) type Table = osis_base::memo::Verdicts<CommitId, Option<Arc<Decided>>>;

/// A new table, its subjects the held split commits.
pub(crate) fn table(commits: &crate::engine::Commits) -> Table {
    osis_base::memo::Verdicts::new("paths", STRATUM, commits.feed(), commits.removals())
}

/// What this node decides of held split commit `id`'s paths now (`decided`): under the path keys
/// its record's encryptions carry, else under the roles secrets held up each thing's record
/// chain. Its fixed facts are read (`Commits::get`): its own act moves them, judged once more. A
/// record that fails to read leaves the held decision.
fn judge(j: &mut Judge<'_, '_>, id: &CommitId) -> Option<Arc<Decided>> {
    let (h, held) = j.st().ix.commits.get(id).map(|m| (m.header.clone(), m.view.paths.clone()))?;
    // scale checks: judged only as what it reads moves
    osis_base::costs::count("paths: judged", 1);
    match j.get_commit(id) {
        Ok(Some(b)) => decided(j.st(), &h, &b.keys),
        _ => held,
    }
}

/// Brings each held split commit's view into line with the paths table (`judge`): where it
/// decides otherwise than the view, the view takes it and its parts are judged again
/// (`set_paths`). A path that opens nowhere here waits as the view's absent entry, opened as
/// what may open it arrives, decided again as it goes: what a node decided of paths is a function
/// of what it holds, live as a load decides it.
pub(crate) fn settle(tx: &mut Tx<'_>) {
    let Some(mut t) = tx.core.tables.paths.take() else { return };
    if !t.may_be_due() {
        tx.core.tables.paths = Some(t);
        return;
    }
    let present = |tx: &mut Tx<'_>, k: &CommitId| tx.core.ix.commits.get(k).is_some_and(|m| m.header.is_split());
    let due = t.due(tx, present, |tx, k| judge(&mut Judge::of(tx), k), |tx, k, v| tx.core.ix.commits.get(k).is_none_or(|m| m.view.paths == *v));
    let out: Vec<(CommitId, Option<Arc<Decided>>)> = due.into_iter().filter_map(|c| Some((c, t.verdict(&c)?))).collect();
    tx.core.tables.paths = Some(t);
    for (id, paths) in out {
        set_paths(tx, &id, paths);
    }
}

/// Commit `id`'s view with the paths decided here `paths`: its parts judged again.
fn set_paths(tx: &mut Tx<'_>, id: &CommitId, paths: Option<Arc<Decided>>) {
    osis_base::costs::count("paths: decided again", 1);
    let Some(mut m) = tx.core.ix.commits.get(id).cloned() else { return };
    m.view = Arc::new(crate::engine::View { paths, ..(*m.view).clone() });
    let h = m.header.clone();
    let v = crate::apply::validity::parts_valid(tx.core, &h, &m.view, id);
    m.set_valid(v);
    tx.core.put_meta(*id, m);
    tx.core.index_validity(id);
}
