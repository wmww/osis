//! Sharing, links, nodes, peers and sync (notes/api.md Sharing and roles, Sync
//! configuration and status) over role flows: each sharing call is one role commit made locally
//! (spec/permissions.md §2); calls that wait for another node are `async` (runtime-agnostic
//! futures).

use crate::error::{Error, Result};
use crate::handle::{Osis, ReadOnly};
use osis_base::{Role, Tid, Time};
use osis_engine::flows;
use osis_schema::core_types as ct;
use std::collections::BTreeSet;

/// What a grant's actor may grant others, and what it reads of what was written before it (`Osis::grant`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GrantOpts {
    /// The actor may add new actors, up to its own role.
    pub may_grant: bool,
    /// What the actor reads of what was written before its first grant.
    pub reads: Reads,
}

/// What a grant's actor reads of what was written on the thing before its first grant
/// (`GrantOpts::reads`). Showing it is never undone: an actor that has read it keeps it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reads {
    /// As the actor reads now; a new actor reads everything.
    #[default]
    Kept,
    /// From the actor's first grant on: it reads the thing's current values as they stand at the
    /// grant, then every write after it, but no commit from before: no earlier version, no past
    /// fire of a signal (a chat's past messages), no listed history, on any of its nodes nor
    /// through anyone it grants. A shared document shows its text, not the edits that made it.
    /// A value with an expiry written before reads absent to it. A new actor's, or one already
    /// granted so (`Grant::from_now`); `Invalid` on an actor that reads what came before. Needs
    /// admin.
    FromNow,
    /// Everything, also for an actor granted `FromNow`, which it shows what came before.
    All,
}

/// `f` on the engine, its grant writes allowed to leave a thing with no admin when `adminless`.
fn marked<R>(e: &mut osis_engine::Engine, adminless: bool, f: impl FnOnce(&mut osis_engine::Engine) -> R) -> R {
    match adminless {
        true => e.leaving_adminless(f),
        false => f(e),
    }
}

/// `err`, a thing that is no actor told with its own (`Error::NotActor`).
pub(crate) fn no_actor(e: &osis_engine::Engine, err: osis_engine::Error) -> Error {
    match err {
        osis_engine::Error::NotActor(t) => Error::NotActor { tid: t, actor: e.actors_of(&t).first().copied() },
        err => err.into(),
    }
}

/// The actor this node writes `t` as: `Permission` where it may not.
pub(crate) fn writes_as(e: &osis_engine::Engine, t: Tid) -> Result<Tid> {
    if !e.knows(&t) {
        return Err(Error::UnknownThing { tid: t });
    }
    e.writes_as(&t).ok_or(Error::Permission { tid: t, needs: Role::Write })
}

/// Refuses where this node may not end `actor`'s grant on `t` for `Osis::leave`.
fn leave_allowed(e: &mut osis_engine::Engine, actor: Tid, t: Tid, own: bool) -> Result<()> {
    match e.may_revoke(&t, actor)? {
        Some(flows::Revoke::Explicit) if !own => Err(Error::Invalid(format!("this node is an admin of {t}: use set_role"))),
        None if !own => Err(Error::Permission { tid: actor, needs: Role::Admin }),
        _ => Ok(()),
    }
}

/// How `Osis::set_role` takes a role away.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SetRoleOpts {
    /// On revoke: whether the actor's nodes retain a read-only copy of what it could read (`true`)
    /// or erase it (`false`). `None`: the thing's default (`core::RetentionSetting::retain_copies`). `Invalid` when a role remains.
    pub retain_copy: Option<bool>,
    /// The change may leave the thing with no admin, for good: nobody can then change its
    /// grants (`Error::LeavesNoAdmin` without it).
    pub leave_adminless: bool,
}

