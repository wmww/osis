//! Tables of verdicts (notes/engine-verdicts.md): `Effects` whose keys are a container's keys,
//! each judged again whenever what its last judgement read moves, and acted on by its owner
//! while the held state disagrees with it.

use super::{Effects, Feed, Removals};
use std::collections::BTreeSet;
use std::hash::Hash;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// A verdict per subject, the subjects a container's keys: a key the container adds is judged,
/// one it removes is judged no more, so no caller follows a key by hand. `due` judges each key
/// whose judgement's reads moved (or whose interval the judging time left), compares each with
/// the held state the owner's acts keep (`agrees`), and gives the keys where they differ: the
/// owner's act on each makes the state agree, checking what it changes first, so an act repeated
/// changes nothing. A key stays given until a `due` finds it agreeing, and one found agreeing inside an
/// `Undoable` stretch is looked at again once anything there was undone, so an act lost to a
/// rollback is acted again: a settle's moved report is never the trigger.
///
/// The tables run in a fixed order (`stratum`, `Effects::in_stratum`): a verdict reading a
/// container written only by a later table's acts (`Stamps::stratum`) is a debug failure, so
/// which table runs first never decides a verdict.
pub struct Verdicts<K, V> {
    effects: Effects<K, V>,
    added: Vec<Feed<K>>,
    removed: Vec<Removals<K>>,
    /// Keys the last look found disagreeing with the held state: looked at again by every `due`
    /// until one finds them agreeing.
    open: BTreeSet<K>,
    /// The keys found agreeing inside the last outermost `Undoable` stretch a `due` ran in, with its count of rollbacks
    /// (`super::rollbacks`) and where that stood then: the state they agreed with may be put back while what their verdicts read
    /// stands.
    agreed: Option<(Arc<AtomicU64>, u64, BTreeSet<K>)>,
}

impl<K: Ord + Hash + Clone, V: Clone> Clone for Verdicts<K, V> {
    fn clone(&self) -> Self {
        Verdicts { effects: self.effects.clone(), added: self.added.clone(), removed: self.removed.clone(), open: self.open.clone(), agreed: self.agreed.clone() }
    }
}

impl<K, V> std::fmt::Debug for Verdicts<K, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Verdicts").field("open", &self.open.len()).finish_non_exhaustive()
    }
}

