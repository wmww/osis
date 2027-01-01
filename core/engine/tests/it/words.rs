//! What makes a commit by replaced keys count, and who wrote it (spec/actors.md §4 to §6): one word by each who may give one, and by
//! each who may not; and the second signature.

use crate::common::world::World;
use crate::common::*;
use osis_base::{CommitId, Role};
use osis_commit::CommitBlob;

use Role::*;

/// Nodes 0, 1 and 6 are behind F, an actor of A; F has `role` on T, minted by node 2; node 3 writes T, node 4 reads it, and so does node
/// 5, the judge. Node 1 makes `c` as F, a write or a grant, that nobody hears of; then it is revoked from A, and all but it hear that.
struct Told {
    w: World,
    c: Package,
    /// The succession that replaced the keys `c` is signed with.
    s: CommitId,
    /// Node 6 as it was before it heard of that, its clock past it.
    early: Peer,
}

fn told(role: Role, does: impl FnOnce(&mut World)) -> Told {
    let mut w = World::new(7);
    w.make(0, "A", "#0", &[1, 6]);
    w.grants(0, "A", "#1", Admin);
    w.grants(0, "A", "#6", Admin);
    w.actor(0, "F", "A");
    w.make(2, "T", "#2", &[0, 1, 3, 4, 5, 6]);
    w.tell();
    [("F", role), ("#3", Write), ("#4", Read), ("#5", Read)].into_iter().for_each(|(a, r)| w.grants(2, "T", a, r));
    w.tell();
    w.writes(2, "T", "before").unwrap();
    w.tell();
    let c = w.made_by(1, does).remove(0);
    w.away.insert(1);
    let early = w.nodes[6].copy().unwrap();
    early.clock.advance(2_000);
    w.revokes(0, "A", "#1").unwrap();
    w.tell();
    let s = w.successions(5, "F")[0].id().into();
    Told { w, c, s, early }
}

impl Told {
    /// The word of node `by` for `c` against the succession, as it signs one whatever it holds.
    fn word(&mut self, by: usize) -> Package {
        let t = self.w.is("T");
        let mut p = self.w.nodes[by].copy().unwrap();
        let v = p.engine.sign_words(&t, &[self.c.id], &[self.s]).unwrap().unwrap();
        p.engine.take_forged(&v).unwrap()
    }
}

// §5.2 When it stands: by F itself, and by another whose role on T would let it make the like
#[test]
fn a_word_by_each_who_may_give_one() {
    // who, whether as whom it is stands for a write, and for a grant
    let by = [(6, true, true), (2, true, true), (3, true, false), (4, false, false), (1, false, false)];
    for grants in [false, true] {
        let mut x = match grants {
            false => told(Write, |w| _ = w.writes(1, "T", "in time").unwrap()),
            true => told(Admin, |w| w.lowers(1, "T", "#4", Sync).unwrap()),
        };
        let counts = |p: &mut Peer, w: &World| match grants {
            false => p.engine.get(&w.is("T"), &REG.name()).unwrap() == Some(s("in time")),
            true => p.engine.core.role_now(&w.who("#4"), &w.is("T")) == Some(Sync),
        };
        for (n, write, grant) in by {
            let word = x.word(n);
            for word_first in [false, true] {
                let mut p = x.w.nodes[5].copy().unwrap();
                let order = if word_first { [&word, &x.c] } else { [&x.c, &word] };
                // (what one with no role signs is refused)
                order.iter().for_each(|k| _ = p.receive(k));
                assert_eq!(counts(&mut p, &x.w), if grants { grant } else { write }, "node {n}, a grant {grants}, the word first {word_first}");
                p.restart(1).unwrap();
                assert_eq!(counts(&mut p, &x.w), if grants { grant } else { write }, "node {n}, a grant {grants}, opened again");
            }
        }
    }
}

