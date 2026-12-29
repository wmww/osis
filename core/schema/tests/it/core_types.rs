#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
//! Core aspect Rust types and typed keys (spec/data-model.md §9, spec/wire.md §3). A sample of
//! each core aspect, its schema fields and round trips: the `schema/core` generator of osis-vectors.

use osis_base::{ActorId, Classified, CreationRecord, ErrorClass, Role, Value};
use osis_schema::core_types::*;
use osis_schema::*;
use std::collections::BTreeMap;

fn actor(n: u8) -> ActorId {
    ActorId::from_bytes([n; 32])
}

#[test]
fn fixed_lengths_and_unknown_cases() {
    // An unknown role case in a grant: parked, with the path.
    let mut m = ROLES.encode(&BTreeMap::from([(actor(1), Grant { role: Role::Read, may_grant: false, floor: None })]));
    if let Value::Map(mm) = &mut m {
        let e = mm.get_mut(&actor(1).to_value()).unwrap();
        if let Value::Map(f) = e {
            f.insert(Value::Int(0), Value::Enum(9, None));
        }
    }
    let e = ROLES.decode(&m).unwrap_err();
    assert_eq!(e.kind, PathErrorKind::UnknownCase(9));
    assert_eq!(e.path, Path::root().push(Step::Key(actor(1).to_value())).push(Step::Field(0)));
    // created.0: read whole or not at all.
    let Value::Map(mut f) = CreationRecord::new(actor(1), [4; 32]).to_value() else { panic!() };
    f.insert(Value::Int(9), Value::Int(0));
    assert_eq!(CREATED.decode(&Value::Map(f)).unwrap_err().class(), ErrorClass::BadInput);
    // Reader defaults: an keys.0 written with only some fields reads with none for the rest.
    let k = KEYS.decode(&Value::Map(osis_base::ValueMap::new())).unwrap();
    assert_eq!(k, Keys::default());
}
