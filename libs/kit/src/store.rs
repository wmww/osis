//! The account's own state (notes/app.md Layers), toolkit-free: its home, favorites, the look, the
//! open thing, and the universe of things.
//!
//! Home is the user's account (osis-account, schema/realm.osis): favorites, the collections and
//! the look are on it, so they reach every node of the account. Every thing the app makes is
//! minted with home as admin (its mint admin, whose keys it takes) and held by home's `holds.0`;
//! a tag holds what it tags in its own `holds.0`.

use std::any::Any;
use std::fmt::Debug;
use std::hash::Hash;
use std::ops::Deref;
use std::rc::Rc;
use std::sync::Arc;
use crate::view::graph::{Graph, Local, Scope};
use crate::view::{Summary, TICK};
use crate::schema::{ARRANGED, Arrange, COLLECTION, Collection, FAVORITES, MODE, Mode, OPEN, THEME, VIEWED_AS, WINDOWS};
use osis::core::{BODY, GRANTS, HOLDS, NAME, TAG};
use osis_undo::Undo;
pub use osis_undo::Write;
use osis::{Address, Net, Osis, Reads, Ref, Result, Strong, Tid, Weak, p};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Opens the store in `dir`, creating it with an account of its own (osis-account) when `dir`
/// holds none, dialing the nodes `dial` names (`Net::dial`).
pub fn open(dir: &Path, dial: Vec<Address>) -> Result<Osis> {
    let net = Some(Net { listen: Vec::new(), dial, lan: true });
    match Osis::open(dir, net.clone()) {
        Err(osis::Error::NoStore) => {
            let db = Osis::create(dir, net)?;
            osis_account::Account::make(&db)?;
            Ok(db)
        }
        r => r,
    }
}

/// Whether aspect `ak` is the system's, not the user's: a core aspect (`Ak::core`) but the content
/// ones (`NAME`, `BODY`, `TAG`). No view accounts for one, raw hides them, and a thing carrying
/// nothing else (a link's seed thing) is no thing of the user's.
pub fn system(ak: &str) -> bool {
    osis::Ak::new(ak).is_ok_and(|a| a.core() && ![NAME.name(), BODY.name(), TAG.name()].contains(&a))
}

/// The registry of what a Data knows: its facets and view types.
pub use crate::view::registry::Registry;

/// Every read of the view system: what a render, an action or a test asks of a store. It holds
/// `osis::Reads`, which has no write; `Data` adds those (`Deref`). A render's `Reader` is
/// its watch's, so what it reads is what it depends on; `things`, `favorites`, `summary` and
/// `aspects` are shared memos then.
#[derive(Clone)]
pub struct Reader {
    pub db: Reads,
    /// The node this reader's render is; `None` outside one.
    pub(crate) scope: Option<Scope>,
    /// What a node's watch comes from. Private: a render has no writes.
    osis: Osis,
    /// What the user did: every write of theirs goes through it (`Data::write`, a text session).
    pub(crate) undo: Undo,
    pub registry: Arc<Registry>,
}

/// What another thread may hold of a `Data` (`Data::parts`).
pub struct Parts(Osis, Undo, Arc<Registry>);

/// What the view system does with a store: reads (`Reader`, through `Deref`) and writes.
///
/// Invariant: an app's writes go through `write`, so that Undo knows each: it is given no `Osis`, by which one could be made
/// beside it.
#[derive(Clone)]
pub struct Data {
    reader: Reader,
}

impl Deref for Data {
    type Target = Reader;
    fn deref(&self) -> &Reader {
        &self.reader
    }
}

impl Data {
    pub fn new(db: Osis, registry: Registry) -> Data {
        Data::from_parts(Parts(db, Undo::default(), Arc::new(registry)))
    }

    /// What another thread may hold (`Data` carries the UI thread's graph handles).
    pub fn parts(&self) -> Parts {
        Parts(self.osis.clone(), self.undo.clone(), self.registry.clone())
    }

    /// `Data` again, on another thread.
    pub fn from_parts(Parts(osis, undo, registry): Parts) -> Data {
        Data { reader: Reader { db: Reads::clone(&osis), scope: None, osis, registry, undo } }
    }
}