/// How a link made by `Osis::make_link` ends. The link names the node that made it (by its key),
/// and the nodes it dials by `Config::dial`, so a redeemer reaches the thing at any of them that
/// holds the link's thing: anyone holding the link can dial them, also after the link ends (this
/// node until `Osis::rotate_peer_address`); dialing opens nothing the link no longer grants.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LinkOpts {
    /// Nobody joins by the link from this time on. A program that ignores it still can, until one of your
    /// nodes next syncs after it and ends the link.
    pub until: Option<Time>,
    /// The first redemption ends the link.
    pub single_use: bool,
}

/// Names a link (`LinkInfo::id`, `Osis::end_link`). Its text form is what `FromStr` reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LinkId(pub(crate) Tid);

impl LinkId {
    /// The link as `Osis::grants` of its target lists it.
    pub fn actor(&self) -> Tid {
        self.0
    }
}

impl std::fmt::Display for LinkId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0.to_uri())
    }
}

impl std::str::FromStr for LinkId {
    type Err = Error;
    fn from_str(s: &str) -> Result<LinkId> {
        s.trim().parse().map(LinkId).map_err(|_| Error::Invalid(format!("no link id: {s}")))
    }
}

/// A link that works (`Osis::links`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkInfo {
    /// What `end_link` takes.
    pub id: LinkId,
    /// The thing it shares.
    pub target: Tid,
    /// The role it gives now.
    pub role: Role,
    /// When it expires.
    pub until: Option<Time>,
    /// The first redemption ends it.
    pub single_use: bool,
}

/// As whom a link's redeemers grant themselves: what its target's grants list.
fn link_actor(l: &osis_blob::ShareLink) -> Tid {
    osis_blob::ShareLink::actor(&l.seed).1.tid()
}

fn bad(what: &str) -> impl Fn(osis_blob::Error) -> Error + '_ {
    move |e| Error::Invalid(format!("{what}: {e}"))
}

/// A link (`osis://link/...`) that `Osis::redeem` takes: a share link (`Osis::make_link`),
/// which whoever holds this text can redeem, so hand it over as a secret; or a locator
/// (`Osis::locator`), which names a thing and where to find it and grants nothing. Checked when
/// parsed, redacted in `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct Link(pub(crate) String);
impl Link {
    pub(crate) fn parse(&self) -> Result<osis_blob::Link> {
        osis_blob::Link::from_text(&self.0).map_err(bad("link"))
    }
}
impl std::str::FromStr for Link {
    type Err = Error;
    fn from_str(s: &str) -> Result<Link> {
        let s = s.trim();
        osis_blob::Link::from_text(s).map_err(bad("link"))?;
        Ok(Link(s.to_string()))
    }
}
impl std::fmt::Display for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::fmt::Debug for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Link(..)")
    }
}
impl Link {
    /// The thing the link leads to.
    pub fn target(&self) -> Result<Tid> {
        Ok(self.parse()?.target())
    }

    /// The share link's id (`end_link`). `Invalid` for
    /// a locator, which names no link of its own.
    pub fn id(&self) -> Result<LinkId> {
        match self.parse()? {
            osis_blob::Link::Share(l) => Ok(LinkId(link_actor(&l))),
            osis_blob::Link::Locator(_) => Err(Error::Invalid("a locator has no link id".into())),
        }
    }
}

/// A transport URL, such as `quic://example.org:4040`: where something listens or is dialed.
/// `FromStr` checks it; a `quic://` URL without a port gets `:4040` spelled out.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Url(pub(crate) String);

impl std::str::FromStr for Url {
    type Err = Error;
    fn from_str(s: &str) -> Result<Url> {
        let s = s.trim();
        let bad = |why: &str| Err(Error::Invalid(format!("URL {s:?}: {why}")));
        if s.split_once("://").is_none_or(|(scheme, rest)| scheme.is_empty() || rest.is_empty()) {
            return bad("needs scheme://");
        }
        // `#` starts an address's key
        if s.contains('#') || s.contains(char::is_whitespace) {
            return bad("no `#` or spaces");
        }
        let url = osis_transport::quic::explicit_port(s);
        if url.len() > osis_base::format::MAX_URL_BYTES {
            return bad("too long");
        }
        Ok(Url(url))
    }
}

