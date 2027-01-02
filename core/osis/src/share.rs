//! Sharing, links, nodes, peers and sync (notes/api.md Roles) over role flows: each sharing call is one role commit made locally
//! (spec/permissions.md §2); calls that wait for another node are `async` (runtime-agnostic
//! futures).

use crate::error::{Error, Result};
use crate::handle::{Osis, Reads, sync_err};
use crate::read::Grant;
use osis_schema::codec::Uint;
use osis_base::{ActorId, Role, Tid, Time};
use osis_engine::flows;
use osis_schema::core_types as ct;
use std::collections::BTreeSet;

/// `f` on the engine, its grant writes allowed to leave a thing with no admin when `adminless`.
fn marked<R>(e: &mut osis_engine::Engine, adminless: bool, f: impl FnOnce(&mut osis_engine::Engine) -> R) -> R {
    match adminless {
        true => e.leaving_adminless(f),
        false => f(e),
    }
}

/// The actor this node writes `t` as: `Permission` where it may not.
pub(crate) fn writes_as(e: &osis_engine::Engine, t: Tid) -> Result<ActorId> {
    if !e.knows(&t) {
        return Err(Error::UnknownThing(t));
    }
    e.writes_as(&t).ok_or(Error::Permission { thing: t, needs: Role::Write })
}

/// What a change of a role does besides (`Osis::set_role`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RoleOpts {
    /// On a revoke: whether the actor's nodes keep a read-only copy of what it could read (`true`)
    /// or erase it (`false`). `None`: the thing's default (`core::RetentionSetting::retain_copies`). `Invalid` when a role remains.
    pub keep_copy: Option<bool>,
    /// The change may leave the thing with no admin, for good: nobody can then change its
    /// grants (`Error::LeavesNoAdmin` without it).
    pub leave_adminless: bool,
}

/// How a link made by `Osis::make_link` ends, beside by revoking its actor's role.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LinkOpts {
    /// Nobody joins by the link from this time on. A program that ignores it still can, until one of your
    /// nodes next syncs after it and ends the link.
    pub until: Option<Time>,
    /// The first redemption ends the link.
    pub single_use: bool,
}

/// As whom a link's redeemers grant themselves: what its target's grants list.
fn link_actor(l: &osis_blob::ShareLink) -> ActorId {
    osis_blob::ShareLink::actor(&l.seed).1.id()
}

fn bad(what: &str) -> impl Fn(osis_blob::Error) -> Error + '_ {
    move |e| Error::Invalid(format!("{what}: {e}"))
}

/// What `Osis::redeem` takes, by its text (`osis://link/...`): a link that shares a thing (`Osis::make_link`), by which whoever
/// holds the text can join, so hand it over as a secret; or a locator (`Osis::locator`), which says where to find a thing and
/// gives nothing. `Debug` shows nothing of it.
///
/// It names nodes to dial: the one that gave it, and those this one dials (`Net::dial`). Anyone who holds it can dial them,
/// also after it ended, and learns nothing by that.
#[derive(Clone)]
pub struct Link {
    text: String,
    of: osis_blob::Link,
}

impl Link {
    pub(crate) fn new(of: osis_blob::Link) -> Result<Link> {
        Ok(Link { text: of.to_text().map_err(bad("link"))?, of })
    }

    /// The thing the link leads to.
    pub fn target(&self) -> Tid {
        self.of.target()
    }

    /// The actor a link that shares is: `core::GRANTS` of the target lists it with the role the link gives, and revoking that
    /// ends the link. `None` for a locator.
    pub fn actor(&self) -> Option<ActorId> {
        match &self.of {
            osis_blob::Link::Share(l) => Some(link_actor(l)),
            osis_blob::Link::Locator(_) => None,
        }
    }

    /// How it ends.
    pub fn opts(&self) -> LinkOpts {
        match &self.of {
            osis_blob::Link::Share(l) => LinkOpts { until: l.until, single_use: l.single_use },
            osis_blob::Link::Locator(_) => LinkOpts::default(),
        }
    }
}

