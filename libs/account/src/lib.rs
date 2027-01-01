//! Realms and accounts over osis (schema/realm.osis): arrangements of ordinary things, read by no
//! rule of core. A realm (`Realm`) is a thing whose grants are its members, that thing's actor, whom others see and as whom
//! its members act, and a home, a thing minted with the actor that holds what is made in it. A person's account
//! (`Account`, notes/accounts.md)
//! is a realm whose members are the person's nodes, at admin (pair, revoke) or write. "Me", for a person, is its actor
//! (`Account::actor`); a node itself is the node's actor (`Osis::node_actor`).
//!
//! An account has a profile (what its contacts read about the person;
//! not public unless the app grants the public read on it). Contacts are made by links
//! (`Realm::contact_link`, `Realm::add_contact`): one redemption makes each side known to the other,
//! so each may grant the other roles.
//!
//! Pairing a new node is transport-agnostic: the app carries two texts between the nodes (a QR
//! code, the clipboard, a local socket), the pairing channel of notes/accounts.md: the offer
//! (a single-use link to an empty thing made for the offer and the account's locator, each naming
//! where to reach the offering node, and a one-time secret) and the new node's request (its actor,
//! authenticated by the secret). The new node joins the offer's link; only
//! once the offering node holds that join is it granted.

#![forbid(unsafe_code)]

use osis_base as base;
use osis_crypto as crypto;
use osis::core::{BODY, DIAL_ON, HOLDS, NAME, RETENTION, RetentionSetting, SETTINGS};
use osis::{ActorId, Aspect, Error, Grant, Link, LinkOpts, Osis, Reads, Result, Role, RoleOpts, Tid, Value, Weak};
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};

/// Typed keys of schema/realm.osis.
#[allow(dead_code, clippy::all)]
pub mod schema {
    use osis::generated as osis_schema;
    include!(concat!(env!("OUT_DIR"), "/realm.rs"));
}

use schema::{HOME, MAKING, PROFILE, REALM};
use std::collections::BTreeMap;

// (a schema has no type for an actor: the keys that hold one are typed here)
const OF: Aspect<ActorId> = Aspect::new("realm:of.0", &schema::SCHEMA);
const CONTACTS: Aspect<BTreeMap<ActorId, Weak>> = Aspect::new("realm:contacts.0", &schema::SCHEMA);

/// A realm (schema/realm.osis). Members are added by `Osis::set_role` on `thing` or a link to it, changed and revoked by
/// the same; a thing is shared into the realm by a grant to `actor`. Its admins are equals. An account is one
/// (`Account::realm`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Realm {
    thing: Tid,
    actor: ActorId,
    home: Tid,
}

impl Realm {
    /// The realm `thing` is; `None` where it is none, or not all of it is here yet.
    pub fn of(db: &Reads, thing: Tid) -> Result<Option<Realm>> {
        let Some(Weak(home)) = db.at(thing, HOME).get()? else { return Ok(None) };
        // its admins may each have made it an actor, apart: the one its home is minted with is the realm's
        let on = db.at(home, osis::core::GRANTS).get()?.unwrap_or_default();
        let actor = db.actors(thing)?.into_iter().find(|a| on.get(a).is_some_and(|g| g.role == Role::Admin));
        Ok(actor.map(|actor| Realm { thing, actor, home }))
    }

    /// Makes a realm named `name` in `within`: `within`'s actor is its first admin, so `within`'s members are its members
    /// through it, and `within`'s home holds it. A
    /// member revoked keeps a read-only copy of what they could read unless their revoker says
    /// otherwise.
    pub fn make(db: &Osis, within: Realm, name: &str) -> Result<Realm> {
        let mut w = db.write();
        let thing = w.create(within.actor, None)?;
        w.at(within.home, osis::core::HOLDS).add(&osis::Strong(thing))?;
        w.at(thing, RETENTION).set(&RetentionSetting { retain_copies: true, ..RetentionSetting::default() })?;
        w.commit()?;
        let actor = db.make_actor(thing)?;
        let home = mint_home(db, actor, |_, _| Ok(()))?;
        // marked last: one cut short is no realm
        name_home(db, thing, home, |w| {
            w.at(thing, NAME).set(&name.to_string())?;
            w.at(thing, REALM).set(&schema::Realm { color: None })
        })?;
        Ok(Realm { thing, actor, home })
    }

