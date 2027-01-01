//! Backlinks (notes/engine-refs.md): the things whose current values reference a thing, read
//! from the engine's reference index (notes/engine-refs.md) a page at a time, as the acting actor
//! may read them.

use crate::commits::Page;
use crate::error::Result;
use crate::handle::Reads;
use crate::read::{Reader, thing_key};
use osis_base::{Ak, RefKind, Tid};

/// Backlinks of a page at most. Resource bound against a caller asking for everything at once: past it a page ends early and
/// says `more`. 0 would read nothing, infinity every backlink of a thing in one call.
const BACKLINK_PAGE: usize = 256;

/// A reference in a thing's current value (`Reads::backlinks`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backlink {
    /// The thing holding the reference.
    pub thing: Tid,
    /// The aspect whose value holds it.
    pub aspect: Ak,
    /// Whether it is a strong, or a weak.
    pub strong: bool,
}

impl Reader<'_> {
    /// `Reads::backlinks`: the index's rows past `after`, skipping sources the acting actor may not read. O(page + skipped)
    /// rows read.
    pub(crate) fn backlinks(&mut self, target: Tid, on: Option<&Ak>, after: Option<&Backlink>, limit: usize) -> Result<Page<Backlink>> {
        let limit = limit.min(BACKLINK_PAGE);
        let kind = |strong| if strong { RefKind::Strong } else { RefKind::Weak };
        let mut after = after.map(|b| (b.thing, b.aspect.clone(), kind(b.strong)));
        let mut items = Vec::new();
        loop {
            // one past the page: whether there are more
            let want = limit + 1 - items.len();
            let rows = self.v.references_page(&target, on, after.as_ref().map(|(t, a, k)| (t, a, *k)), want)?;
            let n = rows.len();
            for (thing, aspect, kind) in rows {
                after = Some((thing, aspect.clone(), kind));
                // (what a thing pending on a fork refers to is not read)
                if !self.shows(&thing) {
                    continue;
                }
                if items.len() == limit {
                    return Ok(Page { items, more: true });
                }
                items.push(Backlink { thing, aspect, strong: kind == RefKind::Strong });
            }
            if n < want {
                return Ok(Page { items, more: false });
            }
        }
    }
}

impl Reads {
    /// A page of the references to `thing` in the current values of other things, at most `limit`, at any depth, in an order of
    /// their own: on aspect `on` alone where one is named, and past `after`, the last of the page before. Only what this node holds and the
    /// handle may read counts, never history. `thing` itself need not be here.
    pub fn backlinks(&self, thing: Tid, on: Option<&Ak>, after: Option<&Backlink>, limit: usize) -> Result<Page<Backlink>> {
        let (on, after) = (on.cloned(), after.cloned());
        if !self.has_store() {
            return self.forward(crate::port::method::BACKLINKS, (thing, on, after, limit));
        }
        self.read_answer(|| format!("{} {on:?} {after:?} {limit}", thing_key("backlinks", thing)), crate::watch::digest, {
            let (on, after) = (on.clone(), after.clone());
            move |r| r.backlinks(thing, on.as_ref(), after.as_ref(), limit)
        })
    }
}
