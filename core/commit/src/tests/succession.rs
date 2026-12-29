//! Successions (spec/actors.md §2, spec/wire.md §4 Successions).

use crate::tests::build::{rng, secret};
use crate::tests::{act, ts};
use crate::*;
use osis_base::{ActorKey, Gives, LevelKeys, SuccessionId, Value, encode};
use osis_crypto::{ActingKeys, ReadKey, Secret32};
use osis_schema::core_types::SuccessionTold;

fn key(n: u8) -> ActorKey {
    secret(n).key().clone()
}
fn whole() -> Gives {
    Gives::Whole(LevelKeys { admin: key(5), write: Some(key(6)), read: None })
}
fn make(gives: Gives, tell: Option<Tell>) -> SignedSuccession {
    let by = ActingKeys::new(act(1), [secret(1)]).unwrap();
    SignedSuccession::make(&by, [SuccessionId([2; 32]), SuccessionId::first(&act(1))], gives, ts(9), tell, &mut rng()).unwrap()
}

// it is its actor's by the keys it names, whatever it gives, and says nothing else than was signed
#[test]
fn a_succession_goes_as_it_was_signed() {
    for gives in [whole(), Gives::Lower { write: key(6), read: None }, Gives::Lower { write: key(6), read: Some(key(7)) }, Gives::Nothing] {
        let s = make(gives.clone(), None);
        let back = SignedSuccession::decode_blob(&s.encode_blob()).unwrap();
        assert_eq!((&back, &back.body.gives), (&s, &gives));
        back.verify(&[key(1)]).unwrap();
        assert_eq!(back.verify(&[key(2)]), Err(Error::BadSignature));
        let other = SignedSuccession { body: Succession { ts: ts(10), ..s.body.clone() }, ..s };
        assert_eq!(other.verify(&[key(1)]), Err(Error::BadSignature));
    }
}

// what it gives is read off which keys it holds, none of them twice; it names sets in order, and one at least
#[test]
fn what_is_no_succession() {
    let s = make(whole(), None);
    let read = |s: SignedSuccession| SignedSuccession::decode_blob(&s.encode_blob()).err();
    assert_eq!(read(s.clone()), None);
    let names = Some(Error::Malformed("the names of a succession"));
    for n in [vec![], vec![SuccessionId([2; 32]); 2], vec![SuccessionId([2; 32]), SuccessionId([1; 32])]] {
        assert_eq!(read(SignedSuccession { body: Succession { names: n, ..s.body.clone() }, ..s.clone() }), names);
    }
    let twice = [Gives::Whole(LevelKeys { admin: key(5), write: Some(key(5)), read: None }), Gives::Lower { write: key(5), read: Some(key(5)) }];
    let alone = {
        let Value::List(mut l) = osis_base::decode(&s.encode_blob(), &osis_base::Limits::DEFAULT).unwrap() else { unreachable!() };
        let Value::List(body) = &mut l[1] else { unreachable!() };
        body[4] = Value::Map([(Value::Int(2), key(5).to_value())].into_iter().collect());
        SignedSuccession::decode_blob(&encode(&Value::List(l))).err()
    };
    let bad = Some(Error::Malformed("the keys of a succession"));
    assert_eq!(alone, bad, "a key for read alone");
    for gives in twice {
        assert_eq!(read(SignedSuccession { body: Succession { gives, ..s.body.clone() }, ..s.clone() }), bad);
    }
}

// those with the key it is told under learn who made it and the rest; it stands without that, and nobody can swap it
#[test]
fn what_a_succession_tells() {
    let read = |n: u8| ReadKey::new(Secret32::from_bytes([n; 32]));
    let (two, three) = (ActingKeys::new(act(2), [secret(2)]).unwrap(), ActingKeys::new(act(3), [secret(3)]).unwrap());
    let (k, inner) = (read(1), read(2));
    let told = SuccessionTold { commits: vec![vec![1; 9]], ..Default::default() };
    let behind = [Behind { key: &inner, by: &three }];
    let s = make(whole(), Some(Tell { key: &k, by: &two, behind: &behind, told: &told }));
    let back = SignedSuccession::decode_blob(&s.encode_blob()).unwrap();
    let open = back.open_told(&k).unwrap().unwrap();
    assert_eq!((open.inner_author.by.actor, &open.told), (act(2), &told));
    open.inner_author.verify(&open.digest, &[key(2)]).unwrap();
    let next = InnerAuthor::open(&open.digest, open.inner_author.inner.as_ref().unwrap(), &inner).unwrap().unwrap();
    next.verify(&open.digest, &[key(3)]).unwrap();
    assert_eq!(back.open_told(&inner), Ok(None), "another key");
    let bare = SignedSuccession { told: None, ..s.clone() };
    assert_eq!(SignedSuccession::decode_blob(&bare.encode_blob()).unwrap().body.id(), s.body.id());
    let swapped = SignedSuccession { told: Some([0; 40].into()), ..s };
    assert_eq!(SignedSuccession::decode_blob(&swapped.encode_blob()).err(), Some(Error::Malformed("told other than the succession says")));
}
