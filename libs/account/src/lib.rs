//! Realms and accounts over osis (schema/realm.osis): arrangements of ordinary things, read by no
//! rule of core. A realm is a thing whose actors are its members (`Realm`); what is made in it is
//! minted with it as admin and held from its `holds.0`. A person's account (notes/accounts.md)
//! is a realm its nodes hold admin (pair, remove) or write on, each writing as its own node thing
//! through it: the person's home. It holds its profile (what its contacts read about the person;
//! not public unless the app grants the public read on it). Contacts are made by links
//! (`Realm::contact_link`, `Realm::add_contact`): one redemption makes each side known to the other,
//! so each may grant the other roles. "Me", for a person, is the account
//! (`Account::thing`); a node itself is its node thing (`Osis::node`).
//!
//! Pairing a new node is transport-agnostic: the app carries two texts between the nodes (a QR
//! code, the clipboard, a local socket), the pairing channel of notes/accounts.md: the offer
//! (a single-use link to an empty thing made for the offer and the account's locator, each naming
//! where to reach the offering node, the account's profile, and a one-time secret) and the new node's request (its node thing,
//! authenticated by the secret). The new node joins the offer's link; only
//! once the offering node holds that join is it granted.

#![forbid(unsafe_code)]

use osis_base as base;
use osis_crypto as crypto;
use osis::core::{CAPS, DIAL, NAME, RETENTION, RetentionSetting, SETTINGS};
use osis::{ActorKind, Error, GrantOpts, Link, LinkId, LinkInfo, LinkOpts, Osis, ReadOnly, Result, Role, SetRoleOpts, Store, Tid, Value, Weak};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

/// Typed keys of schema/realm.osis.
#[allow(dead_code, clippy::all)]
pub mod schema {
    use osis::generated as osis_schema;
    include!(concat!(env!("OUT_DIR"), "/realm.rs"));
}

use schema::{CONTACTS, OF, PROFILE, REALM};

/// A realm (schema/realm.osis): a thing whose actors are its members, at their roles. Members
/// are added by `Osis::grant` or a link, changed and removed by `Osis::set_role`; a thing is
/// shared into it by a grant to it. Its admins are equals: its mint admin's grant is removed like
/// any. An account is one (`Account::realm`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Realm {
    thing: Tid,
}

impl Realm {
    /// The realm `thing` is (marked `realm:realm^.0`, or an account).
    pub fn at(thing: Tid) -> Realm {
        Realm { thing }
    }

    /// Makes a realm named `name` in `within` (a realm or the person's account): minted with
    /// `within` as admin, so `within`'s members are its first, and held from its `holds.0`. A
    /// member removed keeps a read-only copy of what they could read unless their remover says
    /// otherwise.
    pub fn make(db: &Osis, within: Realm, name: &str) -> Result<Realm> {
        let mut w = db.write();
        let r = w.create_actor(within.thing)?;
        w.hold(within.thing, r)?;
        w.at(r, REALM).set(&schema::Realm { color: None })?;
        w.at(r, NAME).set(&name.to_string())?;
        w.at(r, RETENTION).set(&RetentionSetting { retain_copies: true, ..RetentionSetting::default() })?;
        w.commit()?;
        Ok(Realm { thing: r })
    }

    /// The realm itself, as an actor: grant it a role on a thing to share the thing into
    /// it; mint with it as admin to make a thing in it.
    pub fn thing(&self) -> Tid {
        self.thing
    }

    /// The realm's profile: what its contacts read about it, so its admins write what they may
    /// know of the realm there (`name.0`, `contact:*`). `None` where it has none, or on a node
    /// paired a moment ago that holds none of the account yet.
    pub fn profile(&self, db: &ReadOnly) -> Result<Option<Tid>> {
        Ok(db.at(self.thing, PROFILE).get()?.map(|w| w.0))
    }