impl PartialEq for Link {
    fn eq(&self, o: &Link) -> bool {
        self.text == o.text
    }
}
impl Eq for Link {}

impl std::str::FromStr for Link {
    type Err = Error;
    fn from_str(s: &str) -> Result<Link> {
        let s = s.trim();
        Ok(Link { text: s.to_string(), of: osis_blob::Link::from_text(s).map_err(bad("link"))? })
    }
}
impl std::fmt::Display for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}
impl std::fmt::Debug for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Link(..)")
    }
}

/// `s`, where a node is to listen (`Net::listen`), checked; a `quic://` URL without a port gets `:4040` spelled out.
pub(crate) fn url(s: &str) -> Result<String> {
    let s = s.trim();
    let bad = |why: &str| Err(Error::Invalid(format!("{s:?} is nowhere to listen: {why}")));
    match s.split_once("://") {
        None | Some(("", _) | (_, "")) => return bad("it needs a scheme, as quic://0.0.0.0:4040 has"),
        Some(("unix", _)) => return bad("a node listens for this user's programs by itself"),
        _ => {}
    }
    // `#` starts an address's key
    if s.contains('#') || s.contains(char::is_whitespace) {
        return bad("no `#` or spaces");
    }
    let url = osis_transport::quic::explicit_port(s);
    if url.len() > osis_base::format::MAX_URL_BYTES {
        return bad("too long");
    }
    Ok(url)
}

/// Where a node listens, and the key it proves to be it by (`Osis::addresses`). Its text is for handing it on.
// `<url>#<key>.<name>`, key and name base64url: a node answers only who knows a name of it, and shows by it its own actor and no
// other. One without a name (`<url>#<key>`) is a node whose name this one learns otherwise, from a thing both read or a link.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Address {
    pub(crate) at: osis_blob::Address,
    pub(crate) name: Option<[u8; 32]>,
}

impl std::str::FromStr for Address {
    type Err = Error;
    /// A `quic://` URL without a port gets `:4040` spelled out, so one node has one address.
    fn from_str(s: &str) -> Result<Address> {
        let s = s.trim();
        // (a URL holds no `#`, and a key no `.`)
        let (at, name) = match s.rsplit_once('#').and_then(|(_, k)| k.split_once('.')) {
            Some((_, n)) => (s.get(..s.len() - n.len() - 1).unwrap_or_default(), Some(n)),
            None => (s, None),
        };
        let name = name.map(|n| osis_base::base64url::decode(n).and_then(|b| b.try_into().ok()).ok_or_else(|| Error::Invalid("address: malformed name".into()))).transpose()?;
        let mut a = osis_blob::address_from_text(at).map_err(bad("address"))?;
        a.url = osis_transport::quic::explicit_port(&a.url);
        if a.url.len() > osis_base::format::MAX_URL_BYTES {
            return Err(Error::Invalid(format!("address: URL over {} bytes", osis_base::format::MAX_URL_BYTES)));
        }
        Ok(Address { at: a, name })
    }
}

impl std::fmt::Display for Address {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&osis_blob::address_to_text(&self.at))?;
        self.name.map_or(Ok(()), |n| write!(f, ".{}", osis_base::base64url::encode(&n)))
    }
}

/// Whether a grant to `actor` can be written here: its keys are here (spec/permissions.md §2.4).
fn known_actor(e: &osis_engine::Engine, actor: ActorId) -> Result<()> {
    if e.grantable(&actor) { Ok(()) } else { Err(Error::UnknownActor(actor)) }
}

impl Reads {
    /// The actors of `thing`: as whom those with a role on it act. Mostly none or one (`Osis::make_actor`), more where
    /// admins each made one apart, and any of them will do. Whoever has write on `thing` writes as them, on what they are
    /// granted. Empty where this handle may not read `thing`.
    pub fn actors(&self, thing: Tid) -> Result<BTreeSet<ActorId>> {
        self.thing_read(thing, "actors", crate::port::method::ACTORS, move |r| r.actors(thing))
    }