    /// The thing whose grants are the realm's members. Only they see it.
    pub fn thing(&self) -> Tid {
        self.thing
    }

    /// Whom others see: grant it a role on a thing to share the thing into the realm, mint with it to make a thing in it.
    pub fn actor(&self) -> ActorId {
        self.actor
    }

    /// What holds what is made in the realm, and its members' common settings.
    pub fn home(&self) -> Tid {
        self.home
    }

    /// The realm's profile: what its contacts read about it, so its admins write what they may
    /// know of the realm there (`name.0`, `contact:*`). `None` where it has none.
    pub fn profile(&self, db: &Reads) -> Result<Option<Tid>> {
        Ok(db.at(self.home, PROFILE).get()?.map(|w| w.0))
    }

    /// A link making its redeemer a contact (`add_contact`): read on the realm's profile, single
    /// use, ending at `until` if given. Whoever redeems it reads the profile, and has a grant there under
    /// their own actor, so each side knows the other and may grant it roles. A contact sees who else reads the profile, as
    /// actors. Until
    /// redeemed, whoever holds its text may read the profile: hand it over as a secret, and end
    /// it (`Osis::set_role`, among `Osis::links`) once it is not wanted.
    pub fn contact_link(&self, db: &Osis, until: Option<osis::Time>) -> Result<Link> {
        let p = self.profile(db)?.ok_or_else(|| Error::Invalid("the realm has no profile here yet".into()))?;
        db.make_link(p, Role::Read, self.home, LinkOpts { until, single_use: true })
    }

    /// Redeems a contact link (`contact_link`) for the realm: holds the profile it names, records
    /// it, and returns the contact's actor once it is known here, so that it can be given a role. It is
    /// the profile's `realm:of.0`, taken only where it is an admin of the profile (a writer
    /// of the profile cannot name another). Waits for the link's node meanwhile (wrap it in a
    /// timeout).
    pub async fn add_contact(&self, db: &Osis, link: &Link) -> Result<ActorId> {
        if self.profile(db)? == Some(link.target()) {
            return Err(Error::Invalid("contact link: it is this realm's own".into()));
        }
        let p = db.redeem(link, self.home).await?;
        // the profile's content comes with its sync, once joined. Being synced alone says nothing: another node of
        // this account reads the profile too by then, and may be the one source connected, holding nothing of it
        let who = until(db, move |r| {
            if let Some(of) = r.at(p, OF).get()? {
                return Ok(Some(of));
            }
            if r.aspects(p)?.iter().any(|a| !a.core() || [NAME.name(), BODY.name(), HOLDS.name()].contains(a)) && r.status(p)?.state == osis::SyncState::Synced {
                return Err(Error::Invalid("contact link: its profile names no realm".into()));
            }
            Ok(None)
        })
        .await?;
        if db.at(p, osis::core::GRANTS).get()?.unwrap_or_default().get(&who).is_none_or(|g| g.role != Role::Admin) {
            return Err(Error::Invalid("contact link: its profile names one that is no admin of it".into()));
        }
        until(db, move |r| Ok(r.knows(who)?.then_some(()))).await?;
        let mut w = db.write();
        w.at(self.home, CONTACTS).path(osis::p![who]).set(&Weak(p))?;
        w.commit()?;
        Ok(who)
    }

    /// The profile of `actor`, a contact of this realm, if it is one.
    pub fn profile_of(&self, db: &Reads, actor: ActorId) -> Result<Option<Tid>> {
        Ok(db.at(self.home, CONTACTS).get()?.and_then(|m| m.get(&actor).map(|w| w.0)))
    }

