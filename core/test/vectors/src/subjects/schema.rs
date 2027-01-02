//! `schema/`: canonical encodings of core aspect values written through their typed keys
//! (spec/data-model.md §9). Generated; each sample is checked against the core schema as it goes.

use super::generated_header;
use crate::file::{Record, VecFile};
use crate::hex;
use osis_base::{ActorId, ActingKeyId, CreationRecord, KeyId, Limits, Role, Tid, Value, Time, decode, encode};
use osis_schema::core_types::*;
use osis_schema::{RawKey, Schema, Type, core_schema, validate_write};
use std::collections::{BTreeMap, BTreeSet};

const SPEC: &str = "spec/data-model.md §9";

fn tid(n: u8) -> Tid {
    Tid::from_bytes([n; 24])
}
/// (case, AK, value) per core aspect a commit writes; inputs are repeated bytes.
fn samples() -> Vec<(&'static str, &'static str, Value)> {
    let grant = |role| Grant { role, may_grant: false, floor: None };
    let act = |n| ActorId::from_bytes([n; 32]);
    let grants: Grants = BTreeMap::from([(act(5), Grant { may_grant: true, floor: Some(3.into()), ..grant(Role::Write) }), (ActorId::PUBLIC, grant(Role::Read)), (act(6), grant(Role::Admin))]);
    let of = |n| ActingKeyId([n; 32]);
    let sealed = || Value::Enum(1, Some(Box::new(Value::Bytes(vec![15; 40]))));
    let key = |n| KeyId([n; 32]);
    let record = |n: u32, floor: u32, base| KeyRecord { suite: 1.into(), n: n.into(), check: [8; 32], floor: floor.into(), base };
    let seal_to = |actor| SealId { key: key(1), actor };
    let keys = Keys {
        records: BTreeMap::from([(key(1), record(2, 1, None)), (key(2), record(1, 0, Some(of(3))))]),
        sealed_to: BTreeMap::from([(seal_to(act(13)), BTreeSet::from([of(4), of(5)]))]),
        carries: BTreeMap::from([(key(1), BTreeSet::from([key(6)]))]),
    };
    let secrets = Secrets {
        seals: BTreeMap::from([(seal_to(act(13)), sealed())]),
        history: BTreeMap::from([(key(1), HistoryEntry { nonce: [7; 16], roles: BTreeSet::from([key(7)]), sealed: vec![17; 64] })]),
    };
    let hidden = |n| Hidden::from([(key(1), vec![n; 60])]);
    vec![
        ("created thing", "created.0", CREATED.encode(&CreationRecord::new(ActorId::from_bytes([1; 32]), [2; 32]))),
        ("grants", "roles.0", ROLES.encode(&grants)),
        ("actors", "actor.0", ACTOR.encode(&hidden(24))),
        ("seeds", "seeds.0", SEEDS.encode(&hidden(25))),
        ("kept link", "link.0", LINK.encode(&KeptLink { seed: [26; 32], target: tid(27).into(), single_use: true, until: Some(Time(1_700_000_000_000)) })),
        ("vouch", "vouches.0", VOUCHES.encode(&Time(1_700_000_000_000))),
        ("keys", "keys.0", KEYS.encode(&keys)),
        ("secrets", "secrets.0", SECRETS.encode(&secrets)),
        ("name", "name.0", NAME.encode(&"Trip".to_string())),
        ("body", "body.0", BODY.encode(&"# Plan\n".to_string())),
        ("tag", "tag.0", TAG.encode(&Tag { color: Some("#ff8800".into()) })),
        ("dial", "dial.0", DIAL.encode(&BTreeMap::from([([35; 32], Dial { key: vec![36; 32], urls: vec!["peer://203.0.113.7:4040".to_string()] })]))),
        ("settings", "settings^.0", SETTINGS.encode(&tid(37).into())),
        ("caps", "caps^.0", CAPS.encode(&BTreeMap::from([(act(38), Caps { policy: BTreeMap::from([("cap_bytes".to_string(), 1000.into())]), things: BTreeMap::from([(tid(33).into(), ThingCaps { entries: 5.into(), bytes: 6.into() })]) })]))),
        ("clients", "clients^.0", CLIENTS.encode(&BTreeMap::from([(act(34), Client { secret_hash: [35; 32], until: Some(Time(1_700_000_000_000)), thing: tid(36).into() })]))),
    ]
}