    /// The links that still work, of those kept on a thing this node reads (`Osis::make_link`), whichever node made them: to show
    /// one again, or to end it.
    pub fn links(&self) -> Result<Vec<Link>> {
        if !self.has_store() {
            return self.forward(crate::port::method::LINKS, ());
        }
        let all = self.read_answer(|| "links".into(), crate::watch::digest, |r| {
            let all = r.v.links()?;
            Ok(all.into_iter().filter(|(a, k)| !k.until.is_some_and(|t| r.v.reached(t)) && r.v.grants(&k.target.0).contains_key(a)).map(|x| x.1).collect::<Vec<_>>())
        })?;
        let mut peers: std::collections::BTreeMap<Tid, Vec<osis_blob::DialHint>> = Default::default();
        all.into_iter().map(|k| {
            let target = k.target.0;
            let peers = match peers.get(&target) {
                Some(p) => p.clone(),
                None => peers.entry(target).or_insert(self.link_peers(target)?).clone(),
            };
            Link::new(osis_blob::Link::Share(osis_blob::ShareLink { seed: osis_crypto::Secret32::from_bytes(k.seed), target, peers, until: k.until, single_use: k.single_use }))
        }).collect()
    }

    /// The first-contact peers of a link to `target` (spec/wire.md §10): this node by its dialable key and its name for the
    /// actor it has its role on `target` as, then each node it dials by configured address (`Net::dial`) by a name it knows for that
    /// same actor, or for one with a grant of its own on `target` (a server that keeps it).
    ///
    /// Invariant (privacy): no name for any other goes with it. Whoever knows a name is shown its actor: these are on `target`'s
    /// grants, which its readers see, and the name another node of the account goes by would show that node's actor.
    fn link_peers(&self, target: Tid) -> Result<Vec<osis_blob::DialHint>> {
        self.locked(|l| {
            let own = l.secret.public_key();
            let dial: Vec<_> = l.node.config().dial.iter().map(|(n, a)| (*n, n.and_then(|n| l.node.shown_by(&n)), a.clone())).collect();
            let e = l.engine();
            if !e.knows(&target) {
                return Err(Error::UnknownThing(target));
            }
            let names = e.names();
            let served = e.served(&target);
            let of = |a: &ActorId| names.iter().find(|n| n.0 == *a).map(|n| n.1);
            let best = served.iter().filter_map(|(a, r)| Some((*r, of(a.actor())?))).max().map(|x| x.1);
            let Some(name) = e.name_on(&target).or(best) else {
                // one that has it as the public alone tells nobody so: the nodes the thing itself names
                e.role_on(&target).ok_or(Error::Permission { thing: target, needs: Role::Read })?;
                return Ok(e.dial_peers(&osis_engine::sync::Unit::Thing(target))?.to_vec());
            };
            let mut known = Vec::new();
            if !dial.is_empty() {
                let listing: Vec<Tid> = e.core.ix.aspect_things.get(&crate::read::ak_of(&ct::DIAL)?).into_iter().flatten().copied().collect();
                for t in listing.into_iter().filter(|t| e.name_on(t) == Some(name)).collect::<Vec<_>>() {
                    known.extend(e.dial_peers(&osis_engine::sync::Unit::Thing(t))?.iter().map(|h| (h.dialable, h.name)));
                }
            }
            let dial: Vec<([u8; 32], osis_blob::Address)> = dial.into_iter().filter_map(|(n, shown, a)| {
                let granted = n.filter(|_| shown.is_some_and(|x| served.keys().any(|s| *s.actor() == x)));
                Some((granted.or_else(|| known.iter().find(|k| k.0 == a.key).map(|k| k.1))?, a))
            }).collect();
            Ok(osis_blob::link_peers(name, own, &[], &dial))
        })
    }

    /// Whether `actor` is known here, so that `Osis::set_role` can give it a role (which says what makes it known). Watch
    /// this to wait for one.
    pub fn knows(&self, actor: ActorId) -> Result<bool> {
        if !self.has_store() {
            return self.forward(crate::port::method::KNOWS, (actor,));
        }
        self.read_answer(|| format!("knows {actor}"), crate::watch::digest, move |r| Ok(r.v.grantable(&actor)))
    }
}

