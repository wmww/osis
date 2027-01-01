//! Successions (spec/actors.md §2, spec/wire.md §4 Successions).

use crate::tests::build::{rng, secret};
use crate::tests::{act, ts};
use crate::*;
use osis_base::{ActingKey, Gives, ActingKeySet, SuccessionId, Value, encode};
use osis_crypto::{ActingSecrets, DataKey, Secret32};
use osis_schema::core_types::SuccessionTold;
use std::sync::Arc;

fn key(n: u8) -> ActingKey {
    secret(n).key().clone()
}
fn by_admin() -> Gives {
    Gives::Admin(ActingKeySet { admin: key(5), write: Some(key(6)), read: None })
}
fn read(s: &SignedSuccession) -> Result<SignedSuccession, Error> {
    match Record::decode(&Record::Succession(s.clone().into()).encode())? {
        Record::Succession(s) => Ok((*s).clone()),
        _ => unreachable!(),
    }
}
fn make(gives: Gives, tell: Option<Tell>) -> (SignedSuccession, Option<Arc<[u8]>>) {
    let by = ActingSecrets::new(act(1), [secret(1)]).unwrap();
    SignedSuccession::make(&by, [SuccessionId([2; 32]), SuccessionId::first(&act(1))], [SuccessionId([2; 32])], gives, ts(9), tell, &mut rng()).unwrap()
}

// it is its actor's by the keys it names, whatever it gives, and says nothing else than was signed
#[test]
fn a_succession_goes_as_it_was_signed() {
    for gives in [by_admin(), Gives::Write { write: key(6), read: None }, Gives::Write { write: key(6), read: Some(key(7)) }, Gives::Nothing, Gives::To(SuccessionId([3; 32]))] {
        let s = make(gives.clone(), None).0;
        let back = read(&s).unwrap();
        assert_eq!((&back, &back.body.gives), (&s, &gives));
        back.verify(&[key(1)]).unwrap();
        assert_eq!(back.verify(&[key(2)]), Err(Error::BadSignature));
        let other = SignedSuccession { body: Succession { ts: ts(10), ..s.body.clone() }, ..s };
        assert_eq!(other.verify(&[key(1)]), Err(Error::BadSignature));
    }
}

// what it gives is read off which keys it holds, none of them twice; it names sets in order, and one at least that it does not put out
#[test]
fn what_is_no_succession() {
    let s = make(by_admin(), None).0;
    let read = |s: SignedSuccession| read(&s).err();
    assert_eq!(read(s.clone()), None);
    let names = Some(Error::Malformed("the names of a succession"));
    for n in [vec![], vec![SuccessionId([2; 32]); 2], vec![SuccessionId([2; 32]), SuccessionId([1; 32])]] {
        assert_eq!(read(SignedSuccession { body: Succession { names: n, puts_out: vec![], ..s.body.clone() }, ..s.clone() }), names);
    }
    for puts_out in [s.body.names.clone(), vec![SuccessionId([4; 32])]] {
        assert_eq!(read(SignedSuccession { body: Succession { puts_out, ..s.body.clone() }, ..s.clone() }), names);
    }
    let twice = [Gives::Admin(ActingKeySet { admin: key(5), write: Some(key(5)), read: None }), Gives::Write { write: key(5), read: Some(key(5)) }];
    let given = |fields: &[(Value, Value)]| {
        let Value::List(mut l) = osis_base::decode(&Record::Succession(s.clone().into()).encode(), &osis_base::Limits::DEFAULT).unwrap() else { unreachable!() };
        let Value::List(body) = &mut l[1] else { unreachable!() };
        body[5] = Value::Map(fields.iter().cloned().collect());
        Record::decode(&encode(&Value::List(l))).err()
    };
    let bad = Some(Error::Malformed("the keys of a succession"));
    let to = (Value::Int(3), Value::Bytes(vec![3; 32]));
    assert_eq!(given(std::slice::from_ref(&to)), None);
    assert_eq!(given(&[(Value::Int(2), key(5).to_value())]), bad, "a key for read alone");
    assert_eq!(given(&[(Value::Int(0), key(5).to_value()), to]), bad, "keys beside a set handed over to");
    for gives in twice {
        assert_eq!(read(SignedSuccession { body: Succession { gives, ..s.body.clone() }, ..s.clone() }), bad);
    }
}

// those with the key it is told under learn who made it and the rest; it stands without that, and nobody can swap it
#[test]
fn what_a_succession_tells() {
    let read = |n: u8| DataKey::new(Secret32::from_bytes([n; 32]));
    let (two, three) = (ActingSecrets::new(act(2), [secret(2)]).unwrap(), ActingSecrets::new(act(3), [secret(3)]).unwrap());
    let (k, inner) = (read(1), read(2));
    let told = SuccessionTold { commits: vec![vec![1; 9]], ..Default::default() };
    let behind = [Behind { key: &inner, by: &three }];
    let (s, sealed) = make(by_admin(), Some(Tell { key: &k, by: &two, behind: &behind, told: &told }));
    let sealed = sealed.unwrap();
    let open = s.open_told(&sealed, &k).unwrap().unwrap();
    assert_eq!((open.inner_author.by.actor, &open.told), (act(2), &told));
    open.inner_author.verify(&open.digest, &[key(2)]).unwrap();
    let next = InnerAuthor::open(&open.digest, open.inner_author.inner.as_ref().unwrap(), &inner).unwrap().unwrap();
    next.verify(&open.digest, &[key(3)]).unwrap();
    assert_eq!(s.open_told(&sealed, &inner), Ok(None), "another key");
    assert!(s.tells(&sealed) && !s.tells(&[0; 40]) && !make(by_admin(), None).0.tells(&sealed));
}
