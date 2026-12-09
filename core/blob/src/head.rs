//! Heads (spec/sync-store.md §3, spec/wire.md §11.2 Head): a node's head of a unit is the role keys
//! of its thing's head epochs, the current epochs covering every departure it knows. Nothing is
//! signed or recorded: every holder judges it from the role parts it holds.

use crate::cbor::{get_bytes, get_key};
use crate::Error;
use osis_base::cbor::{Limits, decode, encode};
use osis_base::format::{MAX_MESSAGE, MAX_OBJECT_DEPTH};
use osis_base::{Tid, Value};
use osis_crypto::{RoleKey, VerifyingKey};

/// One head sync epoch as a node knows it: its sync and deposit keys where it holds the epoch's
/// sync secret, and its step keys (spec/sync-store.md §3 Step key).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HeadSync {
    pub sync: Option<VerifyingKey>,
    pub deposit: Option<VerifyingKey>,
    pub step_keys: Vec<[u8; 32]>,
}

/// A node's head of unit `unit_tid` (spec/sync-store.md §3): per role, the keys of its head
/// epochs, each list sorted and distinct. At a node keeping the unit unread while it holds a
/// fight, every side's head epochs, and `sides` the sides that read it differently (none: one
/// reading), which a Delete is judged by (§6 Delete).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Head {
    pub unit_tid: Tid,
    pub sync: Vec<HeadSync>,
    pub write: Vec<VerifyingKey>,
    pub sides: Vec<HeadSide>,
}

/// One side of the fights a node keeping a unit unread holds (spec/sync-store.md §3 Head): the
/// write keys of its head epochs, and the write keys of the epochs another side takes in and it
/// does not, so a stamp under one of those is not of this side.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HeadSide {
    pub write: Vec<[u8; 32]>,
    pub foreign: Vec<[u8; 32]>,
}

/// What a Head answer and a head event carry (spec/wire.md §11.2): per head sync epoch whose
/// sync key the answerer knows, that key and its step keys; and the head write keys, so a head
/// moved by a write rotation alone is seen to move.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WireHead {
    pub sync: Vec<(VerifyingKey, Vec<[u8; 32]>)>,
    pub write: Vec<VerifyingKey>,
}

/// The ID of a head: what tells two heads apart (a head event's, a refusal's), BLAKE3 of its
/// canonical bytes.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub struct HeadId(pub [u8; 32]);

const LIMITS: Limits = Limits::new(MAX_OBJECT_DEPTH, MAX_MESSAGE);

fn keys_value(ks: &[VerifyingKey]) -> Value {
    Value::List(ks.iter().map(|k| Value::bytes(&k.to_bytes())).collect())
}

fn keys_from(v: &Value, what: &'static str) -> Result<Vec<VerifyingKey>, Error> {
    let Value::List(xs) = v else { return Err(Error::Malformed(what)) };
    xs.iter().map(|x| get_key(x, what)).collect()
}

fn opt_key(v: &Value, what: &'static str) -> Result<Option<VerifyingKey>, Error> {
    match v {
        Value::List(x) => match x.as_slice() {
            [] => Ok(None),
            [k] => Ok(Some(get_key(k, what)?)),
            _ => Err(Error::Malformed(what)),
        },
        _ => Err(Error::Malformed(what)),
    }
}

fn step_keys_value(ks: &[[u8; 32]]) -> Value {
    Value::List(ks.iter().map(|k| Value::bytes(k)).collect())
}

fn step_keys_from(v: &Value) -> Result<Vec<[u8; 32]>, Error> {
    let Value::List(xs) = v else { return Err(Error::Malformed("step keys")) };
    xs.iter().map(|x| get_bytes(x, "step key")).collect()
}

impl Head {
    /// A head with each list sorted and distinct.
    pub fn new(unit_tid: Tid, mut sync: Vec<HeadSync>, mut write: Vec<VerifyingKey>) -> Head {
        for s in &mut sync {
            s.step_keys.sort();
            s.step_keys.dedup();
        }
        sync.sort();
        sync.dedup();
        write.sort_by_key(VerifyingKey::to_bytes);
        write.dedup();
        Head { unit_tid, sync, write, sides: Vec::new() }
    }

    /// The head with `sides`, each sorted and distinct; one reading alike names none.
    pub fn with_sides(mut self, mut sides: Vec<HeadSide>) -> Head {
        for x in &mut sides {
            x.write.sort();
            x.write.dedup();
            x.foreign.sort();
            x.foreign.dedup();
        }
        sides.sort();
        sides.dedup();
        if sides.len() < 2 {
            sides.clear();
        }
        self.sides = sides;
        self
    }