impl std::fmt::Display for Url {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// How to reach a node: a transport URL, the node's key and the name it goes by there (`<url>#<key>.<name>`, both
/// base64url). A node answers only who knows a name of it, and shows by it its node root and no other actor. One without a name
/// (`<url>#<key>`) is a node whose name this one learns otherwise, from a thing both read or a link.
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

impl Address {
    /// Where to dial.
    pub fn url(&self) -> Url {
        Url(self.at.url.clone())
    }

    /// The node's key, which it proves when dialed.
    pub fn key(&self) -> [u8; 32] {
        self.at.key
    }
}

/// Whether a grant to `actor` can be written here: `NotActor` where it is known and is none, `UnknownThing` while its
/// keys are not here (spec/permissions.md §2.4).
fn known_actor(e: &osis_engine::Engine, actor: Tid) -> Result<()> {
    match actor.is_public() || e.grantable(&actor) {
        true => Ok(()),
        false if e.knows(&actor) => Err(no_actor(e, osis_engine::Error::NotActor(actor))),
        false => Err(Error::UnknownThing { tid: actor }),
    }
}

impl ReadOnly {
    /// The actors of `thing`: as whom those with a role on it act. Mostly none or one (`Osis::make_actor`), more where
    /// admins each made one apart, and any of them will do. Whoever has write on `thing` writes as them, on what they are
    /// granted. Empty where this handle may not read `thing`. A node root is its own.
    pub fn actors(&self, thing: Tid) -> Result<BTreeSet<Tid>> {
        self.thing_read(thing, "actors", crate::port::method::ACTORS, crate::watch::Filter::Due(crate::watch::Watch::RoleGraph), move |r| r.actors(thing))
    }
}

impl Osis {
    /// Grants `actor` `role` on `target`: adds an actor, raises its role, or changes its
    /// `may_grant` (left out of `opts`, it goes, as a lowered role does: `set_role`). It never
    /// lowers a role: one below the actor's present role is `Invalid` and takes `set_role`.
    ///
    /// `set_role` also adds and raises. The overlap is on purpose: `grant` is the call that takes no
    /// role away, and the only one that sets `may_grant`.
    ///
    /// Nothing tells the actor of its grant: hand it a `locator`, or reference `target` from a
    /// thing it syncs already.
    ///
    /// `Tid::PUBLIC` makes `target` public: everyone may read it, at any node holding it, with
    /// what it holds by a strong. Read at most, no `may_grant` (`Invalid`). `set_role(target,
    /// Tid::PUBLIC, None, ..)` makes it private again, for what is written from then on.
    ///
    /// Needs admin on `target`, or for an actor with no grant yet `may_grant` with a role of at
    /// least `role`; else `Permission`. `actor` is an actor's tid, as `grants` lists it: `NotActor` for any other
    /// thing (`actors` names a thing's). It has to be known here, else `UnknownThing`: an actor with a role on something
    /// this node reads, as one is that joined by a link. `wait_known` waits for one on its way. To share with many, grant one
    /// actor and give them roles on its thing.
    /// `Unsupported` on a client with a thing of its own.
    pub fn grant(&self, target: Tid, actor: Tid, role: Role, opts: GrantOpts) -> Result<()> {
        if !self.has_store() {
            return self.forward(crate::port::method::GRANT, (target, actor, role, opts));
        }
        if !self.has_record(target) {
            return Err(Error::UnknownThing { tid: target });
        }
        self.locked(|l| {
            let e = l.engine();
            known_actor(e, actor)?;
            let cur = e.grants(&target).remove(&actor);
            if cur.is_some_and(|x| role < x.role) {
                return Err(Error::Invalid("a lower role takes set_role".into()));
            }
            let new = ct::Grant { role, may_grant: opts.may_grant, floor: None };
            match (opts.reads, cur.map(|x| x.floor)) {
                (Reads::FromNow, None) => e.grant_with(&target, actor, &new, flows::grants::History::None).map_err(Error::from),
                (Reads::FromNow, Some(None)) => Err(Error::Invalid(format!("{actor} already reads what was written on {target} before"))),
                // a change keeps the floor: still from its first grant on
                (Reads::FromNow | Reads::Kept, Some(floor)) => e.grant(&target, actor, &ct::Grant { floor, ..new }).map_err(Error::from),
                (Reads::Kept | Reads::All, _) => e.grant(&target, actor, &new).map_err(Error::from),
            }
        })?;
        Ok(())
    }