/// `v` decoded and re-encoded through the typed key of `ak`.
fn through_key(ak: &str, v: &Value) -> Value {
    match ak {
        "created.0" => CREATED.encode(&CREATED.decode(v).unwrap()),
        "roles.0" => ROLES.encode(&ROLES.decode(v).unwrap()),
        "actor.0" => ACTOR.encode(&ACTOR.decode(v).unwrap()),
        "seeds.0" => SEEDS.encode(&SEEDS.decode(v).unwrap()),
        "link.0" => LINK.encode(&LINK.decode(v).unwrap()),
        "vouches.0" => VOUCHES.encode(&VOUCHES.decode(v).unwrap()),
        "keys.0" => KEYS.encode(&KEYS.decode(v).unwrap()),
        "secrets.0" => SECRETS.encode(&SECRETS.decode(v).unwrap()),
        "name.0" => NAME.encode(&NAME.decode(v).unwrap()),
        "body.0" => BODY.encode(&BODY.decode(v).unwrap()),
        "tag.0" => TAG.encode(&TAG.decode(v).unwrap()),
        "dial.0" => DIAL.encode(&DIAL.decode(v).unwrap()),
        "settings^.0" => SETTINGS.encode(&SETTINGS.decode(v).unwrap()),
        "caps^.0" => CAPS.encode(&CAPS.decode(v).unwrap()),
        "clients^.0" => CLIENTS.encode(&CLIENTS.decode(v).unwrap()),
        _ => panic!("{ak}: no typed key here"),
    }
}

/// Every struct in `v` (a Rust type's encoding, which writes every field) has exactly the field
/// IDs its schema type `ty` declares: schema/core.osis and core_types are written apart, so a
/// field one lacks fails here.
fn same_fields(sc: &Schema, v: &Value, ty: &Type, name: &str) {
    match (sc.expand(ty).unwrap().as_ref(), v) {
        (Type::Struct(st), Value::Map(m)) => {
            let ids: BTreeSet<Value> = st.fields.keys().map(|i| Value::Int(*i as i64)).collect();
            assert_eq!(m.keys().cloned().collect::<BTreeSet<_>>(), ids, "{name}: struct fields");
            for (i, f) in &st.fields {
                same_fields(sc, m.get(&Value::Int(*i as i64)).unwrap(), &f.ty, name);
            }
        }
        (Type::Map(_, t), Value::Map(m)) => m.values().for_each(|x| same_fields(sc, x, t, name)),
        (Type::List(t), Value::List(l)) => l.iter().for_each(|x| same_fields(sc, x, t, name)),
        (Type::Set(t), Value::Set(l)) => l.iter().for_each(|x| same_fields(sc, x, t, name)),
        _ => {}
    }
}

/// What is hidden in `actor.0`, `seeds.0` and a succession's `told`, by its type in schema/core.osis.
fn hidden_samples() -> Vec<(&'static str, &'static str, Value)> {
    use osis_schema::Codec;
    let (of, act) = (|n| ActingKeyId([n; 32]), |n| ActorId::from_bytes([n; 32]));
    let seal = SeedSeal { keys: BTreeSet::from([of(3), of(4)]), sealed: Value::Enum(1, Some(Box::new(Value::Bytes(vec![5; 40])))) };
    let seeds = Seeds { seals: BTreeMap::from([(SeedId { of: act(1), key: of(2), to: act(6) }, seal)]), earlier: BTreeMap::from([(SeedName { of: act(1), key: of(7) }, [8; 32])]) };
    let told = SuccessionTold { seeds: seeds.clone(), commits: vec![vec![9; 20]], lacking: BTreeSet::from([osis_base::CommitId([10; 32])]), left_out: BTreeSet::from([osis_base::ActorId::from_bytes([11; 32])]) };
    assert_eq!((Seeds::from_value(&seeds.to_value()).unwrap(), SuccessionTold::from_value(&told.to_value()).unwrap()), (seeds.clone(), told.clone()));
    let names = ActorNames::from([(act(1), [2; 32])]);
    vec![("hidden actors", "actor_names", names.to_value()), ("hidden seeds", "seeds", seeds.to_value()), ("told by a succession", "succession_told", told.to_value())]
}

/// One case per core aspect sample.
pub fn core() -> VecFile {
    let s = core_schema();
    let mut cases = Vec::new();
    for (name, ak, v) in samples() {
        // a valid write of its aspect's type, with exactly its struct fields...
        if ak != "created.0" {
            let t = &s.aspects[ak].ty;
            validate_write(s, &v, t).unwrap_or_else(|e| panic!("{name}: {e}"));
            same_fields(s, &v, t, name);
        }
        // ...that survives the canonical round trip and its typed key
        assert_eq!(decode(&encode(&v), &Limits::DEFAULT).unwrap(), v, "{name}");
        assert_eq!(through_key(ak, &v), v, "{name}");
        cases.push(Record::new().with("case", name).with("spec", SPEC).with("ak", ak).with("value", hex(&encode(&v))));
    }
    for (name, ty, v) in hidden_samples() {
        let t = Type::Named(ty.into(), vec![]);
        validate_write(s, &v, &t).unwrap_or_else(|e| panic!("{name}: {e}"));
        same_fields(s, &v, &t, name);
        cases.push(Record::new().with("case", name).with("spec", "spec/wire.md §7").with("type", ty).with("value", hex(&encode(&v))));
    }
    VecFile { header: generated_header("schema", SPEC), cases }
}