    /// Removes a contact (`add_contact`): the realm leaves the contact's profile, holds it no more, and the record goes.
    /// What either granted the other elsewhere stays. Nothing when `actor` is no contact.
    pub fn remove_contact(&self, db: &Osis, actor: ActorId) -> Result<()> {
        let Some(p) = self.profile_of(db, actor)? else { return Ok(()) };
        db.set_role(p, self.actor, None, RoleOpts::default())?;
        let mut w = db.write();
        w.at(self.home, osis::core::HOLDS).path::<osis::Strong>(osis::Path::root().elem(&osis::Strong(p))).remove()?;
        w.at(self.home, CONTACTS).path::<osis::Value>(osis::p![actor]).remove()?;
        w.commit()?;
        Ok(())
    }
}

/// Mints a home with `actor`, `f` writing on it, held by the node root until its realm holds it (`name_home`): the two
/// are written as different actors, so never in one commit.
fn mint_home(db: &Osis, actor: ActorId, f: impl FnOnce(&mut osis::Write<'_>, Tid) -> Result<()>) -> Result<Tid> {
    let mut w = db.write();
    let home = w.create(actor, None)?;
    w.at(db.node_root(), osis::core::HOLDS).add(&osis::Strong(home))?;
    f(&mut w, home)?;
    w.commit()?;
    Ok(home)
}

/// The home minted with the account's `actor` and named by nothing yet: the making was cut short there.
fn unnamed_home(db: &Osis, actor: ActorId) -> Result<Option<Tid>> {
    for r in db.at(db.node_root(), HOLDS).get()?.unwrap_or_default() {
        if db.at(r.tid(), PROFILE).get()?.is_some() && db.at(r.tid(), osis::core::GRANTS).get()?.unwrap_or_default().contains_key(&actor) {
            return Ok(Some(r.tid()));
        }
    }
    Ok(None)
}

/// Has `thing` hold and name its home in place of the node root, with what `f` writes on it.
fn name_home(db: &Osis, thing: Tid, home: Tid, f: impl FnOnce(&mut osis::Write<'_>) -> Result<()>) -> Result<()> {
    let mut w = db.write();
    w.at(thing, osis::core::HOLDS).add(&osis::Strong(home))?;
    w.at(thing, HOME).set(&Weak(home))?;
    f(&mut w)?;
    w.at(db.node_root(), osis::core::HOLDS).path::<osis::Strong>(osis::Path::root().elem(&osis::Strong(home))).remove()?;
    w.commit()?;
    Ok(())
}

/// A person's account (notes/accounts.md): the realm of the person's nodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Account {
    realm: Realm,
}

/// A node of an account and its role on the account (`Account::nodes`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccountNode {
    /// The node's actor.
    pub node: ActorId,
    /// Admin: it pairs and revokes nodes; write: it writes as the account, no more.
    pub role: Role,
}

/// The thing `db`'s node keeps its settings on, while it may write that: one revoked from it, or lowered, acts for nobody.
fn acted_for(db: &Reads) -> Result<Option<Tid>> {
    let Some(Weak(t)) = db.at(db.node_root(), SETTINGS).get()? else { return Ok(None) };
    let role = db.at(t, osis::core::GRANTS).get()?.unwrap_or_default().get(&db.actor()).map(|g| g.role);
    Ok((role >= Some(Role::Write)).then_some(t))
}

/// The key of an aspect of osis's own that only this clears.
fn core_key(ak: &str) -> Result<osis::Aspect<osis::Value>> {
    let key = osis::Ak::new(ak).ok().zip(osis::Schema::parse("", "revision 1;").ok()).and_then(|(ak, s)| s.key(&ak));
    match key {
        Some(osis::AnyKey::Aspect(k)) => Ok(k),
        _ => Err(Error::Invalid(format!("{ak} is no aspect of osis's own with a value"))),
    }
}

