//! Clients of this node by a secret (notes/client-port.md §3): `clients^.0` on the node thing
//! (spec/data-model.md §9, spec/sync-set.md §1) lists a thing per client, by a weak, with
//! the hash of its bearer secret
//! and its end. The node mints the thing (minted with the admin `add_client` names, the account where
//! the node acts for one, like a link's K) and acts as it for the client's session (the client port, spec/wire.md §11.2); what the client may read and write is
//! that thing's grants, nothing else. `clients^.0` is admin-only on the node thing, which the node
//! alone holds admin on unless it grants it: an entry makes the node sign as its node thing for
//! the thing it names, so it is no setting a sibling writes (unlike
//! `caps^.0`, spec/sync-set.md §1: a sibling naming the node thing, or another account of the
//! node, would sign as the node).

use crate::error::{Error, Result};
use crate::handle::Osis;
use osis_base::{Role, Tid, Value, Time};
use osis_crdt::{Op, PathOp, PathSeg};
use osis_crypto::Secret32;
use osis_engine::flows::Lowering;
use osis_schema::core_types as ct;
use osis_schema::{Codec, p};

/// A client's bearer secret: shown once by `add_client` and `rotate_client_secret`; osis keeps
/// only its hash. Whoever holds it is the client. `Debug` is redacted; zeroized on drop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientSecret(pub(crate) Secret32);

impl ClientSecret {
    fn generate() -> ClientSecret {
        ClientSecret(Secret32::random(&mut osis_crypto::OsRng))
    }

    /// A secret from its 32 bytes, as `expose` gave them.
    pub fn from_bytes(b: [u8; 32]) -> ClientSecret {
        ClientSecret(Secret32::from_bytes(b))
    }

    /// The secret's bytes, to hand to the client.
    pub fn expose(&self) -> &[u8; 32] {
        self.0.expose()
    }

    fn entry(&self, until: Option<Time>) -> ct::Client {
        ct::Client { secret_hash: osis_base::hash::hash(self.expose()), until }
    }
}

/// A client with a thing of its own (`Osis::add_client`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Client {
    /// The thing the node acts as for it: grant it what the client may reach.
    pub thing: Tid,
    /// When its sessions end (none: they do not).
    pub until: Option<Time>,
}

