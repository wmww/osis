//! Who made a commit (spec/wire.md §4 Inner author).

use crate::tests::build::{content, key, rng, secret};
use crate::tests::act;
use crate::tests::verify::dedup;
use crate::*;
use osis_base::ActingKey;
use osis_crypto::{DataKey, Secret32, ActingSecrets};

fn read(n: u8) -> DataKey {
    DataKey::new(Secret32::from_bytes([n; 32]))
}

/// A commit of `things` things by the test author, made by t(2), of two rival keys, on the thing behind it, and by t(3) on the one behind t(2).
fn made(things: usize) -> CommitBlob {
    let (two, three) = (ActingSecrets::new(act(2), [secret(2), secret(3)]).unwrap(), ActingSecrets::new(act(3), [secret(4)]).unwrap());
    content(things).build(&key(), &[Behind { key: &read(1), by: &two }, Behind { key: &read(2), by: &three }], &dedup, &mut MemoryBlobs::default(), &mut rng()).unwrap().commit
}

// each step opens for the readers of its thing alone, and says who by their own signatures; also where a list goes by link
#[test]
fn inner_authors_are_told_a_step_at_a_time() {
    for things in [1, 2000] {
        let c = made(things);
        assert_eq!(c.header.links.aspects.is_some(), things > 1);
        let of = c.header.inner_digest().unwrap();
        let sealed = c.sigs.inner_author.clone().unwrap();
        assert_eq!(InnerAuthor::open(&of, &sealed, &read(2)), Ok(None), "another step's key");
        let outer = InnerAuthor::open(&of, &sealed, &read(1)).unwrap().unwrap();
        assert_eq!((outer.by.actor, outer.by.keys().len()), (act(2), 2));
        let mut keys: Vec<ActingKey> = [2, 3].map(|n| secret(n).key().clone()).into();
        keys.sort_by_key(ActingKey::id);
        outer.verify(&of, &keys).unwrap();
        assert_eq!(outer.verify(&of, &keys[..1]), Err(Error::BadSignature));
        assert_eq!(outer.verify(&[0; 32], &keys), Err(Error::BadSignature), "another commit's");
        let inner = InnerAuthor::open(&of, outer.inner.as_ref().unwrap(), &read(2)).unwrap().unwrap();
        assert_eq!((inner.by.actor, &inner.inner), (act(3), &None));
        inner.verify(&of, &[secret(4).key().clone()]).unwrap();
    }
}

// whoever hands a commit on cannot take out or swap who made it: the commit ID holds it, and what the inner authors sign holds
// all else of the header, linked lists whole
#[test]
fn an_inner_author_is_bound_to_its_commit() {
    let c = made(1);
    let other = Header { inner_author: None, ..c.header.clone() };
    assert_ne!(other.id(), c.id());
    assert_eq!(other.inner_digest(), c.header.inner_digest());
    let linked = made(2000).header;
    let mut one_less = linked.clone();
    one_less.aspects.pop();
    let changed: [(&Header, Header); 3] = [(&c.header, Header { undoes: None, own_cover: true, ..c.header.clone() }), (&c.header, Header { by: ActingSecrets::new(act(9), [secret(0x41)]).unwrap().by().clone(), ..c.header.clone() }), (&linked, one_less)];
    for (h, x) in changed {
        assert_ne!(x.inner_digest(), h.inner_digest());
    }
    let mut unread = linked;
    unread.aspects.clear();
    assert_eq!(unread.inner_digest(), None, "a list not resolved");
}