impl Osis {
    /// Makes `actor`'s role on `thing` this one: adds the actor, raises, lowers or changes its role, or with `None` revokes it.
    /// Each field of `grant` becomes as given; to keep one, give what `core::GRANTS` reads. What is so already writes nothing.
    ///
    /// Nothing tells the actor: hand it a `locator`, or reference `thing` from a thing it syncs already. To share with those
    /// with a role on a thing, grant that thing's actor (`actors`, `make_actor`).
    ///
    /// Needs admin on `thing`, or, to add an actor, `may_grant` with a role of at
    /// least the one given, and write behind the actor that has it; else `Permission`. Whoever is admin behind `actor` may
    /// revoke its role too: so one leaves a thing. To be given a role an actor has to be known here, else
    /// `UnknownActor`: one with a role on something this node reads, as one is that joined by a link (`knows`).
    ///
    /// Lowering or revoking a role writes at once and waits for nothing. Of the actor's work by it,
    /// what this node or any other writer had received by then stays. What had reached none of them
    /// (written offline, or received by nodes alone that may not write `thing`) is undone, and a new grant
    /// brings none of it back. To keep more, wait first until the thing is synced (`status`), for
    /// as long as you care to, and revoke anyway. One that gives up its own role is shut out of what is written from when
    /// somebody else next writes.
    ///
    /// It changes `actor`'s own grant and no other: who acts as another actor with a role on `thing` too keeps that one.
    /// To end a link revoke its actor's role (`Link::actor`): nobody joins by it from then on, and those who did keep theirs.
    /// Revoking one who joined by a link that still works, or lowering it below the role the link gives, ends the link in the
    /// same commit, as it may have kept the link's text. The link's other joiners stay as they are. Who was given the link and
    /// has not joined needs a new one. That an actor is a link is known only where its link is listed (`links`): elsewhere the link
    /// goes on, and who joined by it may join again. So may an admin that is lowered, by what it let in while it was one (a link of
    /// its own, another actor): look through `grants`, and revoke what should not be there.
    ///
    /// A writer that runs an altered osis can lock the others out of what is written from then on (`SyncState::Stranded` names
    /// it). Revoking it, or lowering it below write, lets them in again. While another such writer stays, nothing can be written
    /// on the thing here until that one lets this node in or is revoked too.
    ///
    /// `ActorId::PUBLIC` is the public: what it is granted everybody has, and what they do by that is done as it, so nobody can
    /// tell who. What a stranger can do then:
    /// - read, or sync: nothing to `thing`. Everybody reads it.
    /// - write: change anything in it, and purge what others wrote as the public.
    /// - `may_grant`: let in whom it likes, up to that role. Each stays until its own grant is revoked.
    /// - admin: everything, taking every role from everybody else included. This is for good: after a revoke anybody may still
    ///   fork `thing` for whoever comes to it new. The remedy is a new thing.
    ///
    /// On a thing with an actor, everybody acts as that actor too, up to the role.
    ///
    /// `LeavesNoAdmin` where `thing` would have no admin left, unless
    /// `RoleOpts::leave_adminless` says it is meant: nobody can then change its grants or
    /// destroy it, and its actors keep their roles. A client only leaves (`None` for its own actor): all else is `Invalid`.
    pub fn set_role(&self, thing: Tid, actor: ActorId, grant: Option<Grant>, o: RoleOpts) -> Result<()> {
        if !self.has_store() {
            return self.forward(crate::port::method::SET_ROLE, (thing, actor, grant, o));
        }
        let own = actor == self.actor();
        // the flows below run with the node's authority: a client ends only its own role
        if self.acting.is_some() && (grant.is_some() || !own) {
            return Err(Error::Invalid("a client changes no role but to give up its own".into()));
        }
        if grant.is_some() && o.keep_copy.is_some() {
            return Err(Error::Invalid("keep_copy is for revoking a role: there is no copy to keep while a role remains".into()));
        }
        if !self.has_record(thing) {
            return Err(Error::UnknownThing(thing));
        }
        let reads = self.acting.is_some() || self.role(thing)? >= Some(Role::Read);
        self.engine(|e| match grant {
            Some(g) if reads => give(e, thing, actor, g, o),
            None => revoke(e, thing, actor, own, reads, o),
            _ => Err(Error::Permission { thing, needs: Role::Admin }),
        })
    }

