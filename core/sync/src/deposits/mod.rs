//! Deposits (spec/sync-deposits.md) and the Delete requests that clear them (spec/sync-store.md §6).
//!
//! Principle: a deposit is the one way a non-writer adds an entry. This module carries the
//! deposits this node owes others and those others left in its store:
//! - `offers`: Deposit items out, one unanswered per connection, refused-for-now backed off: own
//!   deposits, and entries read gives a source as deposits (`offer_on`).
//! - `held`: entries in this node's store to act on: deposits promoted by a writer, own deposits
//!   offered, clearing past the bounds.
//! - `serve`: Delete from peers, taken by the store's rules.
//!
//! Work follows change: the engine's values are read through `Effects` keys, the store's entries
//! through its entry feed, peers' moves through `moved`, never by walking what was sent.
//!
//! It reads the engine through its facade (`osis_engine::sync`) and the store directly; `Net`
//! is how it reads and sends through sessions and opens (`Peers` is the product's).
//! Each rule's decision is a function of plain values (`held::adds_delta`, `held::to_clear`)
//! that tests drive directly; `Offers` reads the engine through `offers::Judge`, so it runs over
//! a test's `Net`, `Judge` and store as in a node.

mod held;
mod offers;
mod serve;

pub use held::{Judged, Promotion, adds_delta, promotion, to_clear};
pub use offers::{BACKOFF_MAX_MS, BACKOFF_MIN_MS, Judge, Offers, Target, backoff_ms};
pub use osis_engine::sync::Signers;

use crate::opens::{Member, Moved, Opens};
use crate::types::Unit;
use crate::session::{Incoming, RequestId, Sessions, To};
use crate::store::Source;
use crate::types::{ConnId, Cx, Here, Result, SourceClass};
use osis_base::{BlobId, Mono};
use crate::types::SrcHead;
use osis_proto::Msg;

/// What this module reads of sessions and opens, and how it sends.
pub trait Net {
    fn member(&self, conn: ConnId, s: &Unit) -> Option<Member>;
    /// That connection once its digests agreed (opens' `agreed_on`): nothing of S goes before.
    fn agreed_on(&self, src: Source) -> Option<ConnId>;
    /// The members of `conn`'s record, with the class each opened with.
    fn members(&self, conn: ConnId) -> Vec<(Unit, SourceClass)>;
    /// Moves at each arrival of the peer's filter (spec/sync-deposits.md §1: a refused Deposit item
    /// waits for the next).
    fn filter_generation(&self, conn: ConnId) -> u64;
    /// Where that peer's charges and rows live.
    fn source(&self, conn: ConnId) -> Source;
    fn request(&mut self, conn: ConnId, m: Msg) -> Option<RequestId>;
    fn answer(&mut self, conn: ConnId, id: RequestId, m: Msg);
}

/// The product's `Net`: sessions and opens.
pub struct Peers<'a> {
    pub sessions: &'a mut Sessions,
    pub opens: &'a Opens,
}

impl Net for Peers<'_> {
    fn member(&self, conn: ConnId, s: &Unit) -> Option<Member> {
        self.opens.member(conn, s).cloned()
    }
    fn agreed_on(&self, src: Source) -> Option<ConnId> {
        self.opens.agreed_on(src)
    }
    fn members(&self, conn: ConnId) -> Vec<(Unit, SourceClass)> {
        self.opens.members(conn).iter().map(|(s, m)| (*s, m.class)).collect()
    }
    fn filter_generation(&self, conn: ConnId) -> u64 {
        self.opens.filter_arrivals(conn)
    }
    fn source(&self, conn: ConnId) -> Source {
        self.opens.record(conn).map_or(Source::Conn(conn), Source::Record)
    }
    fn request(&mut self, conn: ConnId, m: Msg) -> Option<RequestId> {
        self.sessions.get_mut(conn).map(|s| s.request(To::Deposits, m))
    }
    fn answer(&mut self, conn: ConnId, id: RequestId, m: Msg) {
        if let Some(s) = self.sessions.get_mut(conn) {
            s.answer(id, m);
        }
    }
}