    /// A link making its redeemer a contact (`add_contact`): read on the realm's profile, single
    /// use (the link's thing is then the two realms' alone: a reader of a thing sees who holds a role on it),
    /// ending at `until` if given. Whoever redeems it reads the profile and holds a role on the
    /// link's thing, so each side knows the other and may grant it roles. Until
    /// redeemed, whoever holds its text may read the profile: hand it over as a secret, and end
    /// it (`Osis::end_link`, among `Osis::links`) once it is not wanted.
    pub fn contact_link(&self, db: &Osis, until: Option<osis::Time>) -> Result<Link> {
        let p = self.profile(db)?.ok_or_else(|| Error::Invalid("the realm's profile is not here yet".into()))?;
        db.make_link(p, Role::Read, self.thing, LinkOpts { until, single_use: true })
    }

    /// Redeems a contact link (`contact_link`) for the realm: holds the profile it names, records
    /// it, and returns the contact's realm once it is known here, usable in `grant`. The realm is
    /// the profile's `realm:of.0`, taken only where it is a direct admin of the profile (a writer
    /// of the profile cannot name another). Waits for the link's node meanwhile (wrap it in a
    /// timeout).
    pub async fn add_contact(&self, db: &Osis, link: &Link) -> Result<Tid> {
        let p = db.redeem(link, self.thing).await?;
        // the profile's content comes with its sync, once joined. Being synced alone says nothing: another node of
        // this account reads the profile too by then, and may be the one source connected, holding nothing of it
        let mut synced = std::pin::pin!(db.wait_synced(osis::SyncScope::Thing(p)));
        let who = until(
            |wake| db.on_thing_change(p, move |_, _| wake()),
            |cx| {
                if let Some(of) = db.at(p, OF).get()? {
                    return Ok(Some(of.0));
                }
                if db.has_content(p)?
                    && let Poll::Ready(r) = synced.as_mut().poll(cx)
                {
                    r?;
                    return Err(Error::Invalid("contact link: its profile names no realm".into()));
                }
                Ok(None)
            },
        )
        .await?;
        let admin = db.actors(p)?.into_iter().any(|h| h.actor == who && h.through.is_empty() && h.role == Role::Admin);
        if !admin {
            return Err(Error::Invalid("contact link: its profile names a realm that is no admin of it".into()));
        }
        db.wait_known(who).await?;
        let mut w = db.write();
        w.at(self.thing, CONTACTS).path(osis::p![Weak(who)]).set(&Weak(p))?;
        w.commit()?;
        Ok(who)
    }

    /// The profile of a realm this realm added as a contact, if any.
    pub fn profile_of(&self, db: &ReadOnly, realm: Tid) -> Result<Option<Tid>> {
        Ok(db.at(self.thing, CONTACTS).get()?.and_then(|m| m.get(&Weak(realm)).map(|w| w.0)))
    }

    /// Removes a contact (`add_contact`): the realm leaves the link's thing it joined by (or the
    /// profile, where granted on it), it holds the profile no more, and the record goes. The
    /// contact is known to this realm by it no more. Nothing when `realm` is no contact.
    pub fn remove_contact(&self, db: &Osis, realm: Tid) -> Result<()> {
        let Some(p) = self.profile_of(db, realm)? else { return Ok(()) };
        let ways: std::collections::BTreeSet<Tid> = db.actors(p)?.into_iter().filter(|h| h.actor == self.thing).map(|h| h.through.first().copied().unwrap_or(p)).collect();
        for t in &ways {
            db.leave(self.thing, *t, SetRoleOpts::default())?;
        }
        let mut w = db.write();
        // a link's thing still held would keep the contact's account known here
        for t in ways.into_iter().chain([p]) {
            w.unhold(self.thing, t)?;
        }
        w.at(self.thing, CONTACTS).path(osis::p![Weak(realm)]).remove()?;
        w.commit()?;
        Ok(())
    }
}