    /// Makes a share link to `target` with `role` (read or above: `Invalid` below). Anyone
    /// holding the link can redeem it until `until` or until its role is revoked (`set_role`). It is kept on `kept_on`, a thing this node has admin on
    /// (`Permission` otherwise): every node that reads `kept_on` lists it (`links`), and any of them with admin on `target` ends
    /// it (`set_role`). Whoever joins by it has a grant on `target` of their own. Others with a role on `target` see the link
    /// as one more actor.
    pub fn make_link(&self, target: Tid, role: Role, kept_on: Tid, opts: LinkOpts) -> Result<Link> {
        if !self.has_store() {
            return self.forward(crate::port::method::MAKE_LINK, (target, role, kept_on, opts.until, opts.single_use));
        }
        let peers = self.link_peers(target)?;
        let spec = flows::LinkSpec { target, role, until: opts.until.map(|t| osis_base::Time(t.0)), peers, single_use: opts.single_use };
        Link::new(osis_blob::Link::Share(self.engine(|e| e.create_link(&kept_on, &spec))?.0))
    }

    /// A locator of `target`: a link that holds no secret and grants nothing, naming `target` and
    /// the nodes `make_link`'s would. Whoever holds it can `redeem` it and reach `target` there if it may: everyone while
    /// the public reads it (`set_role` of `ActorId::PUBLIC`), and an actor of a role on it (an account's
    /// new node, a grantee told of its grant) at any node reading it. `UnknownThing` while `target` is not here.
    pub fn locator(&self, target: Tid) -> Result<Link> {
        if !self.has_store() {
            return self.forward(crate::port::method::LOCATOR, (target,));
        }
        let peers = self.link_peers(target)?;
        let link = self.engine(|e| e.locator(&target, peers));
        Link::new(osis_blob::Link::Locator(link.ok_or(Error::UnknownThing(target))?))
    }

    /// Gives `thing` an actor: grant that one a role on another thing, and everyone with a role on `thing`
    /// has it there, up to their own role on `thing`. Others see the actor, and never who is behind it. Needs admin on
    /// `thing`. One that has an actor already gets another: ask `actors` first.
    pub fn make_actor(&self, thing: Tid) -> Result<ActorId> {
        if !self.has_store() {
            return self.forward(crate::port::method::MAKE_ACTOR, (thing,));
        }
        Ok(self.engine(|e| e.make_actor(&thing))?.0)
    }

    /// Comes to the thing `link` leads to, holds it here, and returns it.
    ///
    /// `held_from`, a thing this node writes (its `node_root()` is one), references it in its `core::HOLDS` from then on. Whom this
    /// node writes `held_from` as is given the role of a link that shares; where that one has as much already, or the link ended
    /// and it has a role, this returns at once. A locator gives none: the thing is held once a node that has it finds that this one
    /// may read it, or keep it.
    ///
    /// Waits for a node the link names, for about an hour from the first call, and then fails `Network`: redeem it again to go on
    /// trying. A call that is dropped goes on trying by itself as long. `Invalid` where the link has ended.
    pub async fn redeem(&self, link: &Link, held_from: Tid) -> Result<Tid> {
        if !self.has_store() {
            return self.remote_wait(crate::port::method::REDEEM, (link.clone(), held_from))?.await;
        }
        self.redeeming(link, held_from)?.await
    }