impl Reader {
    /// This reader, reading by `db` under `scope`.
    pub(crate) fn scoped(&self, db: &Reads, scope: Scope) -> Reader {
        Reader { db: db.clone(), scope: Some(scope), osis: self.osis.clone(), undo: self.undo.clone(), registry: self.registry.clone() }
    }

    /// The node, for what is no write: a watch, its close, a test's fixtures.
    pub(crate) fn osis(&self) -> &Osis {
        &self.osis
    }

    /// `f`, remembered under `key` and re-run only when what it read differs (equal output stops
    /// there). `f` is told the key and nothing else (a plain `fn`, so it captures nothing): a memo
    /// depends on its key and its reads, never on where it is called from. Outside a render it
    /// simply runs.
    pub fn memo<K, V>(&self, key: K, f: fn(&Reader, &K) -> Result<V>) -> Result<Rc<V>>
    where
        K: Any + Debug + Hash + Eq + Clone,
        V: PartialEq + 'static,
    {
        match &self.scope {
            None => f(self, &key).map(Rc::new),
            Some(s) => {
                let k = key.clone();
                Graph::get(&s.graph, s, key, move |r| f(r, &k))
            }
        }
    }

    /// The window this `Reader`'s render belongs to.
    pub(crate) fn window_state(&self) -> Option<crate::view::WindowState> {
        self.scope.as_ref().and_then(|s| s.graph.window())
    }

    /// The time. In a render it depends on the minute tick: what shows a time moves with it.
    pub fn now(&self) -> Result<osis::Time> {
        if let Some(s) = &self.scope {
            Graph::local(&s.graph, s, TICK, "")?;
        }
        Ok(now())
    }

    /// Now as local wall ms, as `now` moves.
    pub fn now_local(&self) -> Result<i64> {
        self.now()?;
        Ok(crate::time::now_local())
    }