/// A person's account (notes/accounts.md): a realm, the person's home.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Account {
    thing: Tid,
}

/// A node of an account and its role on the account (`Account::nodes`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccountNode {
    /// Its node thing.
    pub node: Tid,
    /// Admin: it pairs and removes nodes; write: it writes as the account, no more.
    pub role: Role,
}

impl Account {
    /// Makes an account on `db`, a node acting for none yet, with its profile: the node becomes
    /// its first admin node, keeping its dial entry on both. `Invalid` on a node that acts for an
    /// account already; `Unsupported` on a client with a thing of its own.
    pub fn make(db: &Osis) -> Result<Account> {
        if let Some(a) = Account::of(db)? {
            return Err(Error::Invalid(format!("this node acts for {} already", a.thing)));
        }
        let node = db.node();
        // A and its profile, held: A by the node thing, naming A its settings thing, the profile
        // by A, in one transaction (notes/accounts.md Minting)
        let mut w = db.write();
        let a = w.create_actor(node)?;
        let profile = w.create_actor(a)?;
        w.hold(node, a)?;
        w.at(node, SETTINGS).set(&Weak(a))?;
        w.at(a, REALM).set(&schema::Realm { color: None })?;
        w.hold(a, profile)?;
        w.at(a, PROFILE).set(&Weak(profile))?;
        w.at(profile, OF).set(&Weak(a))?;
        w.commit()?;
        db.publish_dial_on(&[a, profile])?;
        Ok(Account { thing: a })
    }

    /// The account `db`'s node acts for, if any: the thing it keeps its settings on, which its
    /// node thing holds write or admin on (as `nodes` counts it). None once it learns its
    /// removal (`remove_node`) or a lowering below write; `make` then makes it another.
    pub fn of(db: &ReadOnly) -> Result<Option<Account>> {
        Ok(db.settings_thing()?.map(|thing| Account { thing }))
    }

    /// The account itself: what a person is, as an actor ("me" for a person), and their
    /// home. Grant it what the person may reach from every node; mint what the person makes with
    /// it as admin and hold it from its `holds.0`.
    pub fn thing(&self) -> Tid {
        self.thing
    }

    /// The account as a realm: its profile, contact links and contacts.
    pub fn realm(&self) -> Realm {
        Realm { thing: self.thing }
    }

    /// The account's nodes: the node things granted write or admin on it. The others on it (a
    /// realm, a client's thing) are none, nor is one not known here to be a node (`ActorKind::Unknown`).
    pub fn nodes(&self, db: &ReadOnly) -> Result<Vec<AccountNode>> {
        let direct = db.actors(self.thing)?.into_iter().filter(|h| h.through.is_empty() && h.kind == ActorKind::Node && h.role >= Role::Write);
        Ok(direct.filter_map(|h| Some(AccountNode { node: h.actor.thing()?, role: h.role })).collect())
    }

