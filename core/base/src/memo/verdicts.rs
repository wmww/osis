//! Tables of verdicts (notes/engine-verdicts.md): `Effects` whose keys are a container's keys,
//! each judged again whenever what its last judgement read moves, and acted on by its owner
//! while the held state disagrees with it.

use super::{Effects, Feed, Removals};
use std::collections::BTreeSet;
use std::hash::Hash;

/// A verdict per subject, the subjects a container's keys: a key the container adds is judged,
/// one it removes is judged no more, so no caller follows a key by hand. `due` judges each key
/// whose judgement's reads moved (or whose interval the judging time left), compares each with
/// the held state the owner's acts keep (`agrees`), and gives the keys where they differ: the
/// owner's act on each makes the state agree, checking what it changes first, so an act repeated
/// changes nothing. A key stays given until a `due` finds it agreeing, so an act lost to a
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
}

impl<K: Ord + Hash + Clone, V: Clone> Clone for Verdicts<K, V> {
    fn clone(&self) -> Self {
        Verdicts { effects: self.effects.clone(), added: self.added.clone(), removed: self.removed.clone(), open: self.open.clone() }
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
        Verdicts { effects: Effects::new(name).in_stratum(stratum), added: vec![added], removed: vec![removed], open: BTreeSet::new() }
    }

    /// Subjects added (`added`) and removed (`removed`) by another container too: a key is a
    /// subject while `present` says so (the union of the containers' keys).
    pub fn also(mut self, added: Feed<K>, removed: Removals<K>) -> Self {
        self.added.push(added);
        self.removed.push(removed);
        self
    }

    /// The keys to act on, in key order: subjects added or removed since are followed or not
    /// (`present`), then every key due and every key left disagreeing is judged (`judge`, its
    /// reads recorded) and given where `agrees` says the held state differs from its verdict.
    /// Costs the writes since the last call times their readers here, plus the keys given.
    pub fn due<C>(&mut self, cx: &mut C, present: impl Fn(&mut C, &K) -> bool, judge: impl Fn(&mut C, &K) -> V, agrees: impl Fn(&mut C, &K, &V) -> bool) -> Vec<K> {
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
                out.push(k);
            }
        }
        out
    }

    /// Whether a `due` now may give a key (`Effects::may_be_due`), a key left disagreeing, or a
    /// subject added or removed since. False means the next `due` gives nothing.
    pub fn may_be_due(&self) -> bool {
        !self.open.is_empty() || self.effects.may_be_due() || self.added.iter().any(|f| !f.clone().added().is_empty()) || self.removed.iter().any(|r| !r.clone().removed().is_empty())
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

    /// `k`'s verdict as last judged, if it is a subject.
    pub fn verdict(&self, k: &K) -> Option<V> {
        self.effects.value(k)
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
        t.due(w, |w, k| w.subjects.contains(k), |w, k| w.facts.get(k).copied().unwrap_or(0), |w, k, v| w.held.get(k) == Some(v))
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

    // notes/engine-verdicts.md, The rule. Subjects of two containers
    // (`also`): a key either adds is judged, one leaving one container stays while the other
    // holds it.
    #[test]
    fn subjects_of_two_containers_are_their_union() {
        let w = world();
        let other: StampedSet<u8> = StampedSet::default();
        let mut t = table(&w).also(other.feed(), other.removals());
        let mut both = (w, other);
        both.0.subjects.insert(1);
        both.1.insert(1);
        both.1.insert(2);
        let present = |w: &mut (World, StampedSet<u8>), k: &u8| w.0.subjects.contains(k) || w.1.contains(k);
        let judge = |_: &mut (World, StampedSet<u8>), _: &u8| 0;
        let agrees = |_: &mut (World, StampedSet<u8>), _: &u8, _: &u8| false;
        assert_eq!(t.due(&mut both, present, judge, agrees), vec![1, 2]);
        both.0.subjects.remove(&1);
        assert_eq!(t.due(&mut both, present, judge, agrees), vec![1, 2], "1 stays: the other holds it");
        both.1.remove(&1);
        assert_eq!(t.due(&mut both, present, judge, agrees), vec![2]);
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
        assert_eq!(t.due(&mut w, present, judge, agrees), vec![1]);
        w.held.insert(1, 0);
        assert!(t.due(&mut w, present, judge, agrees).is_empty());
        assert_eq!(t.next(), Some(20));
        w.clock.set(19);
        assert!(t.due(&mut w, present, judge, agrees).is_empty());
        w.clock.set(20);
        assert_eq!(t.due(&mut w, present, judge, agrees), vec![1], "the time reached the bound");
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