    /// A local cell's value (`Local`), listened to as a read of osis is. Only a render holds them.
    pub fn local<T: Clone + PartialEq + 'static>(&self, cell: Local<T>) -> Result<T> {
        self.local_at(cell, "")
    }

    /// The `at` cell of a many-celled local (a list's window, by its path).
    pub fn local_at<T: Clone + PartialEq + 'static>(&self, cell: Local<T>, at: &str) -> Result<T> {
        match &self.scope {
            None => Err(osis::Error::Invalid("a local cell outside a render".into())),
            Some(s) => Graph::local(&s.graph, s, cell, at),
        }
    }

    /// "5 min ago" for wall ms `at`.
    pub fn ago(&self, at: u64) -> Result<String> {
        Ok(ago(self.now()?.0.saturating_sub(at)))
    }

    /// `t`'s summary through every applying facet, the color first.
    pub fn summary(&self, t: Tid) -> Result<Summary> {
        Ok((*self.memo(("summary", t), |r, &(_, t)| {
            let mut s = Summary { color: r.color(t)?, ..Summary::default() };
            for f in r.registry.facets.iter() {
                // what cannot be read is told where the thing is listed, and the rest of it shows
                if let Err(e) = f.applies(r, t).and_then(|on| if on { f.summarize(r, t, &mut s) } else { Ok(()) }) {
                    s.sub = e.to_string();
                }
            }
            if s.name.is_empty() {
                s.name = r.name(t)?;
            }
            if s.name.is_empty() && r.you()? == Some(t) {
                s.name = "You".into();
            }
            Ok(s)
        })?)
        .clone())
    }

    /// The names of the aspects of `t` with a value, the system's left out.
    pub fn aspects(&self, t: Tid) -> Result<Rc<Vec<String>>> {
        self.memo(("aspects", t), |r, &(_, t)| {
            Ok(r.db.aspects(t)?.into_iter().filter(|a| !a.signal()).map(|a| a.as_str().to_string()).filter(|a| !system(a)).collect())
        })
    }

    /// Whether the facet `id` applies to `t`.
    pub fn applies(&self, id: &str, t: Tid) -> Result<bool> {
        match self.registry.facet(id) {
            Some(f) => f.applies(self, t),
            None => Ok(false),
        }
    }

    pub fn has(&self, t: Tid, prefix: &str) -> Result<bool> {
        Ok(self.aspects(t)?.iter().any(|a| a.starts_with(prefix)))
    }

    /// Node state on this window: the value of `key` at `node`.
    pub fn state<T: osis::Codec + Clone + PartialEq + 'static>(&self, key: osis::generated::Aspect<BTreeMap<String, T>>, node: &str) -> Result<Option<T>> {
        let Some(w) = self.window_opt()? else { return Ok(None) };
        self.db.at(w, key).path(osis::Path::root().push(node)).get()
    }

    /// Whether the flag `key` is set at `node` on this window.
    pub fn flag(&self, key: crate::view::Flag, node: &str) -> Result<bool> {
        Ok(self.state(key, node)?.unwrap_or(false))
    }

    /// The account's home, which every node of it shares and which holds what the person makes.
    pub fn home(&self) -> Result<Tid> {
        Ok(self.acting()?.home())
    }

    /// Who the person is to others, and as whom they make things: the account's actor.
    pub fn me(&self) -> Result<osis::ActorId> {
        Ok(self.acting()?.actor())
    }

    fn acting(&self) -> Result<osis_account::Account> {
        self.account()?.ok_or_else(|| osis::Error::Invalid("this node acts for no account".into()))
    }

    /// The actors of this account's links to `t` that still work.
    pub fn links_to(&self, t: Tid) -> Result<BTreeSet<osis::ActorId>> {
        Ok(self.db.links()?.into_iter().filter(|l| l.target() == t).filter_map(|l| l.actor()).collect())
    }

    /// Whether `t` is home.
    pub fn is_home(&self, t: Tid) -> Result<bool> {
        Ok(self.home()? == t)
    }

    /// The account this node acts for (osis-account), if any.
    pub fn account(&self) -> Result<Option<osis_account::Account>> {
        // a memo: it takes several reads, and moves with almost none of them
        Ok(*self.memo(("account", ()), |r, _| osis_account::Account::of(&r.db))?)
    }

    /// The account's profile thing, once it is here (`osis_account::Realm::profile`).
    pub fn you(&self) -> Result<Option<Tid>> {
        match self.account()? {
            Some(a) => a.realm().profile(&self.db),
            None => Ok(None),
        }
    }

    /// Everything held: what home holds by strongs in `holds.0`, at any depth, but what carries
    /// only the system's aspects. Seed views two nodes made before they synced count once (equal
    /// `(collection.0, name.0)`, the smallest tid).
    pub fn things(&self) -> Result<Rc<BTreeSet<Tid>>> {
        self.memo(("things", ()), |r, _| r.compute_things())
    }

    fn compute_things(&self) -> Result<BTreeSet<Tid>> {
        let home = self.home()?;
        let mut seen = BTreeSet::new();
        // (home that cannot be read is no empty home)
        let mut todo = strongs_in(self.db.at(home, HOLDS).get()?);
        while let Some(t) = todo.pop() {
            if t == home || !seen.insert(t) {
                continue;
            }
            todo.extend(self.strongs(t)?.iter().copied().filter(|x| !seen.contains(x)));
        }
        // (one that cannot be read is held all the same)
        seen.retain(|t| !self.aspects(*t).is_ok_and(|a| a.is_empty()));
        let mut keep: BTreeMap<(Collection, String), Tid> = BTreeMap::new();
        let mut dup = Vec::new();
        for t in &seen {
            if let Some(v) = (*self.collection(*t)?).clone()
                && keep.insert((v, self.name(*t)?), *t).is_some()
            {
                dup.push(*t);
            }
        }
        for t in dup {
            seen.remove(&t);
        }
        Ok(seen)
    }

    /// The app's views, one per `(collection.0, name.0)`, the smallest tid where nodes raced.
    pub fn collections(&self) -> Result<Vec<(Collection, Tid)>> {
        let mut out = Vec::new();
        for t in self.things()?.iter().copied() {
            if let Some(v) = (*self.collection(t)?).clone() {
                out.push((v, t));
            }
        }
        out.sort();
        Ok(out)
    }

    pub fn name(&self, t: Tid) -> Result<String> {
        Ok((*self.memo(("name", t), |r, &(_, t)| Ok(readable(r.db.at(t, NAME).get())?.unwrap_or_default()))?).clone())
    }

    /// What `t`'s `holds.0` references, strong or weak, each once, shared by what reads it.
    pub fn holds(&self, t: Tid) -> Result<Rc<Vec<Tid>>> {
        self.memo(("holds", t), |r, &(_, t)| {
            let mut out: Vec<Tid> = r.db.at(t, HOLDS).get()?.unwrap_or_default().into_iter().map(Ref::tid).collect();
            out.sort();
            out.dedup();
            Ok(out)
        })
    }

    /// What `t`'s `holds.0` references by strongs: what belongs with it.
    pub fn strongs(&self, t: Tid) -> Result<Rc<Vec<Tid>>> {
        self.memo(("strongs", t), |r, &(_, t)| Ok(strongs_in(readable(r.db.at(t, HOLDS).get())?)))
    }

    /// The things whose `holds.0` references `t`, by any kind.
    pub fn held_by(&self, t: Tid) -> Result<Rc<Vec<Tid>>> {
        self.memo(("held_by", t), |r, &(_, t)| {
            let (mut out, mut last) = (Vec::new(), None);
            loop {
                let mut page = r.db.backlinks(t, Some(&HOLDS.name()), last.as_ref())?;
                out.extend(page.items.iter().map(|b| b.thing));
                last = page.items.pop();
                if !page.more {
                    break;
                }
            }
            out.dedup();
            Ok(out)
        })
    }

    /// `t`'s `tag.0`, shared by what reads it.
    pub fn tag(&self, t: Tid) -> Result<Rc<Option<osis::core::Tag>>> {
        self.memo(("tag", t), |r, &(_, t)| readable(r.db.at(t, TAG).get()))
    }

    /// `t`'s `ui:collection.0`, shared by what reads it.
    pub fn collection(&self, t: Tid) -> Result<Rc<Option<Collection>>> {
        self.memo(("collection", t), |r, &(_, t)| readable(r.db.at(t, COLLECTION).get()))
    }

    /// A view or a tag: a thing that stands for a set.
    pub fn is_scope(&self, t: Tid) -> Result<bool> {
        Ok(self.collection(t)?.is_some() || self.tag(t)?.is_some())
    }

    /// The thing's own colour: its tag colour.
    pub fn own_color(&self, t: Tid) -> Result<Option<String>> {
        Ok(self.tag(t)?.as_ref().as_ref().and_then(|tag| tag.color.clone()))
    }

    /// Its own colour, else its first tag's.
    pub fn color(&self, t: Tid) -> Result<Option<String>> {
        if let Some(c) = self.own_color(t)? {
            return Ok(Some(c));
        }
        for tag in self.tags_of(t)? {
            if let Some(c) = self.own_color(tag)? {
                return Ok(Some(c));
            }
        }
        Ok(None)
    }

    /// The tags `t` is directly in (not their parents), by name.
    pub fn tags_of(&self, t: Tid) -> Result<Vec<Tid>> {
        Ok((*self.memo(("tags_of", t), |r, &(_, t)| {
            let mut out = Vec::new();
            for x in r.held_by(t)?.iter().copied() {
                if x != t && r.tag(x)?.is_some() {
                    out.push(x);
                }
            }
            r.sort_by_name(&mut out)?;
            Ok(out)
        })?)
        .clone())
    }

    /// What a tag holds: its subtags and its items, each by name.
    pub fn tag_contents(&self, tag: Tid) -> Result<(Vec<Tid>, Vec<Tid>)> {
        let mut subs = Vec::new();
        let mut items = Vec::new();
        for t in self.holds(tag)?.iter().copied().filter(|t| *t != tag) {
            if self.tag(t)?.is_some() {
                subs.push(t)
            } else if !self.aspects(t).is_ok_and(|a| a.is_empty()) {
                items.push(t)
            }
        }
        self.sort_by_name(&mut subs)?;
        self.sort_by_name(&mut items)?;
        Ok((subs, items))
    }

    /// When `t` last changed, as far as it keeps its history (`start_setting`): wall ms of its newest edit still listed, never
    /// ahead of now (another's clock may be).
    pub fn changed(&self, t: Tid) -> Result<Option<u64>> {
        Ok(*self.memo(("changed", t), |r, &(_, t)| {
            let mut from = osis::Start::Newest;
            loop {
                let page = r.db.history(&osis::Scope::Thing(t), from, 8)?;
                // (who holds which role is no edit)
                if let Some(c) = page.items.iter().find(|c| c.parts().any(|(_, ak, _)| *ak != GRANTS.name())) {
                    return Ok(Some(c.time.min(now()).0));
                }
                match page.items.last() {
                    Some(c) if page.more => from = osis::Start::Before(c.place),
                    _ => return Ok(None),
                }
            }
        })?)
    }

    /// Whether this node may write `t`: a facet shows one it may not without what would change it.
    pub fn may_write(&self, t: Tid) -> Result<bool> {
        Ok(*self.memo(("may write", t), |r, &(_, t)| Ok(readable(r.db.role(t))? >= Some(osis::Role::Write)))?)
    }

    fn sort_by_name(&self, v: &mut [Tid]) -> Result<()> {
        sort_by(v, |t| Ok(self.name(t)?.to_lowercase()))
    }

    /// Every tag, by name.
    pub fn all_tags(&self) -> Result<Vec<Tid>> {
        let mut out = Vec::new();
        for t in self.things()?.iter().copied() {
            if self.tag(t)?.is_some() {
                out.push(t);
            }
        }
        self.sort_by_name(&mut out)?;
        Ok(out)
    }

    /// The viewer's arrangement of `t` (`None`: its own).
    pub fn arranged(&self, t: Tid) -> Result<Option<Arrange>> {
        self.on_home(ARRANGED, t)
    }

    /// Which thing view the viewer chose for `t` (`None`: the default).
    pub fn viewed_as(&self, t: Tid) -> Result<Option<String>> {
        self.on_home(VIEWED_AS, t)
    }

    /// `key`'s entry for `t` on home.
    fn on_home<T: osis::Codec + 'static>(&self, key: osis::generated::Aspect<BTreeMap<Weak, T>>, t: Tid) -> Result<Option<T>> {
        self.db.at(self.home()?, key).path(p![Weak(t)]).get()
    }

    /// Whether `undo(t)` has something to undo; `NotUndoable` when that cannot be undone.
    pub fn can_undo(&self, t: Tid) -> Result<bool> {
        Ok(self.undo.next(&self.osis, &self.db, &osis::Scope::Thing(t), false)?.is_some())
    }

    /// "Edited 5 min ago" for `t` (its newest content commit).
    pub fn edited(&self, t: Tid) -> Result<String> {
        // a memo: what shows the label moves when the label does, not with every commit
        Ok((*self.memo(("edited", t), |r, &(_, t)| {
            Ok(match r.changed(t)? {
                Some(ms) => format!("Edited {}", r.ago(ms)?),
                None => "Keeps no history".into(),
            })
        })?)
        .clone())
    }

    // ---- favorites

    /// The favorites in order: home's list, things gone skipped, a duplicate view standing for
    /// the one `views` keeps.
    pub fn favorites(&self) -> Result<Vec<Tid>> {
        Ok((*self.memo(("favorites", ()), |r, _| r.compute_favorites())?).clone())
    }

    fn compute_favorites(&self) -> Result<Vec<Tid>> {
        let mut out: Vec<Tid> = Vec::new();
        let all = self.things()?;
        let views = self.view_map()?;
        for t in self.db.at(self.home()?, FAVORITES).get()?.unwrap_or_default() {
            let t = self.shown_as(&views, t.0)?;
            if !out.contains(&t) && all.contains(&t) {
                out.push(t);
            }
        }
        Ok(out)
    }

    pub fn is_favorite(&self, t: Tid) -> Result<bool> {
        Ok(self.favorites()?.contains(&t))
    }

    fn view_map(&self) -> Result<BTreeMap<Collection, Tid>> {
        Ok(self.collections()?.into_iter().collect())
    }

    /// The thing a favorites entry shows: a duplicate view stands for the one `views` keeps.
    fn shown_as(&self, views: &BTreeMap<Collection, Tid>, t: Tid) -> Result<Tid> {
        Ok(match (*self.collection(t)?).clone() {
            Some(v) => views.get(&v).copied().unwrap_or(t),
            None => t,
        })
    }

    // ---- the look (per account, on home)

    /// The chosen theme id (`None`: the default) and mode.
    pub fn look(&self) -> Result<(Option<String>, Mode)> {
        let home = self.home()?;
        Ok((self.db.at(home, THEME).get()?, self.db.at(home, MODE).get()?.unwrap_or(Mode::Auto)))
    }

    // ---- navigation (per-window state, the window held by home)

    /// This node's window, if it has one.
    pub fn window_opt(&self) -> Result<Option<Tid>> {
        Ok(*self.memo(("window_opt", ()), |r, _| Ok(r.on_home(WINDOWS, r.db.node_root())?.map(|w| w.0)))?)
    }

    /// The thing this window has open; `None`: home (also when it is held no more).
    pub fn opened(&self) -> Result<Option<Tid>> {
        let Some(w) = self.window_opt()? else { return Ok(None) };
        let Some(t) = self.db.at(w, OPEN).get()? else { return Ok(None) };
        Ok(Some(t.0).filter(|t| self.things().is_ok_and(|all| all.contains(t))))
    }
}