impl Account {
    /// Makes an account on `db`, a node acting for none yet, with its profile: the node becomes
    /// its first admin node, keeping its dial entry on both. `Invalid` on a node that acts for an
    /// account already; `Unsupported` on a client with an actor of its own. One cut short is finished by calling again.
    pub fn make(db: &Osis) -> Result<Account> {
        if let Some(a) = Account::of(db)? {
            return Err(Error::Invalid(format!("this node acts for {} already", a.actor())));
        }
        let (root, node) = (db.node_root(), db.actor());
        let thing = match acted_for(db)? {
            Some(a) if db.at(root, MAKING).get()? == Some(Weak(a)) => a,
            Some(a) => return Err(Error::Invalid(format!("this node acts for {a}, and not all of it is here yet"))),
            None => {
                let mut w = db.write();
                let a = w.create(node, None)?;
                w.at(root, osis::core::HOLDS).add(&osis::Strong(a))?;
                w.at(root, SETTINGS).set(&Weak(a))?;
                w.at(root, MAKING).set(&Weak(a))?;
                w.at(a, REALM).set(&schema::Realm { color: None })?;
                w.commit()?;
                a
            }
        };
        let actor = match db.actors(thing)?.first() {
            Some(a) => *a,
            None => db.make_actor(thing)?,
        };
        let home = match unnamed_home(db, actor)? {
            Some(h) => h,
            None => mint_home(db, actor, |w, home| {
                let profile = w.create(actor, None)?;
                w.at(home, osis::core::HOLDS).add(&osis::Strong(profile))?;
                w.at(home, PROFILE).set(&Weak(profile))?;
                w.at(profile, OF).set(&actor)
            })?,
        };
        let realm = Realm { thing, actor, home };
        realm.publish_dial(db)?;
        // named last: what `of` finds is whole
        name_home(db, thing, home, |w| w.at(root, MAKING).remove())?;
        Ok(Account { realm })
    }

    /// The account `db`'s node acts for, if any: the thing it keeps its settings on, which the
    /// node has write or admin on (as `nodes` counts it). None once it learns its
    /// revoke (`revoke_node`) or a lowering below write; `make` then makes it another.
    pub fn of(db: &Reads) -> Result<Option<Account>> {
        let Some(thing) = acted_for(db)? else { return Ok(None) };
        Ok(Realm::of(db, thing)?.map(|realm| Account { realm }))
    }

    /// The thing whose grants are the account's nodes. Nobody but them sees it: hand out `actor`.
    pub fn thing(&self) -> Tid {
        self.realm.thing
    }

    /// Who the person is to others ("me"): grant it what the person may reach from every node, and mint with it
    /// what the person makes.
    pub fn actor(&self) -> ActorId {
        self.realm.actor
    }

    /// What holds what the person makes and is shared.
    pub fn home(&self) -> Tid {
        self.realm.home
    }

    /// The account as a realm: its profile, contact links and contacts.
    pub fn realm(&self) -> Realm {
        self.realm
    }

    /// The account's nodes: the nodes' actors granted write or admin on it.
    pub fn nodes(&self, db: &Reads) -> Result<Vec<AccountNode>> {
        Ok(db.at(self.thing(), osis::core::GRANTS).get()?.unwrap_or_default().into_iter().filter(|(_, g)| g.role >= Role::Write).map(|(node, g)| AccountNode { node, role: g.role }).collect())
    }

    /// Revokes a node from the account (notes/accounts.md Revoking): its role revoked, erasing unless `o.keep_copy` says
    /// keep, and at once the account's keys replaced, so it acts as the person nowhere, with no other node online. Others
    /// see that the account's keys changed. The dial entries on the account and its profile are cleared, as none says whose
    /// it is: each node left puts its own back. It returns what is easy to forget: the
    /// account's links still working. The revoked node may have kept their text, so whoever holds it can
    /// read and join through each until its role is revoked, and ending them is the caller's choice.
    /// Calling it again finishes one cut short. `LeavesNoAdmin` for the last admin node, unless `o` says it is meant. `Permission` unless this node is an admin
    /// node of the account.
    pub fn revoke_node(&self, db: &Osis, node: ActorId, o: RoleOpts) -> Result<Vec<Link>> {
        let a = self.thing();
        let entries = || -> Result<()> {
            // each a write of its own: the account is written as the node, its profile as the account
            for t in std::iter::once(a).chain(self.realm.profile(db)?) {
                let mut w = db.write();
                w.at(t, core_key("dial.0")?).remove()?;
                w.commit()?;
            }
            let mut w = db.write();
            w.at(a, core_key("caps^.0")?).path::<osis::Value>(osis::p![node]).remove()?;
            w.commit()?;
            Ok(())
        };
        if db.role(a)? != Some(Role::Admin) {
            return Err(Error::Permission { thing: a, needs: Role::Admin });
        }
        let role = || db.set_role(a, node, None, RoleOpts { keep_copy: Some(o.keep_copy.unwrap_or(false)), ..o });
        if node == db.actor() {
            if !o.leave_adminless && !db.at(a, osis::core::GRANTS).get()?.unwrap_or_default().iter().any(|(n, g)| *n != node && g.role == Role::Admin) {
                return Err(Error::LeavesNoAdmin(a));
            }
            // a node revoking itself drops its entries first, while it may still write them
            let mut w = db.write();
            w.at(db.node_root(), DIAL_ON).remove()?;
            w.commit()?;
            entries()?;
            role()?;
        } else {
            role()?;
            entries()?;
        }
        db.links()
    }