    /// Makes `actor`'s role on `target` this one: raises, lowers, or with `None` revokes it. The
    /// usual way to change a role. One that does not change writes nothing. An actor with none gets
    /// a `grant` with default options; with `None` nothing is written, unless another side of a fork
    /// gives it a role, which this ends for every node. `may_grant` stays as it is: `grant` sets it.
    ///
    /// Lowering or revoking a role writes at once and waits for nothing. Of the actor's work by it,
    /// what this node or any other writer had received by then stays. What had reached none of them
    /// (written offline, or received by readers and blind stores alone) is undone, and a new grant
    /// brings none of it back. To keep more, call `wait_synced(SyncScope::Thing(target))` first,
    /// under your runtime's timeout, and revoke anyway when it times out or fails.
    ///
    /// It changes `actor`'s own grant and no other: who acts as another actor with a role on `target` too keeps that one.
    /// Revoking one who joined by a link that still works ends the link in the same commit, as it may have kept the link's
    /// text; the link's other joiners stay.
    ///
    /// A writer that changed the keys so that only it can read locks the others out; revoking it,
    /// or lowering it below write, recovers. Without the keys made by a writer that stays, the role
    /// is lowered all the same, and nothing is written on the thing here until that writer changes
    /// them or is revoked too.
    ///
    /// `LeavesNoAdmin` where `target` would have no admin left, unless
    /// `SetRoleOpts::leave_adminless` says it is meant: nobody can then change its grants or
    /// destroy it, and its actors keep their roles. `SetRoleOpts::retain_copy` with a role is
    /// `Invalid`. `UnknownThing` while `target` is not known here, `Permission` where this node may
    /// not read it, `Unsupported` on a client with a thing of its own.
    pub fn set_role(&self, target: Tid, actor: Tid, role: Option<Role>, o: SetRoleOpts) -> Result<()> {
        if !self.has_store() {
            return self.forward(crate::port::method::SET_ROLE, (target, actor, role, o));
        }
        if role.is_some() && o.retain_copy.is_some() {
            return Err(Error::Invalid("retain_copy is for revoking a role: there is no copy to retain while a role remains".into()));
        }
        // with no grants shown, "no role to take away" would be a guess
        if !self.has_record(target) {
            return Err(Error::UnknownThing { tid: target });
        }
        if self.role_on(target)? < Some(Role::Read) {
            return Err(Error::Permission { tid: target, needs: Role::Admin });
        }
        match (self.grants(target)?.get(&actor).copied(), role) {
            (Some(cur), Some(r)) if r == cur.role => Ok(()),
            (Some(cur), Some(r)) if r > cur.role => self.grant(target, actor, r, GrantOpts { may_grant: cur.may_grant, reads: Reads::Kept }),
            (Some(_), _) => self.lower(target, actor, role, o),
            (None, Some(r)) => self.grant(target, actor, r, GrantOpts::default()),
            // revoked here, but another side of a fork gives it a role: this ends that everywhere
            (None, None) if self.engine(|e| e.may_have(&target, &actor, Role::Sync)) => self.lower(target, actor, None, o),
            (None, None) => Ok(()),
        }
    }