impl Data {
    /// A write of the user's, which Undo then knows of.
    pub fn write(&self) -> Write<'_> {
        self.undo.write(&self.osis)
    }
    /// `f`'s writes, in one commit.
    pub fn commit(&self, f: impl FnOnce(&mut Write<'_>) -> Result<()>) -> Result<()> {
        let mut w = self.write();
        f(&mut w)?;
        w.commit()?;
        Ok(())
    }
    /// Remembers how the viewer arranges `t`, on home: `t` need not be writable.
    pub fn set_arranged(&self, t: Tid, a: &Arrange) -> Result<()> {
        let home = self.home()?;
        self.commit(|w| w.at(home, ARRANGED).path(p![Weak(t)]).set(a))
    }
    pub fn set_viewed_as(&self, t: Tid, id: &str) -> Result<()> {
        let home = self.home()?;
        self.commit(|w| w.at(home, VIEWED_AS).path(p![Weak(t)]).set(&id.to_string()))
    }
    /// Tags `t` with `tag`: a strong in the tag's `holds.0` (a tag in a tag is nested: notes/tags.md).
    /// A strong grants nothing, so tagging shares nothing (notes/tags.md, Sharing a tag).
    pub fn add_tag(&self, t: Tid, tag: Tid) -> Result<()> {
        self.commit(|w| w.at(tag, HOLDS).add(&Strong(t)))
    }
    /// Takes `t` out of `tag` (home still holds it): every reference to it in the tag's `holds.0`.
    pub fn remove_tag(&self, t: Tid, tag: Tid) -> Result<()> {
        self.commit(|w| unhold(w, tag, t))
    }
    /// Undoes the last thing I did to `t` at this node (never someone else's change); `false` when there is none. Its
    /// creation is not undone.
    pub fn undo(&self, t: Tid) -> Result<bool> {
        Ok(self.undo.undo(&self.osis, &osis::Scope::Thing(t))?.is_some())
    }
    /// Adds `t` at the end of the favorites, or removes every entry showing it.
    pub fn toggle_favorite(&self, t: Tid) -> Result<()> {
        let home = self.home()?;
        let base = self.db.at(home, FAVORITES).get()?.unwrap_or_default();
        let mut new = Vec::with_capacity(base.len() + 1);
        if self.is_favorite(t)? {
            let views = self.view_map()?;
            for x in &base {
                if self.shown_as(&views, x.0)? != t {
                    new.push(*x);
                }
            }
        } else {
            new.extend(base.iter().copied());
            new.push(Weak(t));
        }
        self.commit(|w| w.at(home, FAVORITES).edit(&base, &new))
    }
    /// Moves the favorite at `from` to `to` (indices into `favorites()`), by a sequence move: a
    /// node removing it meanwhile wins (a move never brings back a deleted element, where
    /// delete-and-insert would). Placed before the first entry that follows it in the new order
    /// (entries of things gone stay where they are), else after the last.
    pub fn move_favorite(&self, from: usize, to: usize) -> Result<()> {
        let mut favs = self.favorites()?;
        if from >= favs.len() || to >= favs.len() || from == to {
            return Ok(());
        }
        let x = favs.remove(from);
        favs.insert(to, x);
        let views = self.view_map()?;
        let home = self.home()?;
        let list = self.db.at(home, FAVORITES).get()?.unwrap_or_default();
        let mut shown = Vec::with_capacity(list.len());
        for e in &list {
            shown.push(self.shown_as(&views, e.0)?);
        }
        // every entry showing `x` (two nodes favoriting it at once leave two): the first moves,
        // the others go in the same write, so `x` lands where it was dropped
        let at: Vec<usize> = shown.iter().enumerate().filter(|(_, t)| **t == x).map(|(k, _)| k).collect();
        let Some(&i) = at.first() else { return Ok(()) };
        // the first entry of the list that comes after `x` in the new order
        let after: Vec<Tid> = favs.iter().skip(to + 1).copied().collect();
        let rest: Vec<Tid> = shown.iter().filter(|t| **t != x).copied().collect();
        let dest = after.iter().find_map(|a| rest.iter().position(|t| t == a)).unwrap_or(rest.len());
        if dest == i && at.len() == 1 {
            return Ok(());
        }
        self.commit(|w| {
            for &j in at.iter().skip(1).rev() {
                w.at(home, FAVORITES).splice(j..j + 1, &Vec::new())?;
            }
            if dest != i {
                w.at(home, FAVORITES).move_range(i..i + 1, dest)?;
            }
            Ok(())
        })
    }
    pub fn set_theme(&self, id: &str) -> Result<()> {
        self.set_look(THEME, id.to_string())
    }
    pub fn set_mode(&self, m: Mode) -> Result<()> {
        self.set_look(MODE, m)
    }
    /// Sets `key` on home to `v`, unless it is that already.
    fn set_look<T: osis::Codec + PartialEq + 'static>(&self, key: osis::generated::Aspect<T>, v: T) -> Result<()> {
        let home = self.home()?;
        if self.db.at(home, key.clone()).get()?.as_ref() == Some(&v) {
            return Ok(());
        }
        self.commit(|w| w.at(home, key).set(&v))
    }
    /// This node's window, made on first use, held by home's `ui:windows.0` (so it
    /// syncs, and is not among the things home holds).
    pub fn window(&self) -> Result<Tid> {
        if let Some(w) = self.window_opt()? {
            return Ok(w);
        }
        let (home, me) = (self.home()?, self.me()?);
        let mut w = self.write();
        let win = w.create(me, None)?;
        w.at(home, WINDOWS).path(p![Weak(self.db.node_root())]).set(&Strong(win))?;
        w.commit()?;
        Ok(win)
    }
    /// Opens `t` in this window (`None`: home).
    pub fn set_open(&self, t: Option<Tid>) -> Result<()> {
        let win = self.window()?;
        let here = self.db.at(win, OPEN).get()?.map(|w| w.0);
        if here == t {
            return Ok(());
        }
        self.commit(|w| match t {
            Some(t) => w.at(win, OPEN).set(&Weak(t)),
            None => w.at(win, OPEN).remove(),
        })
    }
    /// A new thing the person is the admin of, held by home, with an empty `name.0` and whatever `start`
    /// writes, opened on this node.
    pub fn create_with(&self, start: impl FnOnce(&Data, &mut Write<'_>, Tid) -> Result<()>) -> Result<Tid> {
        let (home, me) = (self.home()?, self.me()?);
        let mut w = self.write();
        let t = w.create(me, None)?;
        start_setting(&mut w, t)?;
        w.at(t, NAME).set(&String::new())?;
        start(self, &mut w, t)?;
        w.at(home, HOLDS).add(&Strong(t))?;
        w.commit()?;
        self.set_open(Some(t))?;
        Ok(t)
    }
    /// A new empty note (`create_with`), opened on this node.
    pub fn create_note(&self) -> Result<Tid> {
        self.create_with(|_, _, _| Ok(()))
    }
    /// Deletes `t` as far as this account goes: every reference to it in a `holds.0` this node may
    /// write goes, so it leaves the app (and, held nowhere else, every node); goes home if it was
    /// open. Clearing its aspects is no part of it: a thing goes with its last reference.
    pub fn delete(&self, t: Tid) -> Result<()> {
        let was = self.opened()? == Some(t);
        self.commit(|w| {
            for h in self.held_by(t)?.iter().copied() {
                if self.db.role(h)? >= Some(osis::Role::Write) {
                    unhold(w, h, t)?;
                }
            }
            Ok(())
        })?;
        if was { self.set_open(None) } else { Ok(()) }
    }
}

