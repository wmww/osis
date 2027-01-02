//! Which pages of a paged collection are in memory.
//!
//! That they are all there are is found from the pages and never said: each holds the range of its elements, so they are the
//! whole where those reach from the collection's start to its end (`Loaded::close`). A read that failed midway, or a caller that
//! left a page out, so cannot leave a part taken for the whole, which the next write would make true.

use super::Range;
use std::collections::BTreeMap;
use std::ops::Bound::{Included, Unbounded};

/// Pages by row key, each with its range.
#[derive(Clone, Debug, Default)]
pub(super) struct Loaded {
    pages: BTreeMap<Vec<u8>, Range>,
    /// They were found to be all (`close`), and have been rewritten as a whole since.
    whole: bool,
}

impl Loaded {
    pub(super) fn len(&self) -> usize {
        self.pages.len()
    }
    pub(super) fn has(&self, key: &[u8]) -> bool {
        self.pages.contains_key(key)
    }
    pub(super) fn get(&self, key: &[u8]) -> Option<&Range> {
        self.pages.get(key)
    }
    /// The last page at or below `key`.
    pub(super) fn at_or_below(&self, key: &[u8]) -> Option<(&Vec<u8>, &Range)> {
        self.pages.range::<[u8], _>((Unbounded, Included(key))).next_back()
    }
    /// The pages from `a` to `b`, by key.
    pub(super) fn between(&self, a: &[u8], b: &[u8]) -> impl Iterator<Item = (&Vec<u8>, &Range)> {
        self.pages.range::<[u8], _>((Included(a), Included(b)))
    }
    pub(super) fn iter(&self) -> impl Iterator<Item = (&Vec<u8>, &Range)> {
        self.pages.iter()
    }
    pub(super) fn insert(&mut self, key: Vec<u8>, r: Range) {
        self.pages.insert(key, r);
    }
    /// Page `key`, if it is here, ends at `r`'s end now: the one after it went.
    pub(super) fn relink(&mut self, key: &[u8], r: Range) {
        if let Some(x) = self.pages.get_mut(key) {
            *x = r;
        }
    }
    pub(super) fn remove(&mut self, key: &[u8]) {
        self.pages.remove(key);
    }
    pub(super) fn clear(&mut self) {
        *self = Loaded::default();
    }
    /// Whether they were found to be every page.
    pub(super) fn whole(&self) -> bool {
        self.whole
    }
    /// Finds whether they are every page, each ending where the next begins: `false` where one is left out.
    pub(super) fn close(&mut self) -> bool {
        self.whole = self.reach_all();
        self.whole
    }
    fn reach_all(&self) -> bool {
        // (`None` at the start: the first page's own start)
        let mut at = None;
        let mut ended = false;
        for (lo, hi) in self.pages.values() {
            if ended || *lo != at {
                return false;
            }
            at.clone_from(hi);
            ended = hi.is_none();
        }
        ended
    }
    /// Checks: whether what is said of them is so.
    #[cfg(debug_assertions)]
    pub(super) fn sound(&self) -> bool {
        !self.whole || self.reach_all()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use osis_crdt::{Dot, Source};

    // notes/engine-paged-design.md: pages are the whole only where none is left out, at the start, between or at the end.
    #[test]
    fn a_page_left_out_is_not_the_whole() {
        let dot = |n: u64| Some(Dot::new(Source::commit(osis_base::CommitId([0; 32])), n));
        let all = [(vec![0], (None, dot(5))), (vec![1], (dot(5), dot(9))), (vec![2], (dot(9), None))];
        for out in 0..=3 {
            let mut l = Loaded::default();
            all.iter().enumerate().filter(|(i, _)| *i != out).for_each(|(_, (k, r))| l.insert(k.clone(), r.clone()));
            assert_eq!(l.close(), out == 3, "without page {out}");
        }
        assert!(!Loaded::default().close(), "a collection has a first page, though it holds nothing");
    }
}