    /// Lowers or revokes the grant of `m` on `t`: the lowering with this node's list and the
    /// target's rotation, in one commit (spec/permissions.md §2, spec/keys.md §5 When, spec/validity.md §1.7 Words).
    fn lower(&self, t: Tid, m: Tid, role: Option<Role>, o: SetRoleOpts) -> Result<()> {
        self.engine(|e| {
            let new = match role {
                Some(role) => {
                    let cur = e.grants(&t).remove(&m).ok_or(Error::Invalid(format!("{m} holds no role on {t}")))?;
                    Some(ct::Grant { role, may_grant: cur.may_grant, floor: cur.floor })
                }
                None => None,
            };
            // whoever joined by a link that works still may join by it again, so that ends with it (spec/links.md §4)
            let link = if new.is_none() { joined_by(e, t, m)? } else { None };
            Ok::<_, Error>(marked(e, o.leave_adminless, |e| match link {
                Some(l) => e.revoke_joiner(&l, m, o.retain_copy),
                None => e.lower(&t, &flows::Lowering { actor: m, new, retain: o.retain_copy }),
            })?)
        })?;
        Ok(())
    }

    /// Ends `actor`'s grant on `target`, as itself: `author()`, or another actor this node is an admin behind (as when an
    /// organization's admin drops a thing that was shared with it). The keys change when the target's next writer or
    /// admin writes, or at once when this node is an admin of `target` by another actor. With no such grant it
    /// writes nothing; `UnknownThing` while `target` is not known here.
    ///
    /// `Invalid` for another actor when this node is an admin of `target`: taking that role away is `set_role`'s.
    /// `Permission` when this node is no admin behind `actor`; on a client with a thing of its
    /// own, for any `actor` but its own. `LeavesNoAdmin` when `actor` is the last admin
    /// of `target` (`SetRoleOpts::leave_adminless` means it).
    pub fn leave(&self, actor: Tid, target: Tid, o: SetRoleOpts) -> Result<()> {
        if !self.has_store() {
            return self.forward(crate::port::method::LEAVE, (actor, target, o));
        }
        let own = actor == self.author();
        // the flow below runs with the node's authority: a client ends only its own role
        if self.acting.is_some() && !own {
            return Err(Error::Permission { tid: actor, needs: Role::Admin });
        }
        if !self.has_record(target) {
            return Err(Error::UnknownThing { tid: target });
        }
        // the grants as held: they are not shown to a node keeping the target in a blind store, which leaves too
        if !self.engine(|e| e.grants(&target).contains_key(&actor)) {
            return Ok(());
        }
        self.engine(|e| leave_allowed(e, actor, target, own))?;
        if o.retain_copy.is_some() {
            return self.lower(target, actor, None, o);
        }
        self.engine(|e| marked(e, o.leave_adminless, |e| e.leave(&target, actor)))?;
        Ok(())
    }

    /// The things this node retains a read-only copy of after being revoked from them (for a client
    /// with a thing of its own, those it reads). A copy reads as before, and nothing syncs or writes it.
    /// `drop_retained_copy` erases one.
    pub fn retained_copies(&self) -> Result<Vec<Tid>> {
        if !self.has_store() {
            return self.forward(crate::port::method::RETAINED_COPIES, ());
        }
        Ok(self.engine(|e| {
            let mut v = e.kept_copies();
            // acting as a thing: the copies it reads
            if let Some(a) = self.acting {
                v.retain(|x| e.copy_readable_by(&a, x));
            }
            v
        }))
    }

    /// Erases the retained copy of `thing`, and what only it retained: its disk space is this user's.
    pub fn drop_retained_copy(&self, thing: Tid) -> Result<()> {
        if !self.has_store() {
            return self.forward(crate::port::method::DROP_RETAINED_COPY, (thing,));
        }
        self.engine(|e| e.erase_copies(&[thing]))?;
        Ok(())
    }

