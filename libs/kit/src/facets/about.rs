//! Who can see a thing, when it changed, undo.

use crate::store::Reader;
use crate::view::{Act, Action, Block, Chip, Cx, Do, Facet, Icon, Input, Section};
use osis::{Result, Role, Tid};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

pub struct AboutFacet;
pub static FACET: AboutFacet = AboutFacet;

/// Who can see a thing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Visibility {
    /// Those other than me, by display name.
    pub people: Vec<String>,
    /// The shared tags they see it through.
    pub via: Vec<Tid>,
}

impl Visibility {
    /// "Only you", "You, Mara, Jun".
    pub fn who(&self) -> String {
        if self.people.is_empty() { "Only you".into() } else { format!("You, {}", self.people.join(", ")) }
    }
}

/// Who can see `t`: everyone who may read it. The person themself is "you". A tag that has a role on it shows as
/// those in the tag, where this node reads that; an actor of others' shows as itself, as nobody outside sees who is in it.
pub fn visibility(cx: &Reader, t: Tid) -> Result<Visibility> {
    Ok((*cx.memo(("visibility", t), |r, &(_, t)| compute_visibility(r, t))?).clone())
}

fn compute_visibility(cx: &Reader, t: Tid) -> Result<Visibility> {
    let db = &cx.db;
    let me = [cx.me()?, db.actor()];
    let (mut people, mut via) = (BTreeSet::new(), Vec::new());
    let (mut todo, mut seen) = (vec![t], BTreeSet::new());
    while let Some(t) = todo.pop() {
        let links = cx.links_to(t)?;
        for (a, g) in db.at(t, osis::core::GRANTS).get()?.unwrap_or_default() {
            if g.role < Role::Read || me.contains(&a) || !seen.insert(a) {
                continue;
            }
            if a.is_public() {
                people.insert("everyone".to_string());
            } else if links.contains(&a) {
                people.insert("anyone with the link".into());
            } else if let Some(tag) = acting_tags(cx)?.get(&a).copied() {
                via.push(tag);
                todo.push(tag);
            } else {
                people.insert(account_name(cx, a)?);
            }
        }
    }
    Ok(Visibility { people: people.into_iter().collect(), via })
}

/// The tags held that have an actor, by that.
fn acting_tags(cx: &Reader) -> Result<Rc<BTreeMap<osis::ActorId, Tid>>> {
    cx.memo(("acting tags", ()), |r, _| {
        let mut out = BTreeMap::new();
        for t in r.all_tags()? {
            out.extend(r.db.actors(t)?.into_iter().map(|a| (a, t)));
        }
        Ok(out)
    })
}

/// Who each profile thing stands for, among what is held: one memo over per-item summaries.
fn standing_for(cx: &Reader) -> Result<Rc<BTreeMap<Tid, String>>> {
    cx.memo(("standing for", ()), |r, _| {
        let mut out = BTreeMap::new();
        for t in r.things()?.iter() {
            let s = r.summary(*t)?;
            if let Some(p) = s.profile {
                out.entry(p).or_insert(s.name);
            }
        }
        Ok(out)
    })
}

/// An account's display name: their profile's `name.0`, else a thing that says it stands for that
/// profile, else a short id.
pub fn account_name(cx: &Reader, p: osis::ActorId) -> Result<String> {
    let db = &cx.db;
    let prof = match cx.account()? {
        Some(a) => a.realm().profile_of(db, p)?,
        None => None,
    };
    if let Some(prof) = prof {
        if let Some(n) = Some(cx.name(prof)?).filter(|n| !n.is_empty()) {
            return Ok(n);
        }
        if let Some(n) = standing_for(cx)?.get(&prof) {
            return Ok(n.clone());
        }
    }
    Ok(format!("someone ({})", p.to_string().chars().take(6).collect::<String>()))
}

/// Undoes my newest change to a thing. Pending typing is the newest change, so it is committed
/// first; open editors show the undo.
#[derive(Clone, Debug, PartialEq)]
struct Undo(Tid);
impl Action for Undo {
    fn run(&self, act: &Act, _: &Input) -> Result<()> {
        act.window.sessions.commit(self.0)?;
        act.undo(self.0).map(|_| ())
    }
}

/// The Undo chip: pressable while there is something to undo (pending typing is: Undo commits it
/// first), else inert ("Can't undo" when the newest change cannot be undone, or `t` not written).
fn undo_chip(cx: &Cx, t: Tid) -> Result<Chip> {
    if !cx.may_write(t)? {
        return Ok(Chip::info(Icon::Back, "Can't undo"));
    }
    let _ = cx.local(crate::view::TYPED)?;
    if cx.window.sessions.pending(cx, t)? {
        return Ok(Chip::action(Icon::Back, "Undo", Do::new(Undo(t))));
    }
    // a memo: a write moves what can be undone, seldom whether it can
    let undoable = cx.memo(("undoable", t), |r, &(_, t)| match r.can_undo(t) {
        Ok(b) => Ok(Some(b)),
        Err(osis::Error::NotUndoable) => Ok(None),
        Err(e) => Err(e),
    })?;
    Ok(match *undoable {
        Some(true) => Chip::action(Icon::Back, "Undo", Do::new(Undo(t))),
        Some(false) => Chip::info(Icon::Back, "Nothing to undo"),
        None => Chip::info(Icon::Back, "Can't undo"),
    })
}

impl Facet for AboutFacet {
    fn id(&self) -> &'static str {
        "about"
    }
    fn show(&self, cx: &Cx, t: Tid) -> Result<Section> {
        // (what is left of a thing one was put out of shows nobody else: who reads it is not told any more)
        let out = cx.db.role(t)?.is_none();
        let r = if out { Visibility::default() } else { visibility(cx, t)? };
        let mut who = if out { "Your copy: you are in it no more".into() } else { r.who() };
        if !r.via.is_empty() {
            let via: Result<Vec<String>> = r.via.iter().map(|tag| cx.name(*tag)).collect();
            who = format!("{who} · via {}", via?.join(", "));
        }
        Ok(Section::of(vec![Block::Chips(vec![Chip::info(Icon::Eye, &who), Chip::info(Icon::Clock, &cx.edited(t)?), undo_chip(cx, t)?])]))
    }
}