// §4.2, §4.3: a node that had a commit, but not by the date of the succession, hides it as that comes, and drops nothing: a word brings
// it back, no copy of it needed
#[test]
fn a_commit_hidden_and_then_vouched_for() {
    let mut w = World::new(4);
    w.make(0, "A", "#0", &[1]);
    w.grants(0, "A", "#1", Admin);
    w.actor(0, "F", "A");
    w.make(2, "T", "#2", &[0, 1, 3]);
    w.tell();
    w.given_by(2, &[("T", "F", Write), ("T", "#3", Read)]);
    w.writes(2, "T", "before").unwrap();
    w.tell();
    let t = w.is("T");
    w.away.insert(1);
    w.revokes(0, "A", "#1").unwrap();
    let (s, all) = (w.successions(0, "F")[0].id(), w.records(0, "F"));
    let late = w.made_by(1, |w| _ = w.writes(1, "T", "by one").unwrap());
    w.hears(3, &late);
    w.all_read("T", &[3], "by one");
    all.iter().for_each(|r| _ = take(&mut w.nodes[3], r));
    w.all_read("T", &[3], "before");
    assert!(w.nodes[3].engine.holds_commit(&late[0].id));
    w.nodes[3].restart(1).unwrap();
    w.all_read("T", &[3], "before");
    let word = w.made_by(2, |w| _ = w.nodes[2].engine.sign_words(&t, &[late[0].id], &[s.into()]).unwrap().unwrap());
    w.hears(3, &word);
    w.all_read("T", &[3], "by one");
}

// §5.5: a node that had a commit in time owes a word for it until somebody says one, for a grant as for content. Judged again as that
// comes: as a node opened again judges it
#[test]
fn a_word_said_by_another_is_owed_no_more() {
    for grants in [false, true] {
        let mut w = World::new(7);
        w.make(0, "A", "#0", &[1]);
        w.grants(0, "A", "#1", Admin);
        w.actor(0, "F", "A");
        w.make(2, "T", "#2", &[0, 1, 3, 5]);
        w.tell();
        [("F", Admin), ("#3", Read)].into_iter().for_each(|(a, r)| w.grants(2, "T", a, r));
        w.tell();
        let c = w.made_by(1, |w| match grants {
            false => _ = w.writes(1, "T", "in time").unwrap(),
            true => w.grants(1, "T", "#5", Sync),
        });
        w.away.insert(1);
        w.hears(2, &c);
        w.hears(3, &c);
        w.revokes(0, "A", "#1").unwrap();
        let all = w.records(0, "F");
        all.iter().for_each(|r| _ = take(&mut w.nodes[3], r));
        reopened(&mut w.nodes[3], 1);
        let word = w.made_by(2, |w| all.iter().for_each(|r| _ = take(&mut w.nodes[2], r)));
        assert_eq!(word.len(), 1, "the minter of T says it at once");
        w.hears(3, &word);
        reopened(&mut w.nodes[3], 2);
    }
}

// §6: the header fixes the bytes of the second signature. One stripped, or another's put for it, is bad input at whoever takes it
#[test]
fn a_second_signature_stripped_or_anothers() {
    let mut x = told(Write, |w| {
        w.writes(1, "T", "one").unwrap();
    });
    let other = x.w.made_by(0, |w| _ = w.writes(0, "T", "other").unwrap()).remove(0);
    let own = CommitBlob::decode(&other.bytes).unwrap();
    assert!(own.sigs.inner_author.is_some());
    let mut stripped = own.clone();
    stripped.sigs.inner_author = None;
    let mut anothers = own.clone();
    anothers.sigs.inner_author = CommitBlob::decode(&x.c.bytes).unwrap().sigs.inner_author;
    for i in [2, 6] {
        for b in [&stripped, &anothers] {
            let mut p = x.w.nodes[i].copy().unwrap();
            assert!(p.receive(&Package { bytes: b.encode(), ..other.clone() }).is_err(), "node {i}");
            assert!(!p.engine.holds_commit(&other.id) && !p.engine.pends(&other.id));
            p.receive(&other).unwrap();
            assert!(p.engine.holds_commit(&other.id));
        }
    }
}

