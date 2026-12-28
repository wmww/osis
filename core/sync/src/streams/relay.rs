//! Relay-only entries (spec/sync-compaction.md §2 Relay-only commits, spec/sync-store.md §6
//! Relay-only, spec/sync-streams.md §4 Relay-only entries): an ephemeral signal goes as a Stream
//! with no cursor to every peer sharing S, and each node holding S passes on what it takes, never
//! to the peer it came from. Nothing is held: a node remembers only which it took (`RelayGate`,
//! in memory: a restart forgets it).

use super::{Ctx, Relay, Streams};
use crate::types::Unit;
use crate::types::{ConnId, Entry, SourceClass};
use osis_blob::Prefix;
use osis_engine::sync::Holding;
use osis_proto::{Event, Msg, RelaySource, RelayVerdict, Stream};
use std::collections::BTreeMap;

impl Streams {
    /// This node's own relay-only commits, sealed per read unit, pushed to every peer sharing
    /// it; taken once here too, so one coming back is dropped.
    pub(super) fn send_relays(&mut self, ctx: &mut Ctx) -> crate::types::Result<bool> {
        let relays = ctx.ground.own_relays()?;
        let acted = !relays.is_empty();
        for (s, r) in relays {
            let expiry = Prefix::parse(&r.bytes).ok().and_then(|p| p.expiry()).map(|t| t.0);
            let from = self.relay_source(&s, None);
            if self.relays.admit(&s.name(), from, &r.blob, r.bytes.len(), expiry, ctx.now.0) == RelayVerdict::Push {
                self.pass_on(ctx, None, s, r);
            }
        }
        Ok(acted)
    }

    /// A relay-only blob that came in a Stream with no cursor from `conn` (a member there): its
    /// bytes hashing to its ID; at a node keeping S in a blind store, with a stamp it would take (junk
    /// only from S's writers, as for entries); taken once, within its expiry, S's rate and
    /// `conn`'s share of it (`RelayGate`). A node reading S delivers a verified new one and passes
    /// it on, a node keeping S in a blind store passes on what it takes (spec/sync-store.md §6 Relay-only).
    pub(super) fn relay_in(&mut self, ctx: &mut Ctx, conn: ConnId, s: Unit, e: Entry, bytes: Vec<u8>) {
        let Some(holding) = ctx.store.holding(&s) else { return };
        if osis_blob::blob_id(&bytes) != e.blob {
            return;
        }
        let takes = match holding {
            Holding::Read => true,
            Holding::Kept => e.stamp.as_ref().is_some_and(|st| ctx.ground.stamp_taken(&s, &e.blob, &e.wrap, st)),
            Holding::Open | Holding::Wanted => false,
        };
        if !takes {
            return;
        }
        let from = self.relay_source(&s, Some(conn));
        let ends = e.expires.map(|t| t.0);
        if self.relays.admit(&s.name(), from, &e.blob, bytes.len(), ends, ctx.now.0) != RelayVerdict::Push {
            return;
        }
        if holding == Holding::Read {
            match ctx.ground.open_relay(&s, &e, &bytes) {
                Ok(Some(true)) => {}
                Ok(Some(false)) => return,
                Ok(None) => return self.relays.untake(&s.name(), &e.blob, ends),
                Err(err) => return self.failed(Err(err)),
            }
        }
        self.pass_on(ctx, Some(conn), s, Relay { blob: e.blob, bytes, wrap: e.wrap, stamp: e.stamp });
    }

    /// `peer` (`None`: this node) as one of S's relay sources here: S's connections and this node.
    fn relay_source(&self, s: &Unit, peer: Option<ConnId>) -> RelaySource {
        RelaySource { peer: peer.map(|c| c.0), of: self.sharing.get(s).map_or(0, |h| h.len()) + 1 }
    }

    /// Pushes a relay-only entry to every connection sharing S that runs, but `from`: one whose push does not
    /// fit is not pushed there (spec/sync-streams.md §2).
    fn pass_on(&mut self, ctx: &mut Ctx, from: Option<ConnId>, s: Unit, r: Relay) {
        let to: Vec<ConnId> = self.sharing.get(&s).into_iter().flat_map(BTreeMap::keys).copied().filter(|c| Some(*c) != from && ctx.shared.agreed(*c)).collect();
        for c in to {
            if !ctx.shared.members(c).get(&s).is_some_and(|m| matches!(m.class, SourceClass::Reader | SourceClass::Store)) {
                continue;
            }
            let ev = Event::Added { blob_id: r.blob, blob: Some(r.bytes.clone()), wrap: r.wrap, stamp: r.stamp.clone() };
            ctx.wire.push(c, Msg::Stream(Box::new(Stream { events: vec![(s.name(), ev)], cursor: None, report: false, seq: 0 })));
        }
    }
}
