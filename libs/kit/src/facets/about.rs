//! Who can see a thing, when it changed, undo.

use crate::store::Reader;
use crate::view::{Act, Action, Block, Chip, Cx, Do, Facet, Icon, Input, Section};
use osis::core::{NAME, TAG};
use osis::{ActorKind, ActorRole, Result, Role, Tid};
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

/// Who can see `t`: everyone who may read it, by each way they hold a role, down to people (a node counts as
/// the account it is in). The account, what is in it, and this node are "you".
pub fn visibility(cx: &Reader, t: Tid) -> Result<Visibility> {
    Ok((*cx.memo(("visibility", t), |r, &(_, t)| compute_visibility(r, t))?).clone())
}

fn compute_visibility(cx: &Reader, t: Tid) -> Result<Visibility> {
    let db = &cx.db;
    let me = cx.account()?.map_or(db.node(), |a| a.thing());
    let mine: BTreeSet<Tid> = db.grants(me)?.into_keys().filter_map(|a| a.thing()).chain([me, db.node()]).collect();
    let ways: Vec<ActorRole> = db.actors(t)?.into_iter().filter(|w| w.role >= Role::Read && !w.actor.thing().iter().chain(&w.through).any(|x| mine.contains(x))).collect();
    let within: BTreeSet<Tid> = ways.iter().flat_map(|w| w.through.iter().copied()).collect();
    let links: BTreeSet<Tid> = ways.iter().filter(|w| w.kind == ActorKind::Link).filter_map(|w| w.actor.thing()).collect();
    let mut people = BTreeSet::new();
    let mut via = Vec::new();
    for w in &ways {
        let (last, thing) = (w.through.last().copied(), w.actor.thing());
        let person = match w.kind {
            ActorKind::Public => Some("everyone".into()),
            ActorKind::Key if last.is_some_and(|k| links.contains(&k)) => Some("anyone with the link".into()),
            ActorKind::Key => Some("whoever has the key".into()),
            ActorKind::Node => last.or(thing).map(|p| account_name(cx, p)).transpose()?,
            ActorKind::Thing | ActorKind::Unknown => thing.filter(|p| !within.contains(p)).map(|p| account_name(cx, p)).transpose()?,
            ActorKind::Link => None,
        };
        people.extend(person);
        // a shared tag: whoever holds it sees what it holds
        if let Some(x) = thing.filter(|x| !via.contains(x))
            && db.has_content(x)?
            && db.at(x, TAG).get()?.is_some()
        {
            via.push(x);
        }
    }
    Ok(Visibility { people: people.into_iter().collect(), via })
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
pub fn account_name(cx: &Reader, p: Tid) -> Result<String> {
    let db = &cx.db;
    let prof = match cx.account()? {
        Some(a) => a.realm().profile_of(db, p)?,
        None => None,
    };
    if let Some(prof) = prof {
        if let Some(n) = db.at(prof, NAME).get()?.filter(|n| !n.is_empty()) {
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
        Err(osis::Error::NotUndoable { .. }) => Ok(None),
        Err(e) => Err(e),
    })?;
    Ok(match *undoable {
        Some(true) => Chip::action(Icon::Back, "Undo", Do::new(Undo(t))),
        Some(false) => Chip::info(Icon::Back, "Undo"),
        None => Chip::info(Icon::Back, "Can't undo"),
    })
}

impl Facet for AboutFacet {
    fn id(&self) -> &'static str {
        "about"
    }
    fn show(&self, cx: &Cx, t: Tid) -> Result<Section> {
        let r = visibility(cx, t)?;
        let mut who = r.who();
        if !r.via.is_empty() {
            let via: Result<Vec<String>> = r.via.iter().map(|tag| cx.name(*tag)).collect();
            who = format!("{who} · via {}", via?.join(", "));
        }
        Ok(Section::of(vec![Block::Chips(vec![Chip::info(Icon::Eye, &who), Chip::info(Icon::Clock, &cx.edited(t)?), undo_chip(cx, t)?])]))
    }
}