    /// `redeem` here, as a future holding nothing of the node (the port runs it for a main
    /// session).
    pub(crate) fn redeeming(&self, link: &Link, held_from: Tid) -> Result<impl std::future::Future<Output = Result<Tid>> + Send + 'static> {
        let link = link.of.clone();
        let target = link.target();
        let joiner = self.engine(|e| writes_as(e, held_from))?;
        let mut started = false;
        // a locator is redeemed whatever this node reaches, since its redeem writes the joiner's strong
        // (spec/links.md §5)
        let locator = matches!(link, osis_blob::Link::Locator(_));
        Ok(self.waiting(move |db| {
            if locator && let Some(e) = redeem_started(db, &link, held_from, &mut started) {
                return Some(e);
            }
            let reached = db.engine(|e| {
                let given = match &link {
                    osis_blob::Link::Share(l) => gives_no_more(e, l, joiner),
                    osis_blob::Link::Locator(_) => true,
                };
                given && e.core.exists(&target) && e.node_role(&target).is_some()
            });
            if reached {
                return Some(Ok(target));
            }
            redeem_started(db, &link, held_from, &mut started).or_else(|| redeem_over(db, &link))
        }))
    }
}

/// `Osis::set_role` to a role.
fn give(e: &mut osis_engine::Engine, thing: Tid, actor: ActorId, g: Grant, o: RoleOpts) -> Result<()> {
    let cur = e.grants(&thing).remove(&actor).map(|c| ct::Grant { role: c.role, may_grant: c.may_grant, floor: c.floor.map(Uint::capped) });
    if !g.history && cur.as_ref().is_some_and(|c| c.floor.is_none()) {
        return Err(Error::Invalid(format!("{actor} already reads what was written on {thing} before: showing it is never undone")));
    }
    let to = ct::Grant { role: g.role, may_grant: g.may_grant, floor: cur.as_ref().and_then(|c| c.floor).filter(|_| !g.history) };
    match cur {
        Some(c) if c == to => return Ok(()),
        Some(c) if to.role < c.role => {
            // the floor as it was: showing what came before is a grant, below
            let lower = flows::Lowering { actor, new: Some(ct::Grant { floor: c.floor, ..to }), retain: None };
            lower_joiner(e, thing, lower, o)?;
            if c.floor != to.floor {
                e.grant(&thing, actor, &to)?;
            }
        }
        _ => {
            known_actor(e, actor)?;
            match cur {
                None if !g.history => e.grant_with(&thing, actor, &to, flows::grants::History::None)?,
                _ => e.grant(&thing, actor, &to)?,
            };
        }
    }
    Ok(())
}

/// `Osis::set_role` to none. `own`: the actor is who asks. `reads`: whoever asks is shown the grants.
///
/// Invariant (security): a link whose text may be kept by whoever goes ends with them (spec/links.md §4).
fn revoke(e: &mut osis_engine::Engine, thing: Tid, actor: ActorId, own: bool, reads: bool, o: RoleOpts) -> Result<()> {
    // a node keeping the thing in a blind store is not shown its grants, and leaves too
    let has = e.grants(&thing).contains_key(&actor);
    if own || e.may_revoke(&thing, actor)? == Some(flows::Revoke::SelfRevoke) {
        if has {
            marked(e, o.leave_adminless, |e| e.leave(&thing, actor, o.keep_copy))?;
        }
        return Ok(());
    }
    // with no grants shown, "no role to take away" would be a guess
    if !reads {
        return Err(Error::Permission { thing, needs: Role::Admin });
    }
    if e.held_links()?.iter().any(|h| h.l == actor && h.target == thing) {
        e.end_link(&actor)?;
        return Ok(());
    }
    // none here, but another side of a fork gives it a role: this ends that everywhere
    if !has && !e.may_have(&thing, &actor, Role::Sync) {
        return Ok(());
    }
    lower_joiner(e, thing, flows::Lowering { actor, new: None, retain: o.keep_copy }, o)
}