/// In `w`, by the admin creating `t`: the setting a thing kit makes starts with, keeping what any
/// aspect replaces a day after, so Undo can write it back (without a setting nothing replaced is kept).
pub fn start_setting(w: &mut Write<'_>, t: Tid) -> Result<()> {
    let day = osis::History::AfterReplaced(std::time::Duration::from_secs(86_400));
    let entry = osis::core::RetentionEntry { history: Some(day), ..Default::default() };
    let setting = osis::core::RetentionSetting { default: Some(entry), ..Default::default() };
    w.at(t, osis::core::RETENTION).set(&setting)
}

/// The time.
pub(crate) fn now() -> osis::Time {
    osis::Time(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64))
}

/// The things a `holds.0` references by strongs.
fn strongs_in(holds: Option<BTreeSet<Ref>>) -> Vec<Tid> {
    holds.unwrap_or_default().into_iter().filter_map(|x| if let Ref::Strong(s) = x { Some(s.0) } else { None }).collect()
}

/// What a list goes by of one of its things: one that cannot be read here (it waits for a side to be chosen, or is too large)
/// counts as having nothing there, so that it stands in nobody else's way. Its own views say why (`Block::Unshown`).
fn readable<T>(r: Result<Option<T>>) -> Result<Option<T>> {
    match r {
        Err(osis::Error::Pending(_) | osis::Error::TooLarge) => Ok(None),
        r => r,
    }
}

