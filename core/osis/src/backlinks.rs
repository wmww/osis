//! Backlinks (notes/api.md Backlinks): the things whose current values reference a thing, read
//! from the engine's reference index (notes/engine-refs.md) a page at a time, as the acting actor
//! may read them.

use crate::error::Result;
use crate::handle::Reads;
use crate::read::{Reader, thing_key};
use osis_base::{Ak, RefKind, Tid};

/// Backlinks a page holds when the query names no limit, and at most. Resource bound: 0 returns
/// nothing, infinity reads every backlink of a thing in one call under the node lock.
const BACKLINK_PAGE: usize = 256;

/// A thing whose current value on an aspect references another thing.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Backlink {
    /// The aspect whose value holds it.
    pub ak: Ak,
    /// The thing holding the reference.
    pub tid: Tid,
    /// Whether it is a strong or a weak.
    pub kind: RefKind,
}

/// Which backlinks a page holds: in `Backlink` order (by aspect, then thing, then kind).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BacklinkQuery {
    /// Only those on this aspect (`None`: on every aspect). A page then reads, and is told, this aspect's alone.
    pub aspect: Option<Ak>,
    /// Start past this one (`None`: at the first).
    pub after: Option<Backlink>,
    /// At most this many (`None`: as many as a page holds).
    pub limit: Option<usize>,
}

/// A page of backlinks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BacklinkPage {
    /// The backlinks, in order.
    pub backlinks: Vec<Backlink>,
    /// More lie past the last: page again with it as `after`.
    pub more: bool,
}

impl Reader<'_> {
    /// The page `q` of `target`'s backlinks: the index's rows from `q.after` on, skipping sources
    /// the acting actor may not read. O(page + skipped) rows read.
    pub(crate) fn backlinks(&mut self, target: Tid, q: &BacklinkQuery) -> Result<BacklinkPage> {
        let limit = q.limit.unwrap_or(BACKLINK_PAGE).min(BACKLINK_PAGE);
        let mut after = q.after.as_ref().map(|b| (b.tid, b.ak.clone(), b.kind));
        let mut page = BacklinkPage::default();
        loop {
            // one past the page: whether there are more
            let want = limit + 1 - page.backlinks.len();
            let rows = self.v.references_page(&target, q.aspect.as_ref(), after.as_ref().map(|(t, a, k)| (t, a, *k)), want)?;
            let n = rows.len();
            for (tid, ak, kind) in rows {
                after = Some((tid, ak.clone(), kind));
                // (what a thing pending on a fork refers to is not read)
                if self.hidden(tid) || self.pending(tid).is_err() {
                    continue;
                }
                if page.backlinks.len() == limit {
                    page.more = true;
                    return Ok(page);
                }
                page.backlinks.push(Backlink { ak, tid, kind });
            }
            if n < want {
                return Ok(page);
            }
        }
    }
}

impl Reads {
    /// The things whose current values reference `tid` (a strong or a weak, at any
    /// depth), each with the aspect and the kind, a page at a time. Only what this node holds and the handle may read counts, never
    /// history. `tid` itself need not be known here.
    pub fn backlinks(&self, tid: Tid, q: &BacklinkQuery) -> Result<BacklinkPage> {
        if !self.has_store() {
            return self.forward(crate::port::method::BACKLINKS, (tid, q.clone()));
        }
        let q2 = q.clone();
        self.read_answer(|| format!("{} {q:?}", thing_key("backlinks", tid)), crate::watch::digest, move |r| r.backlinks(tid, &q2))
    }
}