    /// An offer to pair a new node, good once while the `Offering` is kept: the new node runs
    /// `pair` with it and the app carries its request back to `Offering::accept`. Whoever holds
    /// the offer can make their node a full admin node of the account until then: show it only
    /// to the new node, and drop the `Offering` once the pairing is given up.
    pub fn offer_pairing(&self, db: &Osis) -> Result<Offering> {
        let mut secret = [0u8; 32];
        crypto::Rng::fill_bytes(&mut crypto::OsRng, &mut secret);
        // the account's locator: the new node reaches the account by it once granted
        let locator = db.locator(self.thing())?;
        // the link the new node joins, so its coming is data here: to a thing of this node's,
        // empty and held only for the offer, so nothing of the account reaches the new node
        // before its grant, and nothing stays once the `Offering` goes
        let root = db.node_root();
        let mut w = db.write();
        let spot = w.create(db.actor(), None)?;
        w.at(root, osis::core::HOLDS).add(&osis::Strong(spot))?;
        w.commit()?;
        let link = db.make_link(spot, Role::Read, root, LinkOpts { until: None, single_use: true })?;
        let joined_by = link.actor().ok_or_else(|| Error::Invalid("a link that shares nothing".into()))?;
        let offer = PairOffer(pack(OFFER, &Value::List(vec![Value::Int(1), Value::Str(link.to_string()), Value::Str(locator.to_string()), Value::Bytes(secret.to_vec())])));
        Ok(Offering { db: db.clone(), account: *self, offer, secret, link: joined_by, spot })
    }
}

impl Realm {
    /// Keeps this node's dial entry on the account and its profile: its other nodes and its contacts dial it by these.
    fn publish_dial(&self, db: &Osis) -> Result<()> {
        let on = std::iter::once(self.thing).chain(self.profile(db)?).map(Weak).collect();
        let mut w = db.write();
        w.at(db.node_root(), DIAL_ON).set(&on)?;
        w.commit().map(drop)
    }
}

const OFFER: &str = "osis://pair/";
const REQUEST: &str = "osis://pair-request/";

/// A secret-bearing text form under a prefix: checked when parsed, redacted in `Debug`.
macro_rules! secret_text {
    ($(#[$m:meta])* $n:ident, $prefix:ident) => {
        $(#[$m])*
        #[derive(Clone, PartialEq, Eq)]
        pub struct $n(String);
        impl std::str::FromStr for $n {
            type Err = Error;
            fn from_str(s: &str) -> Result<$n> {
                let s = s.trim();
                unpack(s, $prefix).map(|_| $n(s.to_string()))
            }
        }
        impl std::fmt::Display for $n {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(&self.0)
            }
        }
        impl std::fmt::Debug for $n {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(concat!(stringify!($n), "(..)"))
            }
        }
    };
}

secret_text!(
    /// A short-lived offer to pair a new node, made on an existing one (holds a one-time
    /// secret: show it only to the new node).
    PairOffer, OFFER
);
secret_text!(
    /// The new node's answer to an offer, for `Offering::accept` on the offering node.
    PairRequest, REQUEST
);

fn pack(prefix: &str, v: &Value) -> String {
    format!("{prefix}{}", base::base64url::encode(&base::cbor::encode(v)))
}