#[derive(Clone, Default)]
pub struct Deposits {
    started: bool,
    offers: offers::Offers,
    held: held::Held,
}

impl std::fmt::Debug for Deposits {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Deposits").field("started", &self.started).finish_non_exhaustive()
    }
}

impl Deposits {
    /// Whether anything acted.
    pub fn settle(&mut self, cx: &mut Cx, sessions: &mut Sessions, opens: &Opens) -> Result<bool> {
        let (h, net) = (&mut Here::of(cx, None), &mut Peers { sessions, opens });
        let mut acted = self.begin(h)?;
        acted |= self.held.settle(h, &mut self.offers)?;
        acted |= self.offers.settle(h.mono, h.store, net, &mut *h.engine)?;
        Ok(acted)
    }

    /// A start: every deposit held is judged once. Whether it started now.
    pub fn start(&mut self, cx: &mut Cx) -> Result<bool> {
        self.begin(&mut Here::of(cx, None))
    }

    fn begin(&mut self, h: &mut Here<'_>) -> Result<bool> {
        if self.started {
            return Ok(false);
        }
        self.held.start(h, &mut self.offers)?;
        self.started = true;
        Ok(true)
    }

    /// Delete requests; Deposit answers.
    pub fn on_message(&mut self, cx: &mut Cx, sessions: &mut Sessions, opens: &Opens, conn: ConnId, m: Incoming) {
        let (h, net) = (&mut Here::of(cx, None), &mut Peers { sessions, opens });
        match m {
            Incoming::Request(id, m) => serve::request(h, net, conn, id, m),
            Incoming::Reply(_, id, m) => {
                self.offers.answered(h.mono, conn, id, &m);
            }
            Incoming::Proved | Incoming::Push(_) => {}
        }
    }

    /// A connection's proofs are done: it may take deposits.
    pub fn proved(&mut self, conn: ConnId) {
        self.offers.connected(conn);
    }

    /// A member opened or closed, or a record was taken: what is owed per record follows its
    /// members, and goes on its connection once agreed.
    pub fn moved(&mut self, m: &Moved, net: &impl Net) {
        match *m {
            Moved::Joined(conn, s, _) => {
                osis_base::costs::count("deposits: members moved", 1);
                self.offers.joined(conn, &s, net);
            }
            Moved::Left(..) | Moved::Forgot(..) | Moved::Gone(..) => {}
            // read from its rows: its members are learned now
            Moved::Taken(conn, _, true) => {
                self.offers.record_moved(conn);
                for (s, _) in net.members(conn) {
                    osis_base::costs::count("deposits: members moved", 1);
                    self.offers.joined(conn, &s, net);
                }
            }
            Moved::Taken(conn, ..) | Moved::Released(conn, _) => self.offers.record_moved(conn),
            // an ended member takes no offer; its `until` cleared, S's offers may go there again
            Moved::Until(conn, s) => self.offers.joined(conn, &s, net),
        }
    }

    /// A connection ended.
    pub fn on_closed(&mut self, conn: ConnId) {
        self.offers.closed(conn);
    }

    /// Entry `b` of S offered as a Deposit item on `conn`, signed for source head `head` (read's
    /// `Act::Deposit`): until the source there takes it, or the connection ends.
    pub fn offer_on(&mut self, conn: ConnId, s: Unit, b: BlobId, head: SrcHead) {
        self.offers.add(s, b, Target::On([(conn, head)].into()));
    }

    /// Whether a deposit to `conn` may land (spec/sync-opens.md §1 Keep or close).
    pub fn may_deposit(&self, conn: ConnId) -> bool {
        self.offers.may_land(conn)
    }

    pub fn next_wake(&self) -> Option<Mono> {
        self.offers.next_wake()
    }
}