    /// Makes a share link to `target` with `role` (read or above: `Invalid` below). Anyone
    /// holding the link can redeem it until `until` or `end_link`. It is kept on `keeper`, a thing this node has admin on
    /// (`Permission` otherwise): every node that reads `keeper` lists it (`links`), and any with admin on `target` ends
    /// it (`end_link`). Whoever joins by it has a grant on `target` of their own. Others with a role on `target` see the link
    /// as one more actor.
    pub fn make_link(&self, target: Tid, role: Role, keeper: Tid, opts: LinkOpts) -> Result<Link> {
        if !self.has_store() {
            return self.forward(crate::port::method::MAKE_LINK, (target, role, keeper, opts.until, opts.single_use));
        }
        let peers = self.link_peers(target)?;
        let spec = flows::LinkSpec { target, role, until: opts.until.map(|t| osis_base::Time(t.0)), peers, single_use: opts.single_use };
        let link = self.engine(|e| e.create_link(&keeper, &spec))?.0;
        Ok(Link(link.to_text().map_err(bad("link"))?))
    }

    /// A locator of `target`: a link that holds no secret and grants nothing, naming `target` and
    /// the nodes `make_link`'s would. Whoever holds it can `redeem` it and reach `target` there if it may: everyone while
    /// the public reads it (`grant` to `Tid::PUBLIC`), and an actor of a role on it (an account's
    /// new node, a grantee told of its grant) at any node reading it. `Invalid` while `target`'s
    /// record is not held here.
    pub fn locator(&self, target: Tid) -> Result<Link> {
        if !self.has_store() {
            return self.forward(crate::port::method::LOCATOR, (target,));
        }
        let peers = self.link_peers(target)?;
        let link = self.engine(|e| e.locator(&target, peers));
        let link = link.ok_or_else(|| Error::Invalid(format!("{target} is not held here")))?;
        Ok(Link(link.to_text().map_err(bad("link"))?))
    }

    /// The first-contact peers of a link to `target` (spec/wire.md §10): this node by its dialable key and its name for the
    /// actor it has its role on `target` as, then each node it dials by configured address (`Config::dial`) by a name it knows for that
    /// same actor, or for one with a grant of its own on `target` (a server that keeps it).
    ///
    /// Invariant (privacy): no name for any other goes with it. Whoever knows a name is shown its actor: these are on `target`'s
    /// grants, which its readers see, and the name another node of the account goes by would show that node's root.
    fn link_peers(&self, target: Tid) -> Result<Vec<osis_blob::DialHint>> {
        self.locked(|l| {
            let own = l.secret.public_key();
            let dial: Vec<_> = l.node.config().dial.iter().map(|(n, a)| (*n, n.and_then(|n| l.node.shown_by(&n)), a.clone())).collect();
            let e = l.engine();
            if !e.knows(&target) {
                return Err(Error::UnknownThing { tid: target });
            }
            let names = e.names();
            let served = e.served(&target);
            let of = |a: &Tid| names.iter().find(|n| n.0 == *a).map(|n| n.1);
            let best = served.iter().filter_map(|(a, r)| Some((*r, of(a.actor())?))).max().map(|x| x.1);
            // where the public alone has a role there: as whom this node has it
            let name = e.name_on(&target).or(best).or_else(|| e.wanted_for(&target).iter().find_map(of)).ok_or(Error::Permission { tid: target, needs: Role::Read })?;
            let mut known = Vec::new();
            if !dial.is_empty() {
                let listing: Vec<Tid> = e.core.ix.aspect_things.get(&crate::read::ak_of(&ct::DIAL)?).into_iter().flatten().copied().collect();
                for t in listing.into_iter().filter(|t| e.name_on(t) == Some(name)).collect::<Vec<_>>() {
                    known.extend(e.dial_peers(&osis_engine::sync::Unit::thing(t))?.iter().map(|h| (h.dialable, h.name)));
                }
            }
            let dial: Vec<([u8; 32], osis_blob::Address)> = dial.into_iter().filter_map(|(n, shown, a)| {
                let granted = n.filter(|_| shown.is_some_and(|x| served.keys().any(|s| *s.actor() == x)));
                Some((granted.or_else(|| known.iter().find(|k| k.0 == a.key).map(|k| k.1))?, a))
            }).collect();
            Ok(osis_blob::link_peers(name, own, &[], &dial))
        })
    }