    /// Removes a node from the account (notes/accounts.md Revoking): its role removed, erasing unless `o.retain_copy` says retain, and its dial and settings
    /// entries on the account and its profile dropped. It returns what is easy to forget: the
    /// account's links still working. The removed node may have kept their text, so whoever holds it can
    /// read and join through each until `end_link`, and ending them is the caller's choice.
    /// None when `node` was not one of the account's (its entries dropped where they stand). `Permission` unless this node is an admin
    /// node of the account; `Unsupported` on a client with a thing of its own.
    pub fn remove_node(&self, db: &Osis, node: Tid, o: SetRoleOpts) -> Result<Vec<LinkInfo>> {
        let a = self.thing;
        // its entries go whenever they stand, so a removal stopped halfway ends by calling again
        let entries = || -> Result<()> {
            let mut w = db.write();
            for t in std::iter::once(a).chain(self.realm().profile(db)?) {
                if db.at(t, DIAL).get()?.is_some_and(|d| d.contains_key(&Weak(node))) {
                    w.at(t, DIAL).path(osis::p![Weak(node)]).remove()?;
                }
            }
            if db.at(a, CAPS).get()?.is_some_and(|c| c.contains_key(&Weak(node))) {
                w.at(a, CAPS).path(osis::p![Weak(node)]).remove()?;
            }
            w.commit()?;
            Ok(())
        };
        if !db.grants(a)?.contains_key(&node.into()) {
            entries()?;
            return Ok(Vec::new());
        }
        let role = || db.set_role(a, node, None, SetRoleOpts { retain_copy: Some(o.retain_copy.unwrap_or(false)), ..o });
        // a node removing itself drops its entries first, while it may still write A
        if node == db.node() {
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
        let profile = self.realm().profile(db)?.ok_or_else(|| Error::Invalid("the account's profile is not here yet".into()))?;
        let mut secret = [0u8; 32];
        crypto::RngCore::fill_bytes(&mut crypto::OsRng, &mut secret);
        // the account's locator: the new node reaches the account by it once granted
        let locator = db.locator(self.thing)?;
        // the link the new node joins, so its coming is data here: to a thing of this node's,
        // empty and held only for the offer, so nothing of the account reaches the new node
        // before its grant, and nothing stays once the `Offering` goes
        let node = db.node();
        let mut w = db.write();
        let spot = w.create(node, None)?;
        w.hold(node, spot)?;
        w.commit()?;
        let link = db.make_link(spot, Role::Read, node, LinkOpts { until: None, single_use: true })?;
        let link_id = link.id()?;
        let offer = PairOffer(pack(OFFER, &Value::List(vec![Value::Int(1), Value::Str(link.to_string()), Value::Str(locator.to_string()), Value::bytes(profile.as_bytes()), Value::Bytes(secret.to_vec())])));
        Ok(Offering { db: db.clone(), account: *self, offer, secret, link: link_id, spot })
    }
}

const OFFER: &str = "osis://pair/";
const REQUEST: &str = "osis://pair-request/";

/// A secret-bearing text form: checked by `$parse` when parsed (`parse` reads it), redacted in `Debug`.
macro_rules! secret_text {
    ($(#[$m:meta])* $n:ident, $inner:ty, $parse:expr) => {
        $(#[$m])*
        #[derive(Clone, PartialEq, Eq)]
        pub struct $n($inner);
        impl std::str::FromStr for $n {
            type Err = Error;
            fn from_str(s: &str) -> Result<$n> {
                ($parse)(s.trim()).map($n)
            }
        }
        impl std::fmt::Display for $n {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.0.fmt(f)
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
    PairOffer, String, |s: &str| unpack(s, OFFER).map(|_| s.to_string())
);
secret_text!(
    /// The new node's answer to an offer, for `Offering::accept` on the offering node.
    PairRequest, String, |s: &str| unpack(s, REQUEST).map(|_| s.to_string())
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
    link: LinkId,
    /// The thing the link is to.
    spot: Tid,
}

impl Drop for Offering {
    fn drop(&mut self) {
        // best effort: a node closed meanwhile keeps them, its link listed by `links`
        let _ = self.db.end_link(self.link);
        let node = self.db.node();
        let mut w = self.db.write();
        let _ = w.unhold(node, self.spot).and_then(|_| w.unhold(node, self.link.thing()));
        let _ = w.commit();
    }
}

impl std::fmt::Debug for Offering {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Offering({})", self.account.thing)
    }
}

/// Waits until `check` answers, asking it now and at each wake of the listener `listen` starts.
async fn until<T>(listen: impl FnOnce(Box<dyn Fn() + Send>) -> Result<osis::Subscription>, mut check: impl FnMut(&mut Context<'_>) -> Result<Option<T>>) -> Result<T> {
    let waker = Arc::new(Mutex::new(None::<Waker>));
    let w = waker.clone();
    let _sub = listen(Box::new(move || {
        if let Some(w) = w.lock().unwrap_or_else(|e| e.into_inner()).take() {
            w.wake();
        }
    }))?;
    std::future::poll_fn(|cx| {
        *waker.lock().unwrap_or_else(|e| e.into_inner()) = Some(cx.waker().clone());
        check(cx).transpose().map_or(Poll::Pending, Poll::Ready)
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
    /// returns its node thing. Until then the account is not written: an offer whose node never
    /// comes adds no node. The offer is used up. `Invalid` for a request to another offer;
    /// `Unsupported` on a client with a thing of its own.
    pub async fn accept(self, req: &PairRequest) -> Result<Tid> {
        let db = &self.db;
        let items = unpack(&req.0, REQUEST)?;
        let malformed = || Error::Invalid("malformed pairing request".into());
        let [_, node, Value::Bytes(_)] = items.as_slice() else { return Err(malformed()) };
        if !tag_ok(&self.secret, "osis pair request", &items) {
            return Err(Error::Invalid("pairing request matches no open offer".into()));
        }
        let node = node.as_array().map(Tid::from_bytes).ok_or_else(malformed)?;
        let a = self.account.thing;
        // only an admin node pairs: a grant by any other is invalid wherever it lands, and would
        // hand the new node an offer of nothing
        if db.role_on(a)? != Some(Role::Admin) {
            return Err(Error::Permission { tid: a, needs: Role::Admin });
        }
        // the grant waits for the node's join of the link: only a holder of the offer writes
        // one, and the request, which only another holder of it could forge, names the node
        let k = self.link.thing();
        until(|wake| db.on_grants_change(k, move |_, _| wake()), |_| Ok(db.grants(k)?.contains_key(&node.into()).then_some(()))).await?;
        db.wait_known(node).await?;
        db.grant(a, node, Role::Admin, GrantOpts::default())?;
        Ok(node)
    }
}

/// A new node pairing into an account (`pair`).
pub struct Joining {
    db: Osis,
    link: Link,
    locator: Link,
    account: Tid,
    profile: Tid,
    request: PairRequest,
}

impl std::fmt::Debug for Joining {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Joining({})", self.db.node())
    }
}

/// Starts pairing a fresh store as a new node of the account that made `offer`: returns the
/// request to carry to the offering node and `Joining::finish`.
pub fn pair(store: Store, offer: &PairOffer, cfg: osis::Config) -> Result<Joining> {
    let items = unpack(&offer.0, OFFER)?;
    let malformed = || Error::Invalid("malformed pairing offer".into());
    let [_, Value::Str(link), Value::Str(locator), profile, Value::Bytes(secret)] = items.as_slice() else { return Err(malformed()) };
    let (link, locator): (Link, Link) = (link.parse()?, locator.parse()?);
    let (account, profile) = (locator.target()?, profile.as_array().map(Tid::from_bytes).ok_or_else(malformed)?);
    let secret: [u8; 32] = secret.as_slice().try_into().map_err(|_| malformed())?;
    let db = Osis::create(store, cfg)?;
    let request = PairRequest(seal(REQUEST, &secret, "osis pair request", vec![Value::bytes(db.node().as_bytes())]));
    Ok(Joining { db, link, locator, account, profile, request })
}

impl Joining {
    /// The request to carry to the offering node.
    pub fn request(&self) -> &PairRequest {
        &self.request
    }

    /// Joins the offer's link at the offering node, and returns the node, now a node of the
    /// account, with the account: once the offering node has accepted its request and it
    /// reaches the account, at the offering node or any other of the account's.
    pub async fn finish(self) -> Result<(Osis, Account)> {
        let node = self.db.node();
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
        w.unhold(node, spot)?;
        w.unhold(node, self.link.id()?.thing())?;
        w.commit()?;
        self.db.publish_dial_on(&[self.account, self.profile])?;
        Ok((self.db, Account { thing: self.account }))
    }
}