fn unpack(s: &str, prefix: &str) -> Result<Vec<Value>> {
    let bad = || Error::Invalid("malformed pairing message".into());
    let b = s.strip_prefix(prefix).and_then(base::base64url::decode).ok_or_else(bad)?;
    match base::cbor::decode(&b, &base::cbor::Limits::new(base::format::MAX_OBJECT_DEPTH, b.len())).map_err(|_| bad())? {
        Value::List(items) if items.first() == Some(&Value::Int(1)) => Ok(items),
        _ => Err(bad()),
    }
}

fn mac(secret: &[u8; 32], purpose: &str, body: &Value) -> crypto::Secret32 {
    crypto::kdf::kdf(purpose, secret, &base::cbor::encode(body))
}

/// The message `[1, items.., tag]` with `prefix`; the tag MACs `[1, items..]`.
fn seal(prefix: &str, secret: &[u8; 32], purpose: &str, items: Vec<Value>) -> String {
    let mut v = vec![Value::Int(1)];
    v.extend(items);
    let tag = mac(secret, purpose, &Value::List(v.clone()));
    v.push(Value::bytes(tag.expose()));
    pack(prefix, &Value::List(v))
}

/// Whether an unpacked message's last item is its tag under `secret`.
fn tag_ok(secret: &[u8; 32], purpose: &str, items: &[Value]) -> bool {
    let Some((Value::Bytes(tag), body)) = items.split_last() else { return false };
    // Secret32's comparison takes constant time
    <[u8; 32]>::try_from(tag.as_slice()).is_ok_and(|t| mac(secret, purpose, &Value::List(body.to_vec())) == crypto::Secret32::from_bytes(t))
}

/// An open offer to pair a new node (`Account::offer_pairing`). Dropping it ends the offer's
/// link, and its things go here.
pub struct Offering {
    db: Osis,
    account: Account,
    offer: PairOffer,
    secret: [u8; 32],
    /// The link's actor.
    link: ActorId,
    /// The thing the link is to.
    spot: Tid,
}

impl Drop for Offering {
    fn drop(&mut self) {
        // best effort: a node closed meanwhile keeps them, its link listed by `links`
        let _ = self.db.set_role(self.spot, self.link, None, RoleOpts::default());
        let node = self.db.node_root();
        let mut w = self.db.write();
        let _ = w.at(node, osis::core::HOLDS).path::<osis::Strong>(osis::Path::root().elem(&osis::Strong(self.spot))).remove();
        let _ = w.commit();
    }
}

impl std::fmt::Debug for Offering {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Offering({})", self.account.thing())
    }
}

/// Waits until `check` of what `db` reads answers.
async fn until<T>(db: &Osis, check: impl Fn(&Reads) -> Result<Option<T>> + Send + Sync + 'static) -> Result<T> {
    let (check, waker) = (Arc::new(check), Arc::new(Mutex::new(None::<Waker>)));
    let (c, w) = (check.clone(), waker.clone());
    let _watch = db.watch(move |on| {
        // read for what it listens to; whoever waits reads it again
        let _ = on.read(|r| c(r).is_ok());
        if let Some(w) = w.lock().unwrap_or_else(|e| e.into_inner()).take() {
            w.wake();
        }
    });
    std::future::poll_fn(|cx| {
        *waker.lock().unwrap_or_else(|e| e.into_inner()) = Some(cx.waker().clone());
        check(db).transpose().map_or(Poll::Pending, Poll::Ready)
    })
    .await
}

impl Offering {
    /// The offer to carry to the new node.
    pub fn offer(&self) -> &PairOffer {
        &self.offer
    }

