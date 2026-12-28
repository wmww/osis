//! Structural validation of a resolved header (spec/wire.md §4, spec/commits.md §2, §4 Header faults, spec/history.md §3, spec/history.md §9).

use crate::cbor::strictly_ascending;
use crate::header::{EphClass, FOREVER, Form, Header, Kind, Links, aspect_order, purge_bytes};
use crate::retention::{CREATED, KEYS, PURGE, ROLES, SUCCESSION, VOUCHES, SNAPSHOT_PURGE_BY, EPHEMERAL_PURGE_BY, fixed_purge_by};
use crate::Error;
use osis_schema::PurgeBy;
use osis_schema::core_types::{is_role_aspect, never_compacted};

impl Header {
    /// Checks the rules of spec/commits.md §2, and the layout rules decoding leaves to this or a
    /// builder's input can break: sort orders, ranges, kinds and aspect classes, fixed retention,
    /// expiry, purge, list. Linked lists must be resolved first.
    pub fn validate(&self) -> Result<(), Error> {
        if !self.is_resolved() {
            return Err(Error::Missing);
        }
        let ord = |ok: bool, what: &'static str| if ok { Ok(()) } else { Err(Error::Malformed(what)) };
        ord(!self.aspects.is_empty(), "no aspects")?;
        ord(self.aspects.is_sorted_by(|a, b| aspect_order(&a.tid, a.ak.as_str()) < aspect_order(&b.tid, b.ak.as_str())), "aspects not sorted and distinct")?;
        ord(strictly_ascending(&self.purge, purge_bytes), "purge not sorted and distinct")?;
        // a role commit writes one thing, and says what its thing's list holds besides
        ord(self.role.is_some() == self.kind.is_role(), "what a role commit says, elsewhere or missing")?;
        if let Some(r) = &self.role {
            ord(self.things().len() == 1, "a role commit of other than one thing")?;
            ord(r.ordered(), "a role head's lists not sorted and distinct")?;
            if !r.supersedes.is_empty() && !self.aspects.iter().any(|a| a.ak.as_str() == KEYS) {
                return Err(Error::Invalid("superseded keys without a new one"));
            }
            if !r.retains.is_empty() && !self.aspects.iter().any(|a| a.ak.as_str() == ROLES) {
                return Err(Error::Invalid("a revoke said to retain without a grant write"));
            }
        }
        if self.kind.is_role() {
            let on_itself = self.aspects.iter().any(|a| a.tid == self.author());
            let sole = |ak| self.aspects.iter().any(|a| a.ak.as_str() == ak).then_some(self.aspects.len() == 1);
            // nobody has a role on an actor: its role commits are its record, its successions and its
            // destruction (spec/actors.md §1)
            if on_itself && self.aspects.iter().any(|a| ![CREATED, SUCCESSION, PURGE].contains(&a.ak.as_str())) {
                return Err(Error::Invalid("a role commit of an actor on itself that is no record, succession or destruction"));
            }
            if sole(SUCCESSION).is_some_and(|sole| !sole || !on_itself) {
                return Err(Error::Invalid("a succession beside another part, or of another actor"));
            }
            let speaks = self.list.is_some() && self.role.as_ref().is_some_and(|r| !r.against.is_empty());
            if sole(VOUCHES).is_some_and(|sole| !sole || !speaks) {
                return Err(Error::Invalid("a vouch beside another part, or with no list or nothing it is against"));
            }
        }

        let kind = self.kind;
        // session form belongs to content commits: role writes are commit form, so no later commit
        // can void them, and a snapshot has no own writes (spec/commits.md §3)
        if matches!(self.form, Form::Session(_)) && kind != Kind::Content {
            return Err(Error::Invalid("session form outside a content commit"));
        }
        let wall = self.ts.wall_ms().0;
        for a in &self.aspects {
            let ak = a.ak.as_str();
            // indices and ranges
            ord(a.hi <= FOREVER, "integer above 2^63 - 1")?;
            if kind.has_own_writes() {
                ord(1 <= a.lo && a.lo < a.hi, "counter range")?;
            } else {
                ord(a.lo == 0 && a.hi == 0, "counter range of a commit without own writes")?;
            }
            // kinds and aspect classes
            if ak != CREATED && !(ak == PURGE && kind.is_role() && !self.purge.is_empty()) && is_role_aspect(ak) != kind.is_role() {
                return Err(Error::Invalid("aspect of the wrong class for the commit kind"));
            }
            // each delta of it is read for itself (spec/commits.md §2 Snapshot)
            if kind == Kind::Snapshot && never_compacted(ak) && ak != CREATED {
                return Err(Error::Invalid("a snapshot of an aspect never compacted"));
            }
            // a thing's record is its own commit's one write, never a snapshot's; never
            // ephemeral (spec/commits.md §2)
            if ak == CREATED && (!kind.has_own_writes() || self.ephemeral.is_some()) {
                return Err(Error::Invalid("created.0 in a commit without own writes or an ephemeral one"));
            }
            if a.purge_on_replace && (kind != Kind::Content || a.ak.signal() || fixed_purge_by(ak).is_some()) {
                return Err(Error::Invalid("purge on replace of a delta that is no value's write"));
            }
            // expiry (spec/history.md §9)
            if let Some(t) = a.expires {
                ord(t <= FOREVER, "integer above 2^63 - 1")?;
                if kind.is_role() {
                    return Err(Error::Invalid("expires on a role commit"));
                }
                if fixed_purge_by(ak).is_some() {
                    return Err(Error::Invalid("expires on a fixed-retention aspect"));
                }
                if t <= wall {
                    return Err(Error::Invalid("expires not after the commit's ts"));
                }
            }
            if let Some(f) = fixed_purge_by(ak) {
                ord(a.purge_by == f, "purge-by of a fixed-retention aspect")?;
            } else if kind == Kind::Snapshot && a.purge_by != SNAPSHOT_PURGE_BY {
                return Err(Error::Invalid("snapshot delta not purgeable by writer"));
            } else if ak == CREATED && a.purge_by != PurgeBy::Admin {
                // only an admin destroys a thing (spec/history.md §11 Destruction)
                return Err(Error::Invalid("created.0 not purgeable by admin"));
            }
        }
        if !self.purge.is_empty() {
            // a destruction is a role commit of its own (spec/history.md §11): so its header, open to every node
            // holding the thing's units, names no other thing
            let creation = self.purge.iter().any(|p| p.ak().as_str() == CREATED);
            if kind.is_role() != creation || creation && (self.destroys() != self.aspects.first().map(|a| a.tid) || self.purge.len() != 1 || self.aspects.len() != 1) {
                return Err(Error::Invalid("a destruction that is no role commit of its own, or another purge request on one"));
            }
            // a request purged would reach no node that lacks it, while it stands at those that have it
            if self.purge.iter().any(|p| is_role_aspect(p.ak().as_str()) || p.ak().as_str() == PURGE) {
                return Err(Error::Invalid("purge request naming role parts or purge.0"));
            }
            // what carries the request to each node its thing goes to (spec/history.md §8 Purge)
            if self.purge.iter().any(|p| self.aspect_index(p.tid(), PURGE).is_none()) {
                return Err(Error::Invalid("purge item on a thing without its purge.0"));
            }
        }
        // it says nothing but that a request of its commit is on its thing (spec/history.md §8 Purge)
        if self.aspects.iter().any(|a| a.ak.as_str() == PURGE && !self.purge.iter().any(|p| *p.tid() == a.tid)) {
            return Err(Error::Invalid("purge.0 on a thing without a purge item"));
        }
        if self.list.is_some() && kind != Kind::Role {
            return Err(Error::Invalid("a list outside a role commit"));
        }
        // an own cover is a durable snapshot (spec/wire.md §4 field 12)
        if self.own_cover && (kind != Kind::Snapshot || self.ephemeral.is_some()) {
            return Err(Error::Invalid("own cover not a durable snapshot"));
        }
        // an ephemeral commit is a content commit or a content snapshot (each in its form, as a
        // durable one) and carries nothing a stored commit is for (spec/commits.md §2, §3)
        if let Some(c) = self.ephemeral {
            if !matches!(kind, Kind::Content | Kind::Snapshot) {
                return Err(Error::Invalid("ephemeral commit neither a content commit nor a snapshot"));
            }
            if !self.purge.is_empty() || self.links != Links::default() {
                return Err(Error::Invalid("ephemeral commit with a purge or linked lists"));
            }
            if self.aspects.iter().any(|a| a.purge_by != EPHEMERAL_PURGE_BY) {
                return Err(Error::Invalid("ephemeral commit with a purge-by other than writer"));
            }
            // relay-only: snapshot deltas of signals, never stored, so nothing to expire or undo
            if c == EphClass::Relay && (kind != Kind::Snapshot || self.aspects.iter().any(|a| a.expires.is_some()) || self.undoes.is_some()) {
                return Err(Error::Invalid("relay-only commit not a snapshot, or with an expiry or an undo"));
            }
        }
        Ok(())
    }
}
