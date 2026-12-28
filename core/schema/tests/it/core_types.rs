#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
//! Core aspect Rust types and typed keys (spec/data-model.md §9, spec/wire.md §3). A sample of
//! each core aspect, its schema fields and round trips: the `schema/core` generator of osis-vectors.

use osis_base::{Classified, CreationRecord, ErrorClass, Role, Tid, Value};
use osis_schema::core_types::*;
use osis_schema::*;
use std::collections::BTreeMap;

fn tid(n: u8) -> Tid {
    Tid::from_bytes([n; 24])
}

#[test]
fn fixed_lengths_and_unknown_cases() {
    // A key of the wrong length is malformed.
    let key = |alg, len| Value::Map([(Value::Int(0), one(1, osis_base::SIGN_KEY_LEN)), (Value::Int(1), one(alg, len))].into_iter().collect());
    fn one(alg: u64, len: usize) -> Value {
        Value::Enum(alg, Some(Box::new(Value::Bytes(vec![0; len]))))
    }
    let read = <osis_base::ActorKey as Codec>::from_value;
    read(&key(1, osis_base::KEM_KEY_LEN)).unwrap();
    assert_eq!(read(&key(1, 10)).unwrap_err().class(), ErrorClass::BadInput);
    // An unknown agility case is newer data: parked.
    let e = read(&key(2, 0)).unwrap_err();
    assert_eq!((e.kind.clone(), e.class()), (PathErrorKind::UnknownCase(2), ErrorClass::Parked));
    // An unknown role case in a grant: parked, with the path.
    let mut m = ROLES.encode(&BTreeMap::from([(tid(1).into(), Grant { role: Role::Read, may_grant: false, floor: None })]));
    if let Value::Map(mm) = &mut m {
        let e = mm.get_mut(&Value::Weak(tid(1))).unwrap();
        if let Value::Map(f) = e {
            f.insert(Value::Int(0), Value::Enum(9, None));
        }
    }
    let e = ROLES.decode(&m).unwrap_err();
    assert_eq!(e.kind, PathErrorKind::UnknownCase(9));
    assert_eq!(e.path, p![osis_schema::osis_base::Weak(tid(1)), FieldId(0)]);
    // created.0: an unknown case of an actor's key parks; both admin and keys is bad input.
    let rec = CreationRecord::actor(osis_base::LevelKeys::one(osis_base::ActorKey::new([3; osis_base::SIGN_KEY_LEN], [5; osis_base::KEM_KEY_LEN])), Some([6; 32]), [4; 32]).to_value();
    let Value::Map(mut f) = rec else { panic!() };
    let known = f.get(&Value::Int(1)).unwrap().clone();
    let later = Value::Map([(Value::Int(0), key(7, 40))].into_iter().collect());
    f.insert(Value::Int(1), later);
    assert_eq!(CREATED.decode(&Value::Map(f.clone())).unwrap_err().class(), ErrorClass::Parked);
    f.insert(Value::Int(1), known);
    f.insert(Value::Int(0), Value::Weak(tid(1)));
    assert_eq!(CREATED.decode(&Value::Map(f)).unwrap_err().class(), ErrorClass::BadInput);
    // Reader defaults: an keys.0 written with only some fields reads with none for the rest.
    let k = KEYS.decode(&Value::Map(osis_base::ValueMap::new())).unwrap();
    assert_eq!(k, Keys::default());
}

// spec/actors.md §2: what a succession gives is read off which keys it holds, none of them twice
#[test]
fn what_a_succession_gives() {
    let key = |n| osis_base::ActorKey::new([n; osis_base::SIGN_KEY_LEN], [n; osis_base::KEM_KEY_LEN]);
    let (a, b, c) = (key(1), key(2), key(3));
    let set = |write, read| osis_base::LevelKeys { admin: a.clone(), write, read };
    for gives in [Gives::Whole(set(None, None)), Gives::Whole(set(None, Some(b.clone()))), Gives::Whole(set(Some(b.clone()), Some(c.clone()))), Gives::Lower { write: b.clone(), read: None }, Gives::Lower { write: b.clone(), read: Some(c.clone()) }, Gives::Nothing] {
        let s = Succession::new(gives.clone(), Some(vec![1]));
        assert_eq!(SUCCESSION.decode(&SUCCESSION.encode(&s)).unwrap().gives(), Some(gives));
    }
    let bad = |admin, write, read| Succession { admin, write, read, told: None }.gives().is_none();
    assert!(bad(None, None, Some(c.clone())), "read alone");
    assert!(bad(Some(a.clone()), Some(a.clone()), None) && bad(None, Some(b.clone()), Some(b)) && bad(Some(a.clone()), None, Some(a)), "one key twice");
}
