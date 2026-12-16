//! Structural validation of a resolved header (spec/wire.md §4, spec/commits.md §2, §4 Header faults, spec/history.md §3, spec/history.md §9).

use crate::cbor::strictly_ascending;
use crate::header::{EphClass, FOREVER, Form, Header, Kind, Links, PurgeItem, aspect_order, purge_bytes};
use crate::path::{Path, Paths};
use crate::retention::{CREATED, EPHEMERAL_PURGE_BY, fixed_purge_by};
use crate::Error;
use osis_schema::PurgeBy;
use osis_schema::core_types::is_role_class;

impl Header {
    /// Checks every layout rule and every rule of spec/commits.md §2 a header shows: sort orders,
    /// indices, ranges, kinds and aspect classes, fixed retention, expiry, purge, frontier. Linked lists must be resolved first.
    pub fn validate(&self) -> Result<(), Error> {
        if !self.is_resolved() {
            return Err(Error::Missing);
        }
        let ord = |ok: bool, what: &'static str| if ok { Ok(()) } else { Err(Error::Malformed(what)) };
        ord(!self.aspects.is_empty(), "no aspects")?;
        ord(self.aspects.is_sorted_by(|a, b| aspect_order(&a.tid, a.ak.as_str()) < aspect_order(&b.tid, b.ak.as_str())), "aspects not sorted and distinct")?;
        ord(strictly_ascending(&self.purge, purge_bytes), "purge not sorted and distinct")?;
        // one path in the clear for every thing, or the split form: an entry per thing written,
        // two or more, never on a role commit (spec/wire.md §4 field 2)
        match &self.path {
            Paths::One(p) => {
                if !self.path_allowed(p) {
                    return Err(Error::Invalid("a path this commit may not state"));
                }
            }
            Paths::Split(s) => {
                ord(s.entries.len() == self.things().len(), "split path entries other than one per thing written")?;
                if self.kind.is_role() {
                    return Err(Error::Invalid("a role commit stating the split path form"));
                }
            }
        }

        let kind = self.kind;
        // a group names the epoch its section is sealed under: every thing a content commit
        // writes, each thing a role commit writes `keys.0` or `secrets.0` on (spec/wire.md §4 `Group`)
        let named: Vec<osis_base::Tid> = self.aspects.chunk_by(|a, b| a.tid == b.tid).filter(|g| crate::header::names_epoch(kind.is_role(), g)).filter_map(|g| g.first().map(|a| a.tid)).collect();
        ord(self.epochs.iter().map(|(t, _)| *t).eq(named), "write epochs other than one per group sealed under one")?;
        for (t, e) in &self.epochs {
            e.check(t)?;
            // a role commit names its epoch as itself (spec/wire.md §4 field 7)
            if kind.is_role() && !e.chain.is_empty() {
                return Err(Error::Invalid("a role commit's write epoch with a derivation list"));
            }
        }
        // session form belongs to content commits: role writes are commit form, so no later commit
        // can void them, and a snapshot has no own writes (spec/commits.md §3)
        if matches!(self.form, Form::Session(_)) && kind != Kind::Content {
            return Err(Error::Invalid("session form outside a content commit"));
        }
        let wall = self.ts.wall_ms().0;
        for a in &self.aspects {
            let ak = a.ak.as_str();
            // indices and ranges
            ord(a.lo <= FOREVER && a.hi <= FOREVER, "integer above 2^63 - 1")?;
            if kind.has_own_writes() {
                ord(1 <= a.lo && a.lo < a.hi, "counter range")?;
            } else {
                ord(a.lo == 0 && a.hi == 0, "counter range of a commit without own writes")?;
            }
            // kinds and aspect classes
            if ak != CREATED && is_role_class(ak) != kind.is_role() {
                return Err(Error::Invalid("aspect of the wrong class for the commit kind"));
            }
            // a thing's record is its own commit's one minting, never a snapshot's; never
            // ephemeral (spec/commits.md §2)
            if ak == CREATED && (!kind.has_own_writes() || self.ephemeral.is_some()) {
                return Err(Error::Invalid("created.0 in a commit without own writes or an ephemeral one"));
            }
            // the role timeline walks every grant write (spec/commits.md §2)
            if kind == Kind::RoleSnapshot && osis_schema::core_types::never_compacted(ak) {
                return Err(Error::Invalid("compaction snapshot of roles.0"));
            }
            if a.purge_on_replace && (kind != Kind::Content || a.ak.signal() || fixed_purge_by(ak).is_some()) {
                return Err(Error::Invalid("purge on replace of a delta that is no value's write"));
            }
            if let Some(f) = fixed_purge_by(ak) {
                ord(a.purge_by == f, "purge-by of a fixed-retention aspect")?;
            } else if kind == Kind::ContentSnapshot && a.purge_by != PurgeBy::Writer {
                return Err(Error::Invalid("compaction-snapshot delta not purgeable by writer"));
            } else if ak == CREATED && a.purge_by != PurgeBy::Admin {
                // only an admin destroys a thing (spec/history.md §11 Destruction)
                return Err(Error::Invalid("created.0 not purgeable by admin"));
            }
        }
        // expiry: one per commit, on deltas that may expire (spec/history.md §9)
        if let Some(t) = self.expires {
            ord(t <= FOREVER, "integer above 2^63 - 1")?;
            if kind.is_role() {
                return Err(Error::Invalid("expires on a role commit"));
            }
            if self.aspects.iter().any(|a| fixed_purge_by(a.ak.as_str()).is_some()) {
                return Err(Error::Invalid("expires on a commit with a fixed-retention aspect"));
            }
            if t <= wall {
                return Err(Error::Invalid("expires not after the commit's ts"));
            }
        }
        if !self.purge.is_empty() {
            if kind.is_role() {
                return Err(Error::Invalid("purge request on a role commit"));
            }
            if self.purge.iter().any(|p| is_role_class(p.ak().as_str())) {
                return Err(Error::Invalid("purge request naming role-class deltas"));
            }
            // a thing is destroyed or not: only a whole-aspect item names its mintings (spec/history.md §11 Destruction)
            if self.purge.iter().any(|p| p.ak().as_str() == CREATED && !matches!(p, PurgeItem::Aspect { .. })) {
                return Err(Error::Invalid("purge item on created.0 by commit or by author"));
            }
            if self.purge.iter().filter(|p| matches!(p, PurgeItem::Author { .. })).count() > osis_base::format::MAX_AUTHOR_ITEMS {
                return Err(Error::Invalid("too many purge items by author"));
            }
        }
        if self.frontier.is_some() && kind != Kind::Role {
            return Err(Error::Invalid("frontier outside a role commit"));
        }
        // an own cover is a durable content snapshot (spec/wire.md §4 field 13)
        if self.own_cover && (kind != Kind::ContentSnapshot || self.ephemeral.is_some()) {
            return Err(Error::Invalid("own cover not a durable content snapshot"));
        }
        // an ephemeral commit is a content commit or a content snapshot (each in its form, as a
        // durable one) and carries nothing a stored commit is for (spec/commits.md §2, §3)
        if let Some(c) = self.ephemeral {
            if !matches!(kind, Kind::Content | Kind::ContentSnapshot) {
                return Err(Error::Invalid("ephemeral commit neither a content commit nor a content snapshot"));
            }
            if !self.purge.is_empty() || self.links != Links::default() {
                return Err(Error::Invalid("ephemeral commit with a purge or linked lists"));
            }
            if self.aspects.iter().any(|a| a.purge_by != EPHEMERAL_PURGE_BY) {
                return Err(Error::Invalid("ephemeral commit with a purge-by other than writer"));
            }
            // relay-only: snapshot deltas of signals, never stored, so nothing to expire or undo
            if c == EphClass::Relay && (kind != Kind::ContentSnapshot || self.expires.is_some() || self.undoes.is_some()) {
                return Err(Error::Invalid("relay-only commit not a content snapshot, or with an expiry or an undo"));
            }
        }
        Ok(())
    }

    /// Whether it may state `p` for a thing it writes.
    pub fn path_allowed(&self, p: &Path) -> bool {
        // Interim (issues/stated-path-certificates.md): a role commit's index names its author, until its purge
        // author is indexed along stated paths
        self.kind != Kind::Role || p.purge == 0
    }
}
