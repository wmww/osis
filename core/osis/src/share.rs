//! Sharing, links, nodes, peers and sync (notes/api.md Sharing and roles, Sync
//! configuration and status) over role flows: each sharing call is one role commit made locally
//! (spec/permissions.md §2); calls that wait for another node are `async` (runtime-agnostic
//! futures).

use crate::actor::Grantee;
use crate::error::{Error, Result};
use crate::handle::{Osis, ReadOnly};
use osis_base::{Actor, Role, Tid, Time};
use osis_engine::flows;
use osis_schema::core_types as ct;
use std::collections::{BTreeMap, BTreeSet};

/// When a grant ends, what its actor may grant others, and what it reads of what was written
/// before it (`Osis::grant`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GrantOpts {
    /// The grant ends at this time.
    pub until: Option<Time>,
    /// When `until` passes: whether the actor's nodes retain a read-only copy of what it could
    /// read (`true`) or erase it (`false`). `None`: the thing's default as it is now
    /// (`core::RetentionSetting::retain_copies`); a later change of the default leaves the grant
    /// as written. `Invalid` without `until`.
    pub retain_copy: Option<bool>,
    /// The actor may add new actors, up to its own role.
    pub may_grant: bool,
    /// What the actor reads of what was written before its first grant.
    pub reads: Reads,
    /// The grant may leave `target` with no admin: an `until` on its last admin whose grant has
    /// none (`Error::LeavesNoAdmin` without it).
    pub leave_adminless: bool,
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

/// What an actor is, on the thing it holds a role on. A thing actor's creation fixes this, so it never changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorKind {
    /// Any other thing: an account, an organization, a realm.
    Thing,
    /// A node's own thing (`Osis::node`).
    Node,
    /// The thing of a share link to this thing: those who joined by the link hold their role through it. On
    /// any other thing it is a `Thing`.
    Link,
    /// A key actor: a key pair instead of a thing (`KeyActor`), as a share link itself is on that
    /// link's thing until it ends.
    Key,
    /// The public (`Actor::PUBLIC`): everyone, a node or not; read at most.
    Public,
    /// A thing whose creation this node does not hold: any of `Thing`, `Node` and `Link`. It may come once
    /// the actor acts.
    Unknown,
}

/// `f` on the engine, its grant writes allowed to leave a thing with no admin when `adminless`.
fn marked<R>(e: &mut osis_engine::Engine, adminless: bool, f: impl FnOnce(&mut osis_engine::Engine) -> R) -> R {
    match adminless {
        true => e.leaving_adminless(f),
        false => f(e),
    }
}

/// Refuses where this node may not end `actor`'s grant on `t` for `Osis::leave`.
fn leave_allowed(e: &mut osis_engine::Engine, actor: Tid, t: Tid, own: bool) -> Result<()> {
    match e.may_remove(&t, actor)? {
        Some(flows::Removal::Explicit) if !own => Err(Error::Invalid(format!("this node is an admin of {t}: use set_role"))),
        None if !own => Err(Error::Permission { tid: actor, needs: Role::Admin }),
        _ => Ok(()),
    }
}

/// One way an actor holds a role on a thing (`Osis::actors`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActorRole {
    /// Who holds the role.
    pub actor: Actor,
    /// What it is.
    pub kind: ActorKind,
    /// The role this way gives: the least along it.
    pub role: Role,
    /// When this way ends: the earliest end along it. One that has ended is not listed.
    pub until: Option<Time>,
    /// The thing actors between the thing and this actor, nearest the thing first: empty for
    /// a grant on it itself, the link's thing for someone who joined by a link, an organization for its
    /// members.
    pub through: Vec<Tid>,
}

/// How `Osis::set_role` takes a role away.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SetRoleOpts {
    /// On removal: whether the actor's nodes retain a read-only copy of what it could read (`true`)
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
    /// The link expires. It closes when one of your nodes next syncs after `until`: until then
    /// anyone holding the link can still join.
    pub until: Option<Time>,
    /// The first redemption ends the link.
    pub single_use: bool,
}

/// Names a link (`LinkInfo::id`, `Osis::end_link`). Its text form is what `FromStr` reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LinkId(pub(crate) Tid);