// §5.5, §6: a node behind F that had a commit past the date of the succession speaks for it where who wrote it is in: not where the
// second signature names one who is out, nor where nobody behind F opens it
#[test]
fn a_node_speaks_for_what_one_still_in_wrote() {
    for (of, opens, speaks) in [(0, true, true), (1, true, false), (0, false, false)] {
        let mut x = told(Write, |w| _ = w.writes(1, "T", "late").unwrap());
        let (f, t) = (x.w.who("F"), x.w.is("T"));
        let key = x.w.nodes[2].engine.core.actor(&f).unwrap().keys.at(Write).id();
        let old = x.w.ear.secrets(x.w.nodes[1].engine.identity().key()).into_iter().find(|s| s.id() == key).unwrap();
        let under = if opens { x.early.engine.secrets_held(&x.w.is("A")).reads.pop().unwrap() } else { osis_crypto::Secret32::from_bytes([9; 32]) };
        let inner_author = osis_crypto::ActingSecrets::new(x.w.nodes[of].engine.node_actor(), [x.w.nodes[of].engine.identity().key().clone()]).unwrap();
        let was = CommitBlob::decode(&x.c.bytes).unwrap();
        let mut cb = osis_commit::CommitBuilder::new(was.header.kind, was.header.ts, was.header.form);
        let a = &was.header.aspects[0];
        cb.aspects.push(osis_commit::AspectWrite::new(t, a.ak.clone(), a.lo, a.hi, was.parts[0].delta.to_vec()));
        let nonce = x.w.nodes[2].engine.core.created(&t).unwrap().nonce;
        let behind = osis_commit::Behind { key: &osis_crypto::DataKey::new(under), by: &inner_author };
        let b = cb.build(&osis_crypto::ActingSecrets::new(f, [old]).unwrap(), &[behind], &|_| Some(osis_crypto::dedup_secret(&nonce)), &mut osis_commit::MemoryBlobs::default(), &mut osis_crypto::SeededRng::from_u64(0)).unwrap().commit;
        let pack = Package { id: b.id(), bytes: b.encode(), ..x.c.clone() };
        x.early.receive(&pack).unwrap();
        let reads = |p: &mut Peer| p.engine.get(&t, &REG.name()).unwrap();
        assert_eq!(reads(&mut x.early), Some(s("late")));
        let had = x.early.engine.commit_ids();
        x.w.records(0, "F").iter().for_each(|r| _ = take(&mut x.early, r));
        for p in on(&mut x.w.nodes[0], &x.w.things["A"].clone()) {
            x.early.receive(&p).unwrap();
        }
        assert_eq!(reads(&mut x.early), Some(s(if speaks { "late" } else { "before" })), "by {of}, opens {opens}");
        let said: Vec<CommitId> = x.early.engine.commit_ids().into_iter().filter(|c| !had.contains(c) && x.early.engine.made_here(c)).collect();
        let vouches = said.iter().filter(|c| x.early.engine.header(c).unwrap().list.as_ref().is_some_and(|l| l.contains(&pack.id))).count();
        assert_eq!(vouches, usize::from(speaks), "by {of}, opens {opens}");
    }
}

// §4.3, §5.5: node 6, in on A still, writes as F by the keys it knows, gives that to a store alone and is gone for good. Node 0, that
// finds it at the store later, opens that one still in wrote it and speaks for it: everybody reads it. The like by one who is out waits
// for good
#[test]
fn what_one_gave_a_store_before_it_was_gone_is_not_lost() {
    use osis_engine::sync::Unit;
    for of in [6, 1] {
        let mut x = told(Write, |w| _ = w.writes(1, "T", "by one who is out").unwrap());
        let u = Unit::Thing(x.w.is("T"));
        let c = match of {
            1 => x.c.id,
            _ => {
                let mut m = osis_engine::Mutation::new();
                m.set(x.w.is("T"), &REG, &s("by one still in")).unwrap();
                x.early.engine.commit(m).unwrap().unwrap()
            }
        };
        // (what a store has is what was sealed for it)
        let writer = if of == 1 { &mut x.w.nodes[1] } else { &mut x.early };
        let entries = writer.engine.unit_entries(&u, &c).unwrap();
        let store: Vec<_> = entries.iter().map(|e| writer.engine.seal_entry(&u, e, &[], &mut osis_crypto::SeededRng::from_u64(3)).unwrap().unwrap()).collect();
        assert!(!store.is_empty());
        x.w.away = [1, 6].into();
        // node 2, outside, takes it for nothing by itself
        for i in [2, 0] {
            store.iter().for_each(|m| _ = x.w.nodes[i].engine.open_entry(&u, &m.wrap, &m.bytes).unwrap());
            assert_eq!(x.w.nodes[i].engine.holds_commit(&c), i == 0 && of == 6, "node {i}, of {of}");
        }
        entries.into_iter().zip(store).for_each(|(e, m)| x.w.stores(&u, e, m));
        x.w.tell();
        x.w.all_read("T", &[0, 2, 3, 5], if of == 6 { "by one still in" } else { "before" });
    }
}
