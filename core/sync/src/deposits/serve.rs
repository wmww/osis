//! Delete requests from peers (spec/sync-store.md §6), taken by the store's rules.

use super::Net;
use crate::session::RequestId;
use crate::types::{ConnId, Here};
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
            // open by a credential of this node's head: a member not ended (spec/sync-store.md §6
            // Delete); the store refuses the public's claim key
            let by = net.member(conn, &unit_tid).filter(|m| m.until.is_none()).map(|m| m.by);
            // a blob the engine makes on demand shows its prefix made again
            let mut made = std::collections::BTreeMap::new();
            for d in &items {
                if h.store.made(&d.blob).unwrap_or(false)
                    && let Ok(Some(v)) = crate::store::blob_bytes(h.engine, h.store, &d.blob)
                    && let Ok(p) = osis_blob::Prefix::parse(&v)
                {
                    made.insert(d.blob, p);
                }
            }
            let codes = h.store.take_delete_made(&unit_tid, &items, by.as_ref(), &made).unwrap_or_else(|_| vec![Code::REFUSED; items.len()]);
            Msg::Status { id, codes }
        }
        _ => Msg::Error { id, code: Code::UNSUPPORTED },
    };
    net.answer(conn, id, reply);
}