/// Takes every reference to `t`, strong or weak, out of `by`'s `holds.0`.
pub fn unhold(w: &mut Write<'_>, by: Tid, t: Tid) -> Result<()> {
    for r in [Ref::Strong(Strong(t)), Ref::Weak(Weak(t))] {
        w.at(by, HOLDS).path::<Ref>(osis::Path::root().elem(&r)).remove()?;
    }
    Ok(())
}

/// `v` ordered by `key`, ties by tid.
pub(crate) fn sort_by<K: Ord>(v: &mut [Tid], mut key: impl FnMut(Tid) -> Result<K>) -> Result<()> {
    let mut keyed = Vec::with_capacity(v.len());
    for t in v.iter() {
        keyed.push((key(*t)?, *t));
    }
    keyed.sort();
    for (slot, (_, t)) in v.iter_mut().zip(keyed) {
        *slot = t;
    }
    Ok(())
}

/// "just now", "5 min ago", "3 h ago", "2 d ago" for an age in ms.
pub fn ago(ms: u64) -> String {
    let m = ms / 60_000;
    match m {
        0 => "just now".into(),
        1..60 => format!("{m} min ago"),
        60..1440 => format!("{} h ago", m / 60),
        _ => format!("{} d ago", m / 1440),
    }
}

/// How long the app waits to confirm a link: it runs off the UI thread, and a user is waiting.
/// Minor: at 0 every join fails, at infinity one that nobody answers waits for good.
const JOIN_WAIT: std::time::Duration = std::time::Duration::from_secs(60);

impl Data {
    /// Redeems an `osis://` link: the target, once here, so it shows in `things`. Blocks until the
    /// link is confirmed or `JOIN_WAIT` passes, which says so: nothing is left half done. A
    /// target the joiner already has a role on that is no less than the link's opens at once (`Osis::redeem`).
    pub fn redeem(&self, link: &str) -> Result<Tid> {
        let l: osis::Link = link.trim().parse().map_err(|e| osis::Error::Invalid(format!("not a link: {e}")))?;
        // home holds it, which brings it to the account's other nodes
        let home = self.home()?;
        let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().map_err(|e| osis::Error::Network(e.to_string()))?;
        rt.block_on(async { tokio::time::timeout(JOIN_WAIT, self.osis.redeem(&l, home)).await }).unwrap_or_else(|_| Err(osis::Error::Network("could not confirm this link yet; trying again is safe".into())))
    }
}