    /// Whether a Delete signed under head write key `k` removes an entry whose stamp verified
    /// under `stamp` (none: unstamped) (spec/sync-store.md §6 Delete): one side has `k` at its
    /// head and takes the stamp. With one reading, any head write key.
    pub fn side_deletes(&self, k: &VerifyingKey, stamp: Option<&[u8; 32]>) -> bool {
        let k = k.to_bytes();
        self.sides.is_empty() || self.sides.iter().any(|x| x.write.contains(&k) && stamp.is_none_or(|j| !x.foreign.contains(j)))
    }

    /// Whether it names no key at all.
    pub fn is_empty(&self) -> bool {
        self.sync.is_empty() && self.write.is_empty()
    }

    /// The head keys of role key `r`.
    pub fn keys(&self, r: RoleKey) -> Vec<&VerifyingKey> {
        match r {
            RoleKey::Sync => self.sync.iter().filter_map(|s| s.sync.as_ref()).collect(),
            RoleKey::Deposit => self.sync.iter().filter_map(|s| s.deposit.as_ref()).collect(),
            RoleKey::Write => self.write.iter().collect(),
        }
    }

    /// Whether `k` is a head key of role key `r`.
    pub fn bears(&self, r: RoleKey, k: &VerifyingKey) -> bool {
        self.keys(r).into_iter().any(|x| x == k)
    }

    /// Every step key of a head sync epoch.
    pub fn step_keys(&self) -> impl Iterator<Item = &[u8; 32]> {
        self.sync.iter().flat_map(|s| &s.step_keys)
    }

    /// What a Head answer carries of it (spec/wire.md §11.2).
    pub fn wire(&self) -> WireHead {
        WireHead { sync: self.sync.iter().filter_map(|s| Some((s.sync?, s.step_keys.clone()))).collect(), write: self.write.clone() }
    }

    pub fn to_value(&self) -> Value {
        let sync = self.sync.iter().map(|s| Value::List(vec![Value::List(s.sync.iter().map(|k| Value::bytes(&k.to_bytes())).collect()), Value::List(s.deposit.iter().map(|k| Value::bytes(&k.to_bytes())).collect()), step_keys_value(&s.step_keys)]));
        let raw = |ks: &[[u8; 32]]| Value::List(ks.iter().map(|k| Value::bytes(k)).collect());
        let sides = self.sides.iter().map(|x| Value::List(vec![raw(&x.write), raw(&x.foreign)]));
        Value::List(vec![Value::bytes(self.unit_tid.as_bytes()), Value::List(sync.collect()), keys_value(&self.write), Value::List(sides.collect())])
    }

    pub fn from_value(v: &Value) -> Result<Head, Error> {
        let Value::List(items) = v else { return Err(Error::Malformed("head")) };
        let [unit, sync, write, sides] = items.as_slice() else { return Err(Error::Malformed("head")) };
        let Value::List(sync) = sync else { return Err(Error::Malformed("head sync")) };
        let sync = sync
            .iter()
            .map(|s| {
                let Value::List(f) = s else { return Err(Error::Malformed("head sync")) };
                let [sk, dk, steps] = f.as_slice() else { return Err(Error::Malformed("head sync")) };
                Ok(HeadSync { sync: opt_key(sk, "head sync key")?, deposit: opt_key(dk, "head deposit key")?, step_keys: step_keys_from(steps)? })
            })
            .collect::<Result<_, Error>>()?;
        let Value::List(sides) = sides else { return Err(Error::Malformed("head sides")) };
        let sides = sides
            .iter()
            .map(|x| {
                let Value::List(f) = x else { return Err(Error::Malformed("head side")) };
                let [w, fo] = f.as_slice() else { return Err(Error::Malformed("head side")) };
                Ok(HeadSide { write: step_keys_from(w)?, foreign: step_keys_from(fo)? })
            })
            .collect::<Result<_, Error>>()?;
        Ok(Head::new(Tid::from_bytes(get_bytes(unit, "head unit")?), sync, keys_from(write, "head write key")?).with_sides(sides))
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        encode(&self.to_value())
    }

    pub fn parse(b: &[u8]) -> Result<Head, Error> {
        Head::from_value(&decode(b, &LIMITS)?)
    }

    pub fn id(&self) -> HeadId {
        HeadId(osis_base::hash::hash(&self.to_bytes()))
    }
}

/// `head` on the wire: `[[[sync_pk, [step_key*]]*], [write_pk*]]` (spec/wire.md §11.2).
pub fn wire_head_value(h: &WireHead) -> Value {
    let sync = h.sync.iter().map(|(k, ss)| Value::List(vec![Value::bytes(&k.to_bytes()), step_keys_value(ss)]));
    Value::List(vec![Value::List(sync.collect()), keys_value(&h.write)])
}