    /// Gives `thing` an actor and returns its tid: grant that a role on another thing, and everyone with a role on `thing`
    /// has it there, up to their own role on `thing`. Others see the actor, and never who is behind it. Needs admin on
    /// `thing`. One that has an actor already gets another: ask `actors` first.
    pub fn make_actor(&self, thing: Tid) -> Result<Tid> {
        if !self.has_store() {
            return self.forward(crate::port::method::MAKE_ACTOR, (thing,));
        }
        Ok(self.engine(|e| e.make_actor(&thing))?.0)
    }

    /// Waits until `actor` is known here, so that `grant` can give it a role (`grant` says what makes it
    /// known). It may never be: wrap this in a timeout. `Network` with no network (`Runtime::None`).
    pub async fn wait_known(&self, actor: Tid) -> Result<()> {
        if !self.has_store() {
            return self.remote_wait(crate::port::method::WAIT_KNOWN, (actor,))?.await;
        }
        self.knowing(actor).await
    }

    /// `wait_known` here, as a future holding nothing of the node.
    pub(crate) fn knowing(&self, actor: Tid) -> impl std::future::Future<Output = Result<()>> + Send + 'static {
        self.waiting(move |db| match db.engine(|e| known_actor(e, actor)) {
            Err(Error::UnknownThing { .. }) => None,
            r => Some(r),
        })
    }

    /// Redeems a link for `holder`: reaches what it names and joins it, returning the thing.
    /// `holder` is a thing this node writes (`node()` among them): it holds what the link names by a strong from its
    /// `holds.0`, and whichever actor this node writes `holder` as is given the role. Returns once the join is written here; it waits for the
    /// link's node meanwhile, for about an hour from the first call (this
    /// node's policy), then fails with `Network` and keeps nothing: redeem it again to try again. A
    /// link known here to give that actor no more than it has, or to have ended while it has a role, joins
    /// nothing and returns at once. What a share link holds is kept
    /// until the join is held elsewhere or the node gives up, a dropped call included. A locator
    /// joins nothing: `holder` holds the thing by its strong, written once the thing is
    /// found public or this node is found to hold a role on it.
    pub async fn redeem(&self, link: &Link, holder: Tid) -> Result<Tid> {
        if !self.has_store() {
            return self.remote_wait(crate::port::method::REDEEM, (link.clone(), holder))?.await;
        }
        self.redeeming(link, holder)?.await
    }

    /// `redeem` here, as a future holding nothing of the node (the port runs it for a main
    /// session).
    pub(crate) fn redeeming(&self, link: &Link, holder: Tid) -> Result<impl std::future::Future<Output = Result<Tid>> + Send + 'static> {
        let link = link.parse()?;
        let target = link.target();
        let joiner = self.engine(|e| writes_as(e, holder))?;
        let mut started = false;
        // a locator is redeemed whatever this node reaches, since its redeem writes the joiner's strong
        // (spec/links.md §5)
        let locator = matches!(link, osis_blob::Link::Locator(_));
        Ok(self.waiting(move |db| {
            if locator && let Some(e) = redeem_started(db, &link, holder, &mut started) {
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
            redeem_started(db, &link, holder, &mut started).or_else(|| redeem_over(db, &link))
        }))
    }