    /// Accepts the new node's request to this offer: once the new node's join of the offer's
    /// link is here (it joins on `Joining::finish`), makes it an admin node of the account and
    /// returns the node's actor. Until then the account is not written: an offer whose node never
    /// comes adds no node. The offer is used up. `Invalid` for a request to another offer;
    /// `Unsupported` on a client with an actor of its own.
    pub async fn accept(self, req: &PairRequest) -> Result<ActorId> {
        let db = &self.db;
        let items = unpack(&req.0, REQUEST)?;
        let malformed = || Error::Invalid("malformed pairing request".into());
        let [_, node, Value::Bytes(_)] = items.as_slice() else { return Err(malformed()) };
        if !tag_ok(&self.secret, "osis pair request", &items) {
            return Err(Error::Invalid("pairing request matches no open offer".into()));
        }
        let node = node.as_array().map(ActorId::from_bytes).ok_or_else(malformed)?;
        let a = self.account.thing();
        // only an admin node pairs: a grant by any other is invalid wherever it lands, and would
        // hand the new node an offer of nothing
        if db.role(a)? != Some(Role::Admin) {
            return Err(Error::Permission { thing: a, needs: Role::Admin });
        }
        // the grant waits for the node's join of the link: only who has the offer writes
        // one, and the request, which only another who has it could forge, names the node
        let k = self.spot;
        until(db, move |r| Ok((r.at(k, osis::core::GRANTS).get()?.unwrap_or_default().contains_key(&node) && r.knows(node)?).then_some(()))).await?;
        db.set_role(a, node, Some(Grant { role: Role::Admin, may_grant: false, history: true }), Default::default())?;
        Ok(node)
    }
}

/// A new node pairing into an account (`pair`).
pub struct Joining {
    db: Osis,
    link: Link,
    locator: Link,
    account: Tid,
    request: PairRequest,
}

impl std::fmt::Debug for Joining {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Joining({})", self.db.node_root())
    }
}

/// Starts pairing `db`, a node that acts for no account (`Invalid` otherwise), as a node of the account that made `offer`:
/// returns the request to carry to the offering node and `Joining::finish`.
pub fn pair(db: Osis, offer: &PairOffer) -> Result<Joining> {
    if Account::of(&db)?.is_some() {
        return Err(Error::Invalid("this node acts for an account already".into()));
    }
    let items = unpack(&offer.0, OFFER)?;
    let malformed = || Error::Invalid("malformed pairing offer".into());
    let [_, Value::Str(link), Value::Str(locator), Value::Bytes(secret)] = items.as_slice() else { return Err(malformed()) };
    let (link, locator): (Link, Link) = (link.parse()?, locator.parse()?);
    let account = locator.target();
    let secret: [u8; 32] = secret.as_slice().try_into().map_err(|_| malformed())?;
    let request = PairRequest(seal(REQUEST, &secret, "osis pair request", vec![Value::bytes(db.actor().as_bytes())]));
    Ok(Joining { db, link, locator, account, request })
}

impl Joining {
    /// The request to carry to the offering node.
    pub fn request(&self) -> &PairRequest {
        &self.request
    }

    /// Joins the offer's link at the offering node, and returns the node, now a node of the
    /// account, with the account: once the offering node has accepted its request and it
    /// reaches the account, at the offering node or any other of the account's, and may act as the person.
    pub async fn finish(self) -> Result<(Osis, Account)> {
        let node = self.db.node_root();
        // the strong to the account comes with reaching it (`redeem`): one written before would
        // name a thing not held yet; the setting keeps the account's locator followed until then
        let mut w = self.db.write();
        w.at(node, SETTINGS).set(&Weak(self.account))?;
        w.commit()?;
        // the join the offering node waits on before it grants
        let spot = self.db.redeem(&self.link, node).await?;
        self.db.redeem(&self.locator, node).await?;
        // the offer's things served only the pairing: they go here, as at the offering node
        let mut w = self.db.write();
        w.at(node, osis::core::HOLDS).path::<osis::Strong>(osis::Path::root().elem(&osis::Strong(spot))).remove()?;
        w.commit()?;
        // the account's home names itself on it, and is read as its actor, whose keys come with the grant
        let (db, a) = (&self.db, self.account);
        let realm = until(db, move |r| {
            let Some(realm) = r.at(a, HOME).get()?.map(|_| Realm::of(r, a)).transpose()?.flatten() else { return Ok(None) };
            Ok(realm.profile(r)?.map(|_| realm))
        })
        .await?;
        realm.publish_dial(db)?;
        Ok((self.db, Account { realm }))
    }
}