/// Reads `head` off the wire.
pub fn wire_head_from(v: &Value) -> Result<WireHead, Error> {
    let Value::List(xs) = v else { return Err(Error::Malformed("head")) };
    let [Value::List(sync), write] = xs.as_slice() else { return Err(Error::Malformed("head")) };
    let sync = sync
        .iter()
        .map(|x| {
            let Value::List(f) = x else { return Err(Error::Malformed("head epoch")) };
            let [k, ss] = f.as_slice() else { return Err(Error::Malformed("head epoch")) };
            Ok((get_key(k, "head sync key")?, step_keys_from(ss)?))
        })
        .collect::<Result<_, Error>>()?;
    Ok(WireHead { sync, write: keys_from(write, "head write key")? })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use osis_crypto::{Secret32, role_key};

    /// Role secrets of a test unit.
    pub(crate) struct Secrets {
        pub write: Secret32,
        pub sync: Secret32,
    }

    pub(crate) const ID: Tid = Tid::from_bytes([5; 15]);

    impl Secrets {
        pub fn new(b: u8) -> Secrets {
            Secrets { write: Secret32::from_bytes([b + 1; 32]), sync: Secret32::from_bytes([b + 4; 32]) }
        }

        /// The head of one epoch per role.
        pub fn head(&self) -> Head {
            let vk = |r, s| role_key(r, s).verifying_key();
            let sync = HeadSync { sync: Some(vk(RoleKey::Sync, &self.sync)), deposit: Some(vk(RoleKey::Deposit, &self.sync)), step_keys: vec![[0; 32]] };
            Head::new(ID, vec![sync], vec![vk(RoleKey::Write, &self.write)])
        }
    }

    // spec/sync-store.md §3, spec/wire.md §11.2: a head round trips; its ID is BLAKE3 of its
    // bytes; it names a key only at its own role; the wire form leaves out a sync epoch whose
    // sync key is not known.
    #[test]
    fn heads_round_trip() {
        let a = Secrets::new(10).head();
        let b = Secrets::new(20).head();
        let mut two = Head::new(ID, [a.sync.clone(), b.sync.clone()].concat(), [a.write.clone(), b.write.clone()].concat());
        assert_eq!(Head::parse(&two.to_bytes()).unwrap(), two);
        assert_eq!(two.id().0, osis_base::hash::hash(&two.to_bytes()));
        assert!(two.bears(RoleKey::Write, &b.write[0]) && !two.bears(RoleKey::Sync, &b.write[0]));
        assert_ne!(a.id(), b.id());
        two.sync[0].sync = None;
        assert_eq!(two.wire().sync.len(), 1);
        assert_eq!(two.wire().write, two.write, "its write keys");
        assert_eq!(wire_head_from(&wire_head_value(&two.wire())).unwrap(), two.wire());
        assert!(Head::parse(&[0x80]).is_err());
        let side = |w: &Head, f: &Head| HeadSide { write: vec![w.write[0].to_bytes()], foreign: vec![f.write[0].to_bytes()] };
        let sided = two.clone().with_sides(vec![side(&a, &b), side(&b, &a)]);
        assert_eq!(Head::parse(&sided.to_bytes()).unwrap(), sided);
    }

    // spec/sync-store.md §6 Delete: with sides, a Delete under a side's head key removes what
    // that side takes, never a stamp under an epoch only the other side takes; with one
    // reading (`with_sides` of one), any head key deletes anything.
    #[test]
    fn a_side_deletes_what_it_takes() {
        let (a, b) = (Secrets::new(10).head(), Secrets::new(20).head());
        let two = Head::new(ID, Vec::new(), [a.write.clone(), b.write.clone()].concat());
        let (ka, kb) = (a.write[0], b.write[0]);
        let side = |w: &VerifyingKey, f: &VerifyingKey| HeadSide { write: vec![w.to_bytes()], foreign: vec![f.to_bytes()] };
        let sided = two.clone().with_sides(vec![side(&ka, &kb), side(&kb, &ka)]);
        assert!(sided.side_deletes(&ka, Some(&ka.to_bytes())) && sided.side_deletes(&ka, None));
        assert!(!sided.side_deletes(&ka, Some(&kb.to_bytes())), "not the other side's stamp");
        let one = two.with_sides(vec![side(&ka, &kb)]);
        assert!(one.sides.is_empty() && one.side_deletes(&ka, Some(&kb.to_bytes())));
    }
}