impl LinkId {
    /// The thing those who joined by this link hold through: `ActorRole::through` names it, and
    /// `Osis::actors` of it lists them.
    pub fn thing(&self) -> Tid {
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

    /// The share link's id (`end_link`; its joiners hold through `LinkId::thing`). `Invalid` for
    /// a locator, which names no link of its own.
    pub fn id(&self) -> Result<LinkId> {
        match self.parse()? {
            osis_blob::Link::Share(l) => Ok(LinkId(l.k)),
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

/// How to reach a node: a transport URL and the node's key (`<url>#<base64url key>`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Address(pub(crate) osis_blob::Address);

impl std::str::FromStr for Address {
    type Err = Error;
    /// A `quic://` URL without a port gets `:4040` spelled out, so one node has one address.
    fn from_str(s: &str) -> Result<Address> {
        let mut a = osis_blob::address_from_text(s.trim()).map_err(bad("address"))?;
        a.url = osis_transport::quic::explicit_port(&a.url);
        if a.url.len() > osis_base::format::MAX_URL_BYTES {
            return Err(Error::Invalid(format!("address: URL over {} bytes", osis_base::format::MAX_URL_BYTES)));
        }
        Ok(Address(a))
    }
}

impl std::fmt::Display for Address {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&osis_blob::address_to_text(&self.0))
    }
}

impl Address {
    /// Where to dial.
    pub fn url(&self) -> Url {
        Url(self.0.url.clone())
    }

    /// The node's key, which it proves when dialed.
    pub fn key(&self) -> [u8; 32] {
        self.0.key
    }
}

/// The grant `o` grants `role` with on `t`: a timed one retains as `o` says, else as `t`'s default
/// now (spec/keys.md §13 Retain).
fn grant(e: &osis_engine::Engine, t: &Tid, role: Role, o: GrantOpts) -> Result<ct::Grant> {
    if o.until.is_none() && o.retain_copy.is_some() {
        return Err(Error::Invalid("retain_copy is for a grant with an until".into()));
    }
    let retain = o.until.is_some() && o.retain_copy.unwrap_or_else(|| e.retains_by_default(t));
    Ok(ct::Grant { role, until: o.until, may_grant: o.may_grant, retain, floor: None, keys: None })
}

/// Whether an admin's grant of `role` to `h` on `t` would lower `h`'s grant still in the state (a
/// present one, or one past its `until` not yet removed), so it takes `set_role`.
fn below_held(e: &osis_engine::Engine, t: &Tid, h: &Actor, role: Role) -> bool {
    e.node_role(t) == Some(Role::Admin) && e.standing_role(t, h).is_some_and(|r| role < r)
}

/// Whether a grant to thing actor `t` can be written here: `NotActor` where `t` is known and is none,
/// `UnknownThing` while too little of it is here (spec/permissions.md §2.4).
fn known_actor(e: &osis_engine::Engine, t: Tid) -> Result<()> {
    match t.is_public() || e.grantable(&t) {
        true => Ok(()),
        false if e.knows(&t) && e.no_actor(&t) => Err(Error::NotActor { tid: t }),
        false => Err(Error::UnknownThing { tid: t }),
    }
}

/// `ReadOnly::actors`, read by `r` (as the thing it acts as: nothing behind a thing it may not read).
pub(crate) fn actors_in(r: &crate::read::Reader<'_>, target: Tid) -> Result<Vec<ActorRole>> {
    r.pending(target)?;
    let mut out: Vec<ActorRole> = Vec::new();
    // the ways looked behind so far, per actor: a way none of them beats goes behind it too,
    // else a member's role through a nested actor is that of the actor's first way
    let mut seen: BTreeMap<Actor, Vec<(Role, Option<Time>)>> = BTreeMap::new();
    let mut queue = std::collections::VecDeque::<(Tid, Option<Role>, Option<Time>, Vec<Tid>)>::from([(target, None, None, Vec::new())]);
    while let Some((at, role, until, through)) = queue.pop_front() {
        for (actor, g) in r.grants_shown(at) {
            // a node's own key actor is the node, listed as its thing
            if actor == target || actor.thing().is_some_and(|t| through.contains(&t)) || at != target && r.key_of_node(at) == Some(actor) {
                continue;
            }
            let way = ActorRole {
                actor,
                kind: r.actor_kind(actor, at),
                role: role.map_or(g.role, |x| x.min(g.role)),
                until: [until, g.until].into_iter().flatten().min(),
                through: through.clone(),
            };
            let ways = seen.entry(actor).or_default();
            let beaten = ways.iter().any(|(r, u)| *r >= way.role && (u.is_none() || way.until.is_some_and(|w| Some(w) <= *u)));
            if !beaten {
                ways.push((way.role, way.until));
                if let Some(t) = actor.thing() {
                    let mut on = way.through.clone();
                    on.push(t);
                    queue.push_back((t, Some(way.role), way.until, on));
                }
            }
            out.push(way);
        }
    }
    Ok(out)
}

impl ReadOnly {
    /// Everyone who holds a role on `target`, directly or through a thing that holds one (an account
    /// through an organization, a joiner through a link), nearest first. An actor holding by several ways is
    /// listed once per way: the shortest to each grant it holds them by, and a longer one when it
    /// gives more, so its best role and latest end are among its entries. Who holds through a thing:
    /// `actors` of that thing, or those here with it in `through`. Grants one level down, with
    /// `may_grant` and whether a grant goes with a membership: `grants`. Nothing behind a thing
    /// this node (on a client with a thing of its own, that thing) does not read: its roster is not
    /// shown here (`grants`).
    pub fn actors(&self, target: Tid) -> Result<Vec<ActorRole>> {
        self.thing_read(target, "actors", crate::port::method::ACTORS, crate::watch::Filter::Due(crate::watch::Watch::RoleGraph), move |r| actors_in(r, target))
    }
}

impl Osis {
    /// Grants `actor` `role` on `target`: adds an actor, raises a role, or changes `until` and
    /// `may_grant` (what `opts` leaves out goes). It never waits and never lowers a role: a role below
    /// the actor's present one, or below one whose grant ended and is still on record, is `Invalid`
    /// and takes `set_role`.
    ///
    /// `set_role` also adds and raises, and this overlap is on purpose: `grant` is the call that
    /// does not block and takes no role away, for sync code and for callers that mean only that, and
    /// the only one that sets `until` and `may_grant`. What it does take away, it takes as `set_role`
    /// does: taking `may_grant` away undoes the grants the
    /// actor made by it that this node had not received, and a role below one the actor had before
    /// (it left, or its grant ended and was removed) undoes what it wrote with that role that this
    /// node had not received.
    ///
    /// A thing's first grant to anyone but its mint admin also gives it its keys, so every
    /// actor of a role on it can read it.
    ///
    /// The grant is `target`'s: the actor's nodes learn of it only by being told (`locator`,
    /// handed over by any means) or by a reference to `target` they already sync. Nothing tells
    /// them here; the grant stands all the same.
    ///
    /// `Actor::PUBLIC` makes `target` public: everyone may read it, from any node holding
    /// it (`locator`); a thing it holds by a strong is read with it. Read at most, no
    /// `may_grant` (`Invalid`); `set_role(target, Actor::PUBLIC, None, ..)` makes it private again,
    /// for what is written from then on.
    ///
    /// Needs admin on the target (or `may_grant` with a role of at least `role`, for someone with no grant yet;
    /// a grant that ended above `role` counts as one until an admin takes it away), else `Permission`.
    /// The actor has to be known here, else `UnknownThing`: a thing this node reads, or one with a role
    /// on a thing it reads that has taken that up (joined by its link, redeemed its locator); a role granted to it by
    /// another and not taken up makes nobody known. `wait_known` waits for one on its way; a key actor is named by
    /// its `KeyActor` the first time.
    /// To share with many, grant one thing they all hold a role on. `Unsupported` on
    /// a client with a thing of its own. An `until` on the last admin whose grant has none is
    /// `LeavesNoAdmin` unless `GrantOpts::leave_adminless` says it is meant (`set_role`).
    pub fn grant(&self, target: Tid, actor: impl Into<Grantee>, role: Role, opts: GrantOpts) -> Result<()> {
        let who = actor.into();
        if !self.has_store() {
            return self.forward(crate::port::method::GRANT, (target, who, role, opts));
        }
        let Grantee { actor, keys } = who;
        if !self.has_record(target) {
            return Err(Error::UnknownThing { tid: target });
        }
        self.locked(|l| {
            let e = l.engine();
            if let Actor::Thing(t) = actor {
                known_actor(e, t)?;
            }
            let cur = e.roster(&target).remove(&actor);
            if cur.is_some_and(|x| role < x.role) || below_held(e, &target, &actor, role) {
                return Err(Error::Invalid("a lower role takes set_role".into()));
            }
            let new = ct::Grant { keys, ..grant(e, &target, role, opts)? };
            marked(e, opts.leave_adminless, |e| match (opts.reads, cur.map(|x| x.floor)) {
                (Reads::FromNow, None) => e.grant_with(&target, actor, &new, flows::grants::History::None).map_err(Error::from),
                (Reads::FromNow, Some(None)) => Err(Error::Invalid(format!("{actor} already reads what was written on {target} before"))),
                // a change keeps the floor: still from its first grant on
                (Reads::FromNow | Reads::Kept, Some(floor)) => e.grant(&target, actor, &ct::Grant { floor, ..new }).map_err(Error::from),
                (Reads::Kept | Reads::All, _) => e.grant(&target, actor, &new).map_err(Error::from),
            })
        })?;
        Ok(())
    }

    /// Makes `actor`'s role on `target` this one: raises, lowers, or with `None` removes. The usual
    /// way to change a role (`grant` says why both exist). A role that does not change writes
    /// nothing. Someone with no role gets a `grant` with default options, or with `None` nothing is
    /// written, unless another side of a fork gives it one: removing it ends that for every node. `until` and `may_grant` stay as they are: `grant`
    /// sets those.
    ///
    /// Lowering or removing a role writes at once, keeping what this node has received of the
    /// actor's work and what any other writer had received before the removal. What reached no writer in time (an offline
    /// node, a reader or a node keeping it in a blind store alone) is undone until the actor is granted the role again. To
    /// keep more, sync first: `wait_synced(SyncScope::Thing(target))` under your runtime's timeout,
    /// removing anyway when it times out or fails (crate docs, Sharing). A raise waits
    /// for nothing.
    ///
    /// A role below one whose grant ended and is still on record ends the old grant in a commit of
    /// its own (a failure between the two leaves the actor with no role, as it had: call again).
    /// `SetRoleOpts::retain_copy` with a role is `Invalid`.
    ///
    /// A removal follows every way the actor has in (`actors`) until none is left: dropped or
    /// failed midway, the ways already removed stay so (call again). An actor who
    /// joined by a link this node may end (`end_link`) is removed and the link ended in one commit:
    /// it may have kept the link's text. The link then stops working for anyone who has not used
    /// it yet (make a new one), and its other joiners stay. A joiner's role cannot be changed, only
    /// removed (`Invalid`; `grant` gives it a role of its own). Nor can this call reach through
    /// another actor (a realm, a link this node does not administer): `Invalid`, naming the actor to set
    /// the role on. An actor holding a role through one whose roster is not shown here (`actors`) keeps it, and the
    /// call cannot tell.
    ///
    /// A writer that changed the keys so only it can read locks the others out; removing it (or
    /// lowering it below write) here recovers: the new keys replace the ones it made. Lacking keys
    /// made by a writer it keeps, the lowering applies without changing the keys, and nothing is
    /// written under the thing here until that writer changes them (or is removed too).
    ///
    /// A change that would leave `target` with no admin (its last admin removed, lowered or
    /// leaving) is `LeavesNoAdmin` unless `SetRoleOpts::leave_adminless` says it is meant: nobody
    /// can change the grants of such a thing again, nor delete it; its actors keep their roles.
    ///
    /// `UnknownThing` while `target` is not known here, `Permission` where this node may not read it.
    /// `Unsupported` on a client with a thing of its own.
    pub fn set_role(&self, target: Tid, actor: impl Into<Actor>, role: Option<Role>, o: SetRoleOpts) -> Result<()> {
        let actor = actor.into();
        if !self.has_store() {
            return self.forward(crate::port::method::SET_ROLE, (target, actor, role, o));
        }
        retain_only_on_removal(role, o)?;
        // with no roster shown, "no role to take away" would be a guess
        if !self.has_record(target) {
            return Err(Error::UnknownThing { tid: target });
        }
        if self.role_on(target)? < Some(Role::Read) {
            return Err(Error::Permission { tid: target, needs: Role::Admin });
        }
        self.change_role(target, actor, role, o)
    }

    /// `set_role`'s writes.
    fn change_role(&self, target: Tid, actor: Actor, role: Option<Role>, o: SetRoleOpts) -> Result<()> {
        // each round removes one way `actor` holds by; the bound only guards against grants that never settle
        for _ in 0..16 {
            let Some(way) = self.actors(target)?.into_iter().find(|h| h.actor == actor) else {
                let Some(r) = role else {
                    // removed here, but another side of a fork gives it a role: this ends that everywhere
                    let elsewhere = self.engine(|e| e.may_have(&target, &actor, Role::Sync));
                    return if elsewhere { self.lower(target, actor, None, o) } else { Ok(()) };
                };
                // a grant ended above `r`, still on record: its removal first
                if self.engine(|e| below_held(e, &target, &actor, r)) {
                    self.lower(target, actor, None, o)?;
                }
                return self.grant(target, actor, r, GrantOpts::default());
            };
            match way.through.as_slice() {
                [] => {
                    let cur = self.grants(target)?.get(&actor).copied().ok_or(Error::Invalid(format!("{actor} holds no role on {target}")))?;
                    match role {
                        Some(r) if r == cur.role => return Ok(()),
                        Some(r) if r > cur.role => return self.grant(target, actor, r, GrantOpts { until: cur.until, retain_copy: cur.until.map(|_| cur.retain_copy), may_grant: cur.may_grant, reads: Reads::Kept, leave_adminless: false }),
                        _ => self.lower(target, actor, role, o)?,
                    }
                }
                [k] if self.own_link(*k, target) => {
                    if role.is_some() {
                        return Err(Error::Invalid(format!("{actor} joined {target} by a link: it can only be removed")));
                    }
                    self.remove_joiner(*k, actor, o)?;
                }
                [k, ..] => return Err(Error::Invalid(format!("{actor} reaches {target} through {k}: set its role there"))),
            }
            if role.is_some() {
                return Ok(());
            }
        }
        Err(Error::Invalid(format!("{actor} still reaches {target}")))
    }

    /// The grant `m` holds on `t` after lowering it to `role` (`None`: removed): `until` and what
    /// its passing says kept, `may_grant` as it is.
    fn lowered_grant(&self, t: Tid, m: Actor, role: Option<Role>) -> Result<Option<ct::Grant>> {
        let Some(role) = role else { return Ok(None) };
        let cur = self.grants(t)?.get(&m).copied().ok_or(Error::Invalid(format!("{m} holds no role on {t}")))?;
        let held = self.engine(|e| e.roster(&t).remove(&m));
        Ok(Some(ct::Grant { role, until: cur.until, may_grant: cur.may_grant, retain: cur.until.is_some() && cur.retain_copy, floor: held.and_then(|x| x.floor), keys: None }))
    }

    /// Lowers or removes the grant of `m` on `t`: the lowering with this node's frontier and the
    /// target's rotation, in one commit (spec/permissions.md §2, spec/keys.md §5 When, spec/validity.md §1.7 List).
    fn lower(&self, t: Tid, m: Actor, role: Option<Role>, o: SetRoleOpts) -> Result<()> {
        let new = self.lowered_grant(t, m, role)?;
        let fd = flows::Lowering { actor: m, new, retain: o.retain_copy };
        self.engine(|e| marked(e, o.leave_adminless, |e| e.lower(&t, &fd)))?;
        Ok(())
    }

    /// Ends the ways `actor` holds a role on `target` by: its own grant on it, and its join of any link
    /// to it. `actor` is `author()`, or an organization or other thing this node is an admin of (as when an organization's
    /// admin drops a thing that was shared with it). The keys change when the target's next writer or
    /// admin writes, or at once when this node is an admin of `target` by another way. With no such way it
    /// writes nothing; `UnknownThing` while `target` is not known here. Failed midway, the ways already ended stay so (call again).
    ///
    /// An organization or other thing the actor reaches `target` through stays: `Invalid` when that is all it
    /// has, naming that thing, as leaving it is what ends the role. `Invalid` for another
    /// actor when this node is an admin of `target`: taking that role away is `set_role`'s.
    /// `Permission` when this node is no admin of `actor`; on a client with a thing of its
    /// own, for any `actor` but that thing. `LeavesNoAdmin` when `actor` is the last admin
    /// of `target` (`SetRoleOpts::leave_adminless` means it).
    pub fn leave(&self, actor: Tid, target: Tid, o: SetRoleOpts) -> Result<()> {
        if !self.has_store() {
            return self.forward(crate::port::method::LEAVE, (actor, target, o));
        }
        let own = actor == self.author();
        // the flow below runs with the node's authority: a client ends only its own thing's role
        if self.acting.is_some() && !own {
            return Err(Error::Permission { tid: actor, needs: Role::Admin });
        }
        if !self.has_record(target) {
            return Err(Error::UnknownThing { tid: target });
        }
        let actors = self.actors(target)?;
        let links: BTreeSet<Tid> = actors.iter().filter(|h| h.kind == ActorKind::Link && h.through.is_empty()).filter_map(|h| h.actor.thing()).collect();
        let ways: Vec<&ActorRole> = actors.iter().filter(|h| h.actor == actor).collect();
        let mut on: BTreeSet<Tid> = ways.iter().filter_map(|h| match h.through.as_slice() {
            [k] if links.contains(k) => Some(*k),
            _ => None,
        }).collect();
        // the roster as held: it is not shown to a node keeping the target in a blind store, which leaves too
        if self.engine(|e| e.roster(&target).contains_key(&actor.into())) {
            on.insert(target);
        }
        if on.is_empty() {
            return match ways.first() {
                Some(h) => Err(Error::Invalid(format!("{actor} holds {target} through {}: leave that", h.through.last().copied().unwrap_or(target)))),
                None => Ok(()),
            };
        }
        // every refusal before anything is written
        for t in &on {
            self.engine(|e| leave_allowed(e, actor, *t, own))?;
            if !o.leave_adminless && self.engine(|e| e.leaves_no_admin(t, actor, None)) {
                return Err(Error::LeavesNoAdmin { tid: *t });
            }
        }
        for t in on {
            self.engine(|e| marked(e, o.leave_adminless, |e| e.lower(&t, &flows::Lowering { actor: actor.into(), new: None, retain: o.retain_copy })))?;
        }
        Ok(())
    }

    /// The things this node retains a read-only copy of after being removed from them (for a client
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
    /// holding the link can redeem it until `until` or `end_link`. The link's thing is minted
    /// with admin `admin` (as `Write::create`'s: an actor, `NotActor` otherwise), a thing this node
    /// is an admin of (`Permission` otherwise): every node holding `admin` holds the link, and any of its admins lists and
    /// ends it (`links`, `end_link`). A person's links take their account, so each of its
    /// nodes sees and ends them.
    pub fn make_link(&self, target: Tid, role: Role, admin: Tid, opts: LinkOpts) -> Result<Link> {
        if !self.has_store() {
            return self.forward(crate::port::method::MAKE_LINK, (target, role, admin, opts.until, opts.single_use));
        }
        let peers = self.link_peers();
        let spec = flows::LinkSpec { target, role, until: opts.until.map(|t| osis_base::Time(t.0)), peers, single_use: opts.single_use };
        let (link, _, _) = self.engine(|e| e.create_link(&admin, &spec))?;
        Ok(Link(link.to_text().map_err(bad("link"))?))
    }

    /// A locator of `target`: a link that holds no secret and grants nothing, naming `target` and
    /// the nodes `make_link`'s would. Whoever holds it can `redeem` it and reach `target` there if it may: everyone while
    /// the public reads it (`grant` to `Actor::PUBLIC`), and an actor of a role on it (an account's
    /// new node, a grantee told of its grant) at any node reading it. `Invalid` while `target`'s
    /// record is not held here.
    pub fn locator(&self, target: Tid) -> Result<Link> {
        if !self.has_store() {
            return self.forward(crate::port::method::LOCATOR, (target,));
        }
        let peers = self.link_peers();
        let link = self.engine(|e| e.locator(&target, peers));
        let link = link.ok_or_else(|| Error::Invalid(format!("{target} is not held here")))?;
        Ok(Link(link.to_text().map_err(bad("link"))?))
    }

    /// A link's first-contact peers (spec/wire.md §10): this node by its dialable key,
    /// then the nodes it dials by configured address (`Config::dial`).
    fn link_peers(&self) -> Vec<osis_blob::DialHint> {
        self.locked(|l| osis_blob::link_peers(l.secret.public_key(), &[], &l.node.config().dial))
    }

    /// Makes `t` an actor, or no longer one (`actor`): only an actor holds a role (a grant to
    /// anything else, or a `Write::create` with it as admin, is refused with `NotActor`), and one
    /// made no actor holds nothing by its roles from then on, its admin over what was minted with
    /// it included. Needs admin on `t`. A node's own thing is minted one;
    /// `Write::create_actor` mints a thing as one.
    pub fn set_actor(&self, t: Tid, actor: bool) -> Result<()> {
        if !self.has_store() {
            return self.forward(crate::port::method::SET_ACTOR, (t, actor));
        }
        self.engine(|e| e.set_actor(&t, actor))?;
        Ok(())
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

    /// Redeems a link for `joiner`: reaches what it names and joins it, returning the thing.
    /// `joiner` is the thing given the role and holding the thing by a strong from its `holds.0`
    /// (`node()`, or a thing this node writes). Returns once the join is written here; it waits for the
    /// link's node meanwhile, for about an hour from the first call (this
    /// node's policy), then fails with `Network` and keeps nothing: redeem it again to try again. A
    /// link known here to give `joiner` no more than it has, or to have ended while `joiner` has a role, joins
    /// nothing and returns at once. What a share link holds is kept
    /// until the join is held elsewhere or the node gives up, a dropped call included. A locator
    /// joins nothing: `joiner` holds the thing by its strong, written once the thing is
    /// found public or this node is found to hold a role on it.
    pub async fn redeem(&self, link: &Link, joiner: Tid) -> Result<Tid> {
        if !self.has_store() {
            return self.remote_wait(crate::port::method::REDEEM, (link.clone(), joiner))?.await;
        }
        self.redeeming(link, joiner)?.await
    }

    /// `redeem` here, as a future holding nothing of the node (the port runs it for a main
    /// session).
    pub(crate) fn redeeming(&self, link: &Link, joiner: Tid) -> Result<impl std::future::Future<Output = Result<Tid>> + Send + 'static> {
        let link = link.parse()?;
        let target = link.target();
        let mut started = false;
        // a locator is redeemed whatever this node reaches, since its redeem writes the joiner's strong
        // (spec/links.md §5)
        let locator = matches!(link, osis_blob::Link::Locator(_));
        Ok(self.waiting(move |db| {
            if locator && let Some(e) = redeem_started(db, &link, joiner, &mut started) {
                return Some(e);
            }
            let reached = db.engine(|e| {
                let given = match &link {
                    osis_blob::Link::Share(l) => e.gives_no_more(l, &joiner),
                    osis_blob::Link::Locator(_) => true,
                };
                given && e.core.exists(&target) && e.node_role(&target).is_some()
            });
            if reached {
                return Some(Ok(target));
            }
            redeem_started(db, &link, joiner, &mut started).or_else(|| redeem_over(db, &link))
        }))
    }

    /// The links that still work made with an `admin` (`make_link`) this node holds, whichever
    /// node made them: an admin of that `admin` ends them (`end_link`). None it left (`leave`). Filter by
    /// `LinkInfo::target`. `Unsupported` on a client with a thing of its own, which is also why a node
    /// connected with a client secret adds none.
    pub fn links(&self) -> Result<Vec<LinkInfo>> {
        if !self.has_store() {
            return self.forward(crate::port::method::LINKS, ());
        }
        self.engine(|e| {
            let held = e.held_links()?.to_vec();
            Ok(held.into_iter().filter_map(|h| {
                e.node_role(&h.k)?;
                let g = e.roster(&h.k).remove(&Actor::Key(h.l))?;
                // the least of what the link's thing holds on the target and what the link gives of it. With the
                // target not here yet, what the link was made with
                let on = e.roster(&h.target).get(&Actor::Thing(h.k)).map(|x| x.role);
                if on.is_none() && e.grant_gone(&h.target, h.k) {
                    return None;
                }
                Some(LinkInfo { id: LinkId(h.k), target: h.target, role: on.map_or(g.role, |r| r.min(g.role)), until: g.until, single_use: h.single_use })
            }).collect())
        })
    }

    /// Whether `k` is the thing of a link to `target` this node may end, working or ended: its record
    /// names the target, and this node is an admin of it (by its mint admin, spec/links.md
    /// §1 Link). Invariant (security): only an admin of K removes L or a joiner from it
    /// (`finalize_link`, `remove_joiner`; any other node's removal is judged invalid wherever it
    /// lands): a reader of K's mint admin lists the link (`links`) and ends nothing.
    fn own_link(&self, k: Tid, target: Tid) -> bool {
        self.engine(|e| e.core.created(&k).and_then(|r| r.link_target()) == Some(target) && e.node_role(&k) == Some(Role::Admin))
    }

    /// Ends a link: nobody can use it from now on. Those who joined by it keep their role; to remove
    /// one, `set_role`. Writes at once: a join this node has not received yet is undone (one another
    /// writer received stands, as `set_role` says). `Permission` unless this node is an admin of
    /// the link's `admin` (`make_link`); `Unsupported` on a client with a thing of its own.
    pub fn end_link(&self, id: LinkId) -> Result<()> {
        if !self.has_store() {
            return self.forward(crate::port::method::END_LINK, (id,));
        }
        match self.engine(|e| e.link_adders(&id.0).filter(|_| e.link_target(&id.0).is_some())) {
            // ended already
            Some((_, adders)) if adders.is_empty() => Ok(()),
            Some(_) => Ok(self.engine(|e| e.finalize_link(&id.0)).map(drop)?),
            None => Err(Error::Invalid(format!("no link {} here", id.0))),
        }
    }

    /// Removes `joiner` from the link's thing `k` and ends the link in the same commit, under one rotation
    /// (spec/links.md §4 Finalized: a joiner may keep the seed); the other joiners stay actors of K and
    /// need a new link to add anyone.
    fn remove_joiner(&self, k: Tid, joiner: Actor, o: SetRoleOpts) -> Result<()> {
        self.engine(|e| marked(e, o.leave_adminless, |e| e.remove_joiner(&k, joiner, o.retain_copy)))?;
        Ok(())
    }
}

/// `SetRoleOpts::retain_copy` is a removal's word.
fn retain_only_on_removal(role: Option<Role>, o: SetRoleOpts) -> Result<()> {
    if role.is_some() && o.retain_copy.is_some() {
        return Err(Error::Invalid("retain_copy is for removing a role: there is no copy to retain while a role remains".into()));
    }
    Ok(())
}

/// Starts redeeming `link` for `joiner` on a redeem's first check: an error when the node can never
/// redeem it.
fn redeem_started<R>(db: &Osis, link: &osis_blob::Link, joiner: Tid, started: &mut bool) -> Option<Result<R>> {
    if std::mem::replace(started, true) {
        return None;
    }
    let w = db.locked(|l| {
        let w = l.node.redeem(link, joiner);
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
/// follow time (`Network`, `osis_sync::Policy::follow_link_ms`). `None` while it is redeemed.
fn redeem_over<R>(db: &Osis, link: &osis_blob::Link) -> Option<Result<R>> {
    let k = match link {
        osis_blob::Link::Share(l) => l.k,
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
