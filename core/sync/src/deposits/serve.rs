//! Delete requests from peers (spec/sync-store.md §6), taken by the store's rules.

use super::Net;
use crate::session::RequestId;
use crate::types::{ConnId, FromEngine, Here, OrFail};
use osis_proto::{Code, Msg};

pub(super) fn request(h: &mut Here<'_>, net: &mut impl Net, conn: ConnId, id: RequestId, m: Msg) {
    let reply = match m {
        Msg::Delete { unit, items, .. } => {
            // a name this node syncs no unit by, or S not open here: answered as for an unknown
            // unit (spec/sync-opens.md §4 What a request is answered)
            let Some(unit_tid) = h.store.unit_named(&unit).filter(|s| net.member(conn, s).is_some()) else {
                net.answer(conn, id, Msg::Status { id, codes: vec![Code::UNKNOWN_UNIT; items.len()] });
                return;
            };
            // open by a credential of this node's head: a member not outdated (spec/sync-store.md §6
            // Delete); the store refuses the public's claim key
            let by = net.member(conn, &unit_tid).filter(|m| m.outdated.is_none()).map(|m| m.by);
            // a failed judgement fails the take (nothing of it commits), then the step: the
            // judge runs under the store's lock, where no `OrFail` may close it
            let engine = &mut *h.engine;
            let mut deletes = |k: &osis_crypto::VerifyingKey, a| engine.store_deletes(&unit_tid.tid, k, a).local();
            let codes = h.store.take_delete(&unit_tid, &items, by.as_ref(), &mut deletes).or_fail(h.engine, h.store).unwrap_or_else(|| vec![Code::REFUSED; items.len()]);
            Msg::Status { id, codes }
        }
        _ => Msg::Error { id, code: Code::UNSUPPORTED },
    };
    net.answer(conn, id, reply);
}