impl Osis {
    /// Registers a client: a new thing minted with admin `admin`, which can be granted to.
    /// Returns the thing and the secret, shown only here. Grants decide what the client reaches
    /// (it starts with none).
    ///
    /// This node acts as the client only through `admin`, so the client acts for whoever
    /// administers `admin` and no longer than this node administers it: name the account this
    /// node acts for, and removing the node from the account ends what its clients do there.
    /// `Permission` unless this node administers `admin` (minting the thing writes its keys and
    /// steps, admin-only); an `until` not in the future is `Invalid`.
    /// `Unsupported` on a client with a thing of its own.
    pub fn add_client(&self, admin: Tid, until: Option<Time>) -> Result<(Tid, ClientSecret)> {
        if !self.has_store() {
            return self.forward(crate::port::method::ADD_CLIENT, (admin, until));
        }
        let now = self.now()?;
        if until.is_some_and(|u| u <= now) {
            return Err(Error::Invalid("a client's until must be in the future".into()));
        }
        if self.role_on(admin)?.is_none_or(|r| r < Role::Admin) {
            return Err(Error::Permission { tid: admin, needs: Role::Admin });
        }
        let secret = ClientSecret::generate();
        let entry = secret.entry(until);
        let n = self.inner.node;
        // Invariant: the node reaches the thing only through `admin` (its path to it, then the
        // thing's record grant: spec/permissions.md §1.4 Path), never by a grant of its own, so the
        // thing acts for `admin` no longer than the node may (a node removed from the account,
        // notes/accounts.md Removing, loses its clients' roles there by the ordinary rules).
        // `admin` holds the thing by a strong, as it does a link's: its readers may hold it, and what
        // only this node held of it would have no source, so no wait on everything would end. The node
        // thing lists it as a client. All in the transaction minting it (spec/sync-set.md §2 Minting a
        // thing), so a failed call minted nothing and calling it again mints one thing
        let thing = self.engine(|e| {
            let (ts, _) = e.mint_actors(&[osis_engine::MintAdmin::Thing(admin)], |ts| {
                let mut m = osis_engine::Mutation::new();
                for t in ts {
                    m.op(admin, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(*t)) })?;
                    m.op(n, &ct::CLIENTS, PathOp { path: vec![PathSeg::Key(Value::Weak(*t))], op: Op::Set(entry.to_value()) })?;
                }
                Ok(vec![m])
            })?;
            ts.first().copied().ok_or(osis_engine::Error::Misuse("one minted"))
        })?;
        Ok((thing, secret))
    }

    /// The clients registered with `add_client`.
    /// `Unsupported` on a client with a thing of its own.
    pub fn clients(&self) -> Result<Vec<Client>> {
        if !self.has_store() {
            return self.forward(crate::port::method::CLIENTS, ());
        }
        Ok(self.at(self.inner.node, ct::CLIENTS).get()?.unwrap_or_default().into_iter().map(|(thing, c)| Client { thing: thing.into(), until: c.until }).collect())
    }

    /// Removes a client: its sessions end at once, its thing loses every role it holds, then
    /// the entry goes. `false` when there is no entry. The entry stays, ended, until every role is
    /// gone, so a failure or a crash halfway is retried by calling this again.
    ///
    /// Unlike `set_role` and `remove_node`, this takes no options and never waits: all a client
    /// wrote went through this node, so there is nothing elsewhere to catch up on, and a client's
    /// thing has no node to keep a copy. A role this node may not remove fails here.
    /// `Unsupported` on a client with a thing of its own.
    pub fn remove_client(&self, thing: Tid) -> Result<bool> {
        if !self.has_store() {
            return self.forward(crate::port::method::REMOVE_CLIENT, (thing,));
        }
        let node = self.inner.node;
        let Some(e) = self.at(node, ct::CLIENTS).get()?.unwrap_or_default().remove(&osis_base::Weak(thing)) else { return Ok(false) };
        // ended under any clock: one moved back revives no half-removed client
        let ended = Some(Time(0));
        if e.until != ended {
            let mut w = self.write();
            w.at(node, ct::CLIENTS).path(p![osis_base::Weak(thing)]).set(&ct::Client { until: ended, ..e })?;
            w.commit()?;
        }
        for t in self.engine(|x| x.grants_of(&thing)) {
            self.engine(|x| x.lower(&t, &Lowering { actor: thing.into(), new: None, retain: None }))?;
        }
        // let go where it is held, while this node may still write there
        let admin = self.engine(|x| x.core.created(&thing).and_then(|r| r.mint_admin()));
        if let Some(a) = admin
            && self.role_on(a)? >= Some(Role::Write)
            && self.holds(a, thing)?
        {
            let mut w = self.write();
            w.unhold(a, thing)?;
            w.commit()?;
        }
        let mut w = self.write();
        w.at(node, ct::CLIENTS).path(p![osis_base::Weak(thing)]).remove()?;
        w.commit()?;
        Ok(true)
    }

    /// A new bearer secret for a client: the old one stops working, and its live connections end; the
    /// thing and its grants stay. `Invalid` when there is no entry.
    /// `Unsupported` on a client with a thing of its own.
    pub fn rotate_client_secret(&self, thing: Tid) -> Result<ClientSecret> {
        if !self.has_store() {
            return self.forward(crate::port::method::ROTATE_CLIENT_SECRET, (thing,));
        }
        let node = self.inner.node;
        let e = self.at(node, ct::CLIENTS).get()?.unwrap_or_default().remove(&osis_base::Weak(thing)).ok_or_else(|| Error::Invalid(format!("no client {thing}")))?;
        let secret = ClientSecret::generate();
        let entry = secret.entry(e.until);
        let mut w = self.write();
        w.at(node, ct::CLIENTS).path(p![osis_base::Weak(thing)]).set(&entry)?;
        w.commit()?;
        Ok(secret)
    }
}