/// Lowers or revokes an actor on `thing`, and ends each link it joined by that gives more than is left to it.
///
/// Invariant (security): who joined by a link may have kept its text, so what an admin takes from them no link gives back
/// (spec/links.md §3). Who gives up a role of its own takes nothing from anybody, and ends none.
fn lower_joiner(e: &mut osis_engine::Engine, thing: Tid, d: flows::Lowering, o: RoleOpts) -> Result<()> {
    let mut links = match e.may_revoke(&thing, d.actor)? {
        Some(flows::Revoke::SelfRevoke) => Vec::new(),
        _ => joined_by(e, thing, d.actor, d.new.as_ref().map(|g| g.role))?,
    };
    let last = links.pop();
    for l in links {
        e.end_link(&l)?;
    }
    marked(e, o.leave_adminless, |e| match last {
        Some(l) => e.lower_joiner(&l, d),
        None => e.lower(&thing, &d),
    })?;
    Ok(())
}

/// Whether `l` gives `joiner` no more than it has: it reads the target, and no lower than the link gives.
fn gives_no_more(e: &osis_engine::Engine, l: &osis_blob::ShareLink, joiner: ActorId) -> bool {
    let on = e.grants(&l.target);
    let role = |a: &ActorId| on.get(a).map(|g| g.role);
    role(&joiner) >= Some(Role::Read) && role(&joiner) >= role(&link_actor(l))
}

/// The links that work still, give more than `left`, and that `actor` ever had a grant on `t` by, where this node has their seed:
/// whatever it was granted since, it may have kept their text.
fn joined_by(e: &mut osis_engine::Engine, t: Tid, actor: ActorId, left: Option<Role>) -> osis_engine::Result<Vec<ActorId>> {
    let by: BTreeSet<ActorId> = e.core.ix.held.grants_on(&t).filter(|g| g.ops.iter().any(|(_, o)| o.actor == actor && o.value.is_some())).map(|g| g.author).collect();
    let on = e.grants(&t);
    // (one whose own grant is gone may still sign joins as from before, at whatever it gave)
    let more = |a: &ActorId| on.get(a).is_none_or(|g| Some(g.role) > left);
    let mut out = Vec::new();
    for l in e.held_links()?.iter().filter(|h| h.target == t && h.l != actor).map(|h| h.l).collect::<BTreeSet<_>>() {
        if e.link_adders(&l)?.is_some_and(|(_, adders)| !adders.is_disjoint(&by) && adders.iter().any(more)) {
            out.push(l);
        }
    }
    Ok(out)
}

/// Starts redeeming `link` for `held_from` on a redeem's first check: an error when the node can never
/// redeem it.
fn redeem_started<R>(db: &Osis, link: &osis_blob::Link, held_from: Tid, started: &mut bool) -> Option<Result<R>> {
    if std::mem::replace(started, true) {
        return None;
    }
    let w = db.locked(|l| {
        // (a close takes this lock too: `Osis::close`)
        if matches!(&*crate::watch::lock(&db.inner.shown), Err(Error::Closed)) {
            return Err(Error::Closed);
        }
        let w = l.node.redeem(link, held_from).map_err(sync_err);
        l.handle(osis_sync::Input::Wrote);
        w
    });
    match w {
        Ok(osis_sync::types::Waiting::Never(why)) => Some(Err(Error::Invalid(format!("link: {why}")))),
        Ok(_) => None,
        Err(e) => Some(Err(e)),
    }
}

/// A redeem with no role on its target yet whose node stopped
/// redeeming the link: it ended (`Invalid`), or the sharer never answered within the node's
/// follow time (`Network`, `osis_sync::types::FOLLOW_LINK_MS`). `None` while it is redeemed.
fn redeem_over<R>(db: &Osis, link: &osis_blob::Link) -> Option<Result<R>> {
    if db.locked(|l| l.node.redeeming(link)) {
        return None;
    }
    let ended = match link {
        osis_blob::Link::Share(l) => db.engine(|e| e.link_ended(l)),
        osis_blob::Link::Locator(_) => false,
    };
    Some(Err(if ended {
        Error::Invalid("link: the link has ended".into())
    } else {
        Error::Network("link: no node answered".into())
    }))
}