impl<K: Ord + Hash + Clone + std::fmt::Debug + 'static, V: Clone + PartialEq + std::fmt::Debug> Verdicts<K, V> {
    /// Table `name` at place `stratum` of the fixed order, its subjects the keys a container adds
    /// (`added`) from now on, judged no more once it removes them (`removed`).
    pub fn new(name: &'static str, stratum: u8, added: Feed<K>, removed: Removals<K>) -> Self {
        Verdicts { effects: Effects::new(name).in_stratum(stratum), added: vec![added], removed: vec![removed], open: BTreeSet::new(), agreed: None }
    }

    /// Subjects added (`added`) and removed (`removed`) by another container too: a key is a
    /// subject while `present` says so (the union of the containers' keys).
    pub fn also(mut self, added: Feed<K>, removed: Removals<K>) -> Self {
        self.added.push(added);
        self.removed.push(removed);
        self
    }

    /// `now` are subjects already: those its feeds began too late for.
    pub fn with(mut self, now: impl IntoIterator<Item = K>) -> Self {
        now.into_iter().for_each(|k| self.effects.want(k));
        self
    }

    /// The keys to act on, each with its verdict, in key order: subjects added or removed since are followed or not
    /// (`present`), then every key due and every key left disagreeing is judged (`judge`, its
    /// reads recorded) and given where `agrees` says the held state differs from its verdict.
    /// Costs the writes since the last call times their readers here, plus the keys given.
    pub fn due<C>(&mut self, cx: &mut C, present: impl Fn(&mut C, &K) -> bool, judge: impl Fn(&mut C, &K) -> V, agrees: impl Fn(&mut C, &K, &V) -> bool) -> Vec<(K, V)> {
        let moved: BTreeSet<K> = self.added.iter_mut().flat_map(|f| f.added()).chain(self.removed.iter_mut().flat_map(|r| r.removed())).collect();
        for k in moved {
            match present(cx, &k) {
                true => self.effects.want(k),
                false => {
                    self.effects.unwant(&k);
                    self.open.remove(&k);
                }
            }
        }
        let stretch = super::rollbacks();
        if self.put_back()
            && let Some((.., keys)) = self.agreed.take()
        {
            self.open.extend(keys.into_iter().filter(|k| self.effects.wants(k)));
        }
        if self.agreed.as_ref().is_some_and(|a| stretch.as_ref().is_none_or(|s| !Arc::ptr_eq(s, &a.0))) {
            self.agreed = None;
        }
        let keys: BTreeSet<K> = self.effects.due().into_iter().chain(std::mem::take(&mut self.open)).collect();
        let mut out = Vec::new();
        for k in keys {
            let v = match self.effects.settle(&k, || judge(cx, &k)) {
                Some((_, v)) => v,
                None => match self.effects.value(&k) {
                    Some(v) => v,
                    None => continue,
                },
            };
            if !agrees(cx, &k, &v) {
                self.open.insert(k.clone());
                out.push((k, v));
            } else if let Some(s) = &stretch {
                self.agreed.get_or_insert_with(|| (s.clone(), s.load(Ordering::Relaxed), BTreeSet::new())).2.insert(k);
            }
        }
        out
    }

    /// Whether something was undone in the stretch keys were found agreeing in (`agreed`), since.
    fn put_back(&self) -> bool {
        self.agreed.as_ref().is_some_and(|(n, at, keys)| !keys.is_empty() && n.load(Ordering::Relaxed) != *at)
    }

    /// Whether a `due` now may give a key (`Effects::may_be_due`), a key left disagreeing or whose act a
    /// rollback may have undone, or a subject added or removed since. False means the next `due` gives nothing.
    pub fn may_be_due(&self) -> bool {
        !self.open.is_empty() || self.put_back() || self.effects.may_be_due() || self.added.iter().any(|f| !f.clone().added().is_empty()) || self.removed.iter().any(|r| !r.clone().removed().is_empty())
    }

    /// Whether something a verdict read moved, or a subject was added or removed, since the last
    /// `due`: `may_be_due` but for keys left disagreeing, whose acts wait for a later
    /// transaction, and for cutoff rows waiting for their refresh, which no transaction makes. A fixpoint over tables (`Engine::run`'s end) ends once nothing moved,
    /// however its acts fared.
    pub fn moved(&self) -> bool {
        self.effects.moved() || self.added.iter().any(|f| !f.clone().added().is_empty()) || self.removed.iter().any(|r| !r.clone().removed().is_empty())
    }

    /// The earliest time a key's verdict may turn by the time alone: it is due then.
    pub fn next(&self) -> Option<u64> {
        self.effects.next()
    }

    /// Every subject with its verdict as last judged, and whether the held state disagrees with it, as text in key
    /// order (tests: an open's table against the one that went on).
    pub fn standing(&self) -> Vec<(String, String)> {
        let mut out: Vec<(&K, Option<&V>)> = self.effects.values().collect();
        out.sort_by(|a, b| a.0.cmp(b.0));
        out.into_iter().map(|(k, v)| (format!("{k:?}"), format!("{v:?}{}", if self.open.contains(k) { ", not acted on" } else { "" }))).collect()
    }

    /// How many subjects are followed (scale checks).
    pub fn len(&self) -> usize {
        self.effects.len()
    }

    /// Whether no subject is followed.
    pub fn is_empty(&self) -> bool {
        self.effects.is_empty()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::super::{Clock, StampedSet};
    use super::*;

    /// The pieces of a table's world: its subjects, a fact each verdict reads, and the state the
    /// owner's acts keep.
    struct World {
        subjects: StampedSet<u8>,
        facts: super::super::Stamped<u8, u8>,
        held: std::collections::BTreeMap<u8, u8>,
        clock: Clock,
    }

    fn world() -> World {
        World { subjects: StampedSet::default(), facts: super::super::Stamped::default(), held: Default::default(), clock: Clock::default() }
    }

    fn table(w: &World) -> Verdicts<u8, u8> {
        Verdicts::new("test", 1, w.subjects.feed(), w.subjects.removals())
    }

    fn due(t: &mut Verdicts<u8, u8>, w: &mut World) -> Vec<u8> {
        t.due(w, |w, k| w.subjects.contains(k), |w, k| w.facts.get(k).copied().unwrap_or(0), |w, k, v| w.held.get(k) == Some(v)).into_iter().map(|x| x.0).collect()
    }

    // notes/engine-verdicts.md. A subject added is judged, one removed is not; a verdict is given
    // while the held state disagrees, and again after a move of what it read; a key whose fact
    // moves to what it held is not given.
    #[test]
    fn subjects_follow_their_container_and_acts_reconcile() {
        let mut w = world();
        let mut t = table(&w);
        w.subjects.insert(1);
        w.subjects.insert(2);
        w.facts.insert(1, 5);
        assert_eq!(due(&mut t, &mut w), vec![1, 2], "never acted on: both disagree");
        w.held.insert(1, 5);
        assert_eq!(due(&mut t, &mut w), vec![2], "an act not yet made is given again");
        w.held.insert(2, 0);
        assert!(due(&mut t, &mut w).is_empty());
        w.facts.insert(3, 1);
        assert!(due(&mut t, &mut w).is_empty(), "a fact no verdict read");
        w.facts.insert(1, 6);
        assert_eq!(due(&mut t, &mut w), vec![1]);
        w.held.insert(1, 6);
        w.subjects.remove(&2);
        w.facts.insert(2, 9);
        assert!(due(&mut t, &mut w).is_empty(), "a removed subject is judged no more");
        assert_eq!(t.len(), 1);
    }

    // `Verdicts`: an act made and found agreeing in a stretch then undone is given again, though nothing the verdict read
    // moved (it came due by the time); one of a stretch kept is not.
    #[test]
    fn an_act_undone_after_it_agreed_is_given_again() {
        let mut w = world();
        let mut t = table(&w);
        w.subjects.insert(1);
        w.facts.insert(1, 5);
        let rows = super::super::Stamps::named("test held").restored();
        for undo in [true, false] {
            let s = super::super::Undoable::start();
            // in a step of its own, kept
            let step = super::super::Undoable::start();
            assert_eq!(due(&mut t, &mut w), vec![1]);
            let was = w.held.insert(1, 5);
            rows.wrote(&1u8, true);
            assert!(due(&mut t, &mut w).is_empty());
            step.end(false);
            if undo {
                match was {
                    Some(v) => w.held.insert(1, v),
                    None => w.held.remove(&1),
                };
            }
            s.end(undo);
            assert_eq!(t.may_be_due(), undo);
        }
        assert!(due(&mut t, &mut w).is_empty());
        assert!(t.agreed.is_none(), "nothing kept of a stretch that stands");
    }

    // `may_be_due` and `moved`: a subject added or removed, or a read written, since the last
    // `due`, moves both; a key left disagreeing may be given again by the next `due`, though
    // nothing moved.
    #[test]
    fn may_be_due_and_moved_say_what_a_due_may_give() {
        let mut w = world();
        let mut t = table(&w);
        let quiet = |t: &Verdicts<u8, u8>| (t.may_be_due(), t.moved());
        assert_eq!(quiet(&t), (false, false));
        w.subjects.insert(1);
        assert_eq!(quiet(&t), (true, true), "a subject added");
        assert_eq!(due(&mut t, &mut w), vec![1]);
        assert_eq!(quiet(&t), (true, false), "left disagreeing");
        w.held.insert(1, 0);
        assert!(due(&mut t, &mut w).is_empty());
        assert_eq!(quiet(&t), (false, false));
        w.facts.insert(1, 1);
        assert_eq!(quiet(&t), (true, true), "a read written");
        w.held.insert(1, 1);
        assert!(due(&mut t, &mut w).is_empty());
        w.subjects.remove(&1);
        assert_eq!(quiet(&t), (true, true), "a subject removed");
        assert!(due(&mut t, &mut w).is_empty());
        assert_eq!(quiet(&t), (false, false));
    }

    // notes/engine-verdicts.md, The rule (Time). A verdict judged by the clock is due once the time leaves
    // the interval it holds over, with nothing registered by hand.
    #[test]
    fn a_verdict_turning_at_a_time_is_due_then() {
        let mut w = world();
        let mut t: Verdicts<u8, bool> = Verdicts::new("timed", 1, w.subjects.feed(), w.subjects.removals());
        w.subjects.insert(1);
        w.clock.set(10);
        let judge = |w: &mut World, _: &u8| w.clock.reached(20);
        let agrees = |w: &mut World, k: &u8, v: &bool| w.held.get(k).map(|x| *x == 1) == Some(*v);
        let present = |w: &mut World, k: &u8| w.subjects.contains(k);
        assert_eq!(t.due(&mut w, present, judge, agrees), vec![(1, false)]);
        w.held.insert(1, 0);
        assert!(t.due(&mut w, present, judge, agrees).is_empty());
        assert_eq!(t.next(), Some(20));
        w.clock.set(19);
        assert!(t.due(&mut w, present, judge, agrees).is_empty());
        w.clock.set(20);
        assert_eq!(t.due(&mut w, present, judge, agrees), vec![(1, true)], "the time reached the bound");
    }

    // notes/engine-verdicts.md, The rule. A table reading a container a later table's acts write
    // fails in debug builds, naming the container.
    #[cfg(debug_assertions)]
    #[test]
    #[should_panic(expected = "written by the table at place 3")]
    fn a_read_of_a_later_tables_output_fails() {
        let mut w = world();
        let later = super::super::Stamps::named("later output").stratum(3);
        let mut t = table(&w);
        w.subjects.insert(1);
        t.due(&mut w, |w, k| w.subjects.contains(k), |_, _| {
            later.read(&1u8);
            0
        }, |_, _, _| true);
    }
}