    /// The links that still work kept on a thing this node reads (`make_link`), whichever
    /// node made them. Filter by
    /// `LinkInfo::target`. `Unsupported` on a client with a thing of its own, which is also why a node
    /// connected with a client secret adds none.
    pub fn links(&self) -> Result<Vec<LinkInfo>> {
        if !self.has_store() {
            return self.forward(crate::port::method::LINKS, ());
        }
        self.engine(|e| {
            let held = e.held_links()?.to_vec();
            Ok(held.into_iter().filter_map(|h| {
                if h.until.is_some_and(|t| e.reached(t)) {
                    return None;
                }
                Some(LinkInfo { id: LinkId(h.l), target: h.target, role: e.grants(&h.target).get(&h.l)?.role, until: h.until, single_use: h.single_use })
            }).collect())
        })
    }

    /// Ends a link: nobody can use it from now on. Those who joined by it keep their role; to revoke
    /// one, `set_role`. Writes at once: a join this node has not received yet is undone (one another
    /// writer received stands, as `set_role` says). `Permission` unless this node is an admin of
    /// the link's target; `Unsupported` on a client with a thing of its own.
    pub fn end_link(&self, id: LinkId) -> Result<()> {
        if !self.has_store() {
            return self.forward(crate::port::method::END_LINK, (id,));
        }
        match self.engine(|e| e.end_link(&id.0)) {
            // over already, by this node or another: its actor has a role nowhere
            Err(osis_engine::Error::Misuse(_)) if self.engine(|e| e.is_actor(&id.0) && e.grants_of(id.0).is_empty()) => Ok(()),
            Err(osis_engine::Error::Misuse(_)) => Err(Error::Invalid(format!("no link {} here", id.0))),
            r => Ok(r.map(drop)?),
        }
    }
}

/// Whether `l` gives `joiner` no more than it has: it reads the target, and no lower than the link gives.
fn gives_no_more(e: &osis_engine::Engine, l: &osis_blob::ShareLink, joiner: Tid) -> bool {
    let on = e.grants(&l.target);
    let role = |a: &Tid| on.get(a).map(|g| g.role);
    role(&joiner) >= Some(Role::Read) && role(&joiner) >= role(&link_actor(l))
}

/// The link that works still and that `actor` had its grant on `t` by, where this node has its seed.
fn joined_by(e: &mut osis_engine::Engine, t: Tid, actor: Tid) -> Result<Option<Tid>> {
    let gave = e.core.perm().on(&t).last_giving(&actor, &t, None).map(|x| x.0.0);
    let Some(by) = gave.and_then(|c| e.header(&c)).map(|h| h.author()) else { return Ok(None) };
    for l in e.held_links()?.iter().filter(|h| h.target == t && h.l != actor).map(|h| h.l).collect::<Vec<_>>() {
        if e.link_adders(&l)?.is_some_and(|(_, adders)| adders.contains(&by)) {
            return Ok(Some(l));
        }
    }
    Ok(None)
}

/// Starts redeeming `link` for `holder` on a redeem's first check: an error when the node can never
/// redeem it.
fn redeem_started<R>(db: &Osis, link: &osis_blob::Link, holder: Tid, started: &mut bool) -> Option<Result<R>> {
    if std::mem::replace(started, true) {
        return None;
    }
    let w = db.locked(|l| {
        let w = l.node.redeem(link, holder);
        l.handle(osis_sync::Input::Wrote);
        w
    });
    match w {
        osis_sync::types::Waiting::Never(why) => Some(Err(Error::Invalid(format!("link: {why}")))),
        _ => None,
    }
}

/// A redeem with no role on its target yet whose node stopped
/// redeeming the link: it ended (`Invalid`), or the sharer never answered within the node's
/// follow time (`Network`, `osis_sync::types::FOLLOW_LINK_MS`). `None` while it is redeemed.
fn redeem_over<R>(db: &Osis, link: &osis_blob::Link) -> Option<Result<R>> {
    let k = match link {
        osis_blob::Link::Share(l) => link_actor(l),
        osis_blob::Link::Locator(l) => l.target,
    };
    if db.locked(|l| l.node.redeeming(&k)) {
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
