//! Clients of this node by a secret (notes/client-port.md §3): `clients^.0` on the node root
//! (spec/data-model.md §9, spec/sync-set.md §1) lists an actor per client, with
//! the hash of its bearer secret and its end. The node mints a thing for it, as whom it writes the thing that keeps it, and
//! that thing's actor is the client: the node acts as it for the client's session (the client port, spec/wire.md §11.2). What
//! the client may read and write is that actor's grants, nothing else. `clients^.0` is admin-only on the node root, which the
//! node alone holds admin on unless it grants it: an entry makes the node act as whom it names, so it is no setting a sibling
//! writes (unlike `caps^.0`, spec/sync-set.md §1: a sibling naming the node's actor, or another account of the node, would sign as
//! the node).

use crate::error::{Error, Result};
use crate::handle::Osis;
use osis_base::{ActorId, Role, Tid, Value, Time};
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
}

/// A client with an actor of its own (`Osis::add_client`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Client {
    /// Whom the node acts as for it: grant that one what the client may reach.
    pub actor: ActorId,
    /// When its sessions end (none: they do not).
    pub until: Option<Time>,
}

impl Osis {
    /// Registers a client and returns the actor it is, which can be granted to,
    /// and the secret, shown only here. Grants decide what the client reaches
    /// (it starts with none).
    ///
    /// It is kept on `kept_on`, a thing this node has admin on (`Permission` otherwise): this node acts as the client only while
    /// it has that role. Name a thing of the account this node acts for, and revoking the node from the account ends what
    /// its clients do. An `until` not in the future is `Invalid`.
    /// `Unsupported` on a client with an actor of its own.
    pub fn add_client(&self, kept_on: Tid, until: Option<Time>) -> Result<(ActorId, ClientSecret)> {
        if !self.has_store() {
            return self.forward(crate::port::method::ADD_CLIENT, (kept_on, until));
        }
        let now = self.engine(|e| e.wall());
        if until.is_some_and(|u| u <= now) {
            return Err(Error::Invalid("a client's until must be in the future".into()));
        }
        if self.role_on(kept_on)?.is_none_or(|r| r < Role::Admin) {
            return Err(Error::Permission { tid: kept_on, needs: Role::Admin });
        }
        let secret = ClientSecret::generate();
        // Invariant: the node has the client's keys only by its role on the thing behind the client, which it has as whom it
        // writes `kept_on`, never by a grant of its own: so a node revoked from the account can act as none of its clients
        // (notes/accounts.md Revoking). `kept_on` holds the thing by a strong: its readers may hold it, and what only this node
        // held of it would have no source, so no wait on everything would end.
        let actor = self.locked(|l| -> Result<ActorId> {
            let e = l.engine();
            // all land at once: a crash leaves no client half made
            e.stage();
            let made = (|| {
                let admin = crate::share::writes_as(e, kept_on)?;
                let rec = e.thing_record(admin, None);
                let mut m = osis_engine::Mutation::new();
                let thing = m.create(rec);
                m.op(kept_on, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(thing)) })?;
                e.write(m)?;
                let (actor, _) = e.make_actor(&thing)?;
                let mut m = osis_engine::Mutation::new();
                let entry = ct::Client { secret_hash: osis_base::hash::hash(secret.expose()), until, thing: osis_base::Weak(thing) };
                m.op(e.root(), &ct::CLIENTS, PathOp { path: vec![PathSeg::Key(actor.to_value())], op: Op::Set(entry.to_value()) })?;
                e.write(m)?;
                Ok(actor)
            })();
            let landed = e.land();
            made.and_then(|a| landed.map(|()| a).map_err(Error::from))
        })?;
        Ok((actor, secret))
    }

    /// The clients registered with `add_client`.
    /// `Unsupported` on a client with an actor of its own.
    pub fn clients(&self) -> Result<Vec<Client>> {
        if !self.has_store() {
            return self.forward(crate::port::method::CLIENTS, ());
        }
        Ok(self.at(self.inner.root, ct::CLIENTS).get()?.unwrap_or_default().into_iter().map(|(actor, c)| Client { actor, until: c.until }).collect())
    }

    /// Removes a client: its sessions end at once, its actor loses every role it holds, then
    /// the entry goes. `false` when there is no entry. The entry stays, ended, until every role is
    /// gone, so a failure or a crash halfway is retried by calling this again.
    ///
    /// Nothing the client wrote is undone: all of it went through this node. It keeps no copy, as no
    /// node is its own. Fails where this node may not revoke one of its roles.
    /// `Unsupported` on a client with an actor of its own.
    pub fn remove_client(&self, actor: ActorId) -> Result<bool> {
        if !self.has_store() {
            return self.forward(crate::port::method::REMOVE_CLIENT, (actor,));
        }
        let node = self.inner.root;
        let Some(e) = self.at(node, ct::CLIENTS).get()?.unwrap_or_default().remove(&actor) else { return Ok(false) };
        let thing = e.thing.0;
        // ended under any clock: one moved back revives no half-removed client
        let ended = Some(Time(0));
        if e.until != ended {
            let mut w = self.write();
            w.at(node, ct::CLIENTS).path(p![actor]).set(&ct::Client { until: ended, ..e })?;
            w.commit()?;
        }
        for t in self.engine(|x| x.grants_of(actor)) {
            self.engine(|x| x.lower(&t, &Lowering { actor, new: None, retain: None }))?;
        }
        // let go where it is held, while this node may still write there
        let kept_on: Vec<Tid> = self.backlinks(thing, &crate::BacklinkQuery { aspect: Some(crate::read::ak_of(&ct::HOLDS)?), ..Default::default() })?.backlinks.into_iter().map(|b| b.tid).collect();
        for k in kept_on {
            if self.role_on(k)? >= Some(Role::Write) {
                let mut w = self.write();
                w.at(k, crate::core::HOLDS).path::<crate::Strong>(crate::Path::root().elem(&crate::Strong(thing))).remove()?;
                w.commit()?;
            }
        }
        let mut w = self.write();
        w.at(node, ct::CLIENTS).path::<crate::Value>(p![actor]).remove()?;
        w.commit()?;
        Ok(true)
    }

    /// A new bearer secret for a client: the old one stops working, and its live connections end; the
    /// actor and its grants stay. `Invalid` when there is no entry.
    /// `Unsupported` on a client with an actor of its own.
    pub fn rotate_client_secret(&self, actor: ActorId) -> Result<ClientSecret> {
        if !self.has_store() {
            return self.forward(crate::port::method::ROTATE_CLIENT_SECRET, (actor,));
        }
        let node = self.inner.root;
        let e = self.at(node, ct::CLIENTS).get()?.unwrap_or_default().remove(&actor).ok_or_else(|| Error::Invalid(format!("no client {actor}")))?;
        let secret = ClientSecret::generate();
        let mut w = self.write();
        w.at(node, ct::CLIENTS).path(p![actor]).set(&ct::Client { secret_hash: osis_base::hash::hash(secret.expose()), ..e })?;
        w.commit()?;
        Ok(secret)
    }
}
