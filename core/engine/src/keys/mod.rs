//! Things' read keys at this node (spec/keys.md): osis-keys has the rules, this module the facts they
//! read and the acts their answers ask for.
//!
//! - **Stored facts** (`Said`, `Founds`, `Opened`): what each held role commit says of keys in the clear,
//!   what of that this node found true opening it, and the secrets that gave. Nothing else about keys is
//!   kept.
//! - **Derived** (`read`): per thing, its keys as what counts leaves them, its roster as keys read it,
//!   whether a rotation is due, what boxes and history are missing.
//! - **Acts**: `open` opens what the boxes held give; `act` writes rotations, boxes and history, at a
//!   call's own commit or at an input's end; `lost` drops what a lost role gave, and keeps copies.

pub(crate) mod act;
pub(crate) mod lost;
pub(crate) mod open;
pub(crate) mod read;

use crate::engine::facts::{Fact, KeyOf, ValOf};
use crate::engine::maps::{JMap, JSetMap};
use crate::engine::rec::Rec;
use crate::engine::{Indexes, thing_run};
use osis_base::{CommitId, KeyId, Tid, Value};
use osis_crdt::{Encoding, Fragment, SlotRef};
use osis_crypto::{ReadKey, Secret32};
use osis_keys::Found;
use osis_schema::{Codec, RawKey};
use osis_schema::core_types::{self as ct, BoxKey, Keys, Secrets};
use std::collections::BTreeSet;

/// The aspects that are only added to (spec/keys.md §1): no state joins them, each part is read by
/// itself.
pub(crate) fn only_added(ak: &str) -> bool {
    matches!(ak, "keys.0" | "secrets.0" | "vouches.0")
}

// ---- what role commits say ----

/// What the parts of a role commit held or pending say of its thing besides grants, in the clear, whatever their
/// validity; empty once they went as spent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub thing: Tid,
    /// Its `keys.0`.
    pub keys: Keys,
    /// The boxes of its `secrets.0`.
    pub boxes: BTreeSet<BoxKey>,
    /// The keys its `secrets.0` has history entries at.
    pub history: BTreeSet<KeyId>,
    /// What its `actor.0` writes.
    pub actor: Option<bool>,
    /// Of a vouch, the lowering it speaks against (spec/validity.md §1.7).
    pub against: Option<CommitId>,
}

impl Part {
    fn of(thing: Tid) -> Part {
        Part { thing, keys: Keys::default(), boxes: BTreeSet::new(), history: BTreeSet::new(), actor: None, against: None }
    }
    /// What the parts `bodies` (by AK) of a role commit on `thing` say.
    pub(crate) fn said(thing: Tid, bodies: &[(&str, &Fragment)]) -> Part {
        Part::of(thing).with(bodies)
    }
    fn with(mut self, bodies: &[(&str, &Fragment)]) -> Part {
        for (ak, f) in bodies {
            match *ak {
                "keys.0" => self.keys = keys_body(f).unwrap_or_default(),
                "secrets.0" => {
                    let s = secrets_body(f).unwrap_or_default();
                    (self.boxes, self.history) = (s.boxes.into_keys().collect(), s.history.into_keys().collect());
                }
                "actor.0" => self.actor = f.read().and_then(|v| ct::ACTOR.decode(&v).ok()),
                "vouches.0" => self.against = vouch_body(f),
                _ => {}
            }
        }
        self
    }
    /// The keys it writes at.
    pub(crate) fn at(&self) -> BTreeSet<KeyId> {
        self.keys.records.keys().chain(self.boxes.iter().map(|b| &b.key)).chain(&self.history).chain(self.keys.sealed_to.keys().map(|b| &b.key)).copied().collect()
    }
    /// Whether it says anything of keys.
    pub(crate) fn keyed(&self) -> bool {
        self.keys != Keys::default() || !self.boxes.is_empty() || !self.history.is_empty()
    }
}

impl Rec for Part {
    fn to(&self) -> Value {
        Value::List(vec![self.thing.to(), self.keys.to_value(), self.boxes.to_value(), self.history.to_value(), self.actor.to_value(), self.against.to()])
    }
    fn from(v: &Value) -> Option<Part> {
        let Value::List(x) = v else { return None };
        let [thing, keys, boxes, history, actor, against] = x.as_slice() else { return None };
        Some(Part { thing: Rec::from(thing)?, keys: Keys::from_value(keys).ok()?, boxes: Codec::from_value(boxes).ok()?, history: Codec::from_value(history).ok()?, actor: Codec::from_value(actor).ok()?, against: Rec::from(against)? })
    }
}

/// `Part`s by commit, and by thing.
pub struct Said(());

impl Fact for Said {
    const PREFIX: &'static [u8] = b"ks/";
    const REBUILT: bool = true;
    type Map = JMap<CommitId, Part>;
    type By = JSetMap<Tid, CommitId>;
    fn by(c: &KeyOf<Self>, p: &ValOf<Self>) -> Vec<(Tid, CommitId)> {
        vec![(p.thing, *c)]
    }
}

/// The value of a `keys.0` or `secrets.0` delta that only adds: each field a map of fresh entries. One that
/// adds nothing is bad input (spec/commits.md §4).
fn added(f: &Fragment) -> Option<Value> {
    let Some(SlotRef::Frag(Fragment::Struct(st))) = f.slot(Encoding::Struct).filter(|_| f.is_plain_struct()) else { return None };
    for id in st.field_ids() {
        let Some(SlotRef::Frag(Fragment::Map(m))) = st.field(id).filter(|x| !x.has_reset()).and_then(|x| x.slot(Encoding::Map)) else { return None };
        let mut seen = BTreeSet::new();
        for (_, reset, k, v) in m.entries() {
            let (None, Some(k), Some(_)) = (reset, k, v) else { return None };
            if !seen.insert(k.clone()) {
                return None;
            }
        }
    }
    f.read()
}

/// A `keys.0` delta as what it adds; `None`: bad input.
pub(crate) fn keys_body(f: &Fragment) -> Option<Keys> {
    ct::KEYS.decode(&added(f)?).ok().filter(|k| *k != Keys::default())
}

/// A `secrets.0` delta as what it adds; `None`: bad input.
pub(crate) fn secrets_body(f: &Fragment) -> Option<Secrets> {
    ct::SECRETS.decode(&added(f)?).ok().filter(|s| !s.boxes.is_empty() || !s.history.is_empty())
}

/// The one commit ID a `vouches.0` delta adds; `None`: bad input.
fn vouch_body(f: &Fragment) -> Option<CommitId> {
    let ids = ct::VOUCHES.decode(&f.read()?).ok()?;
    let one = ids.first().filter(|_| ids.len() == 1)?;
    Some(CommitId(one.as_slice().try_into().ok()?))
}

/// Refuses a `keys.0` or `secrets.0` part that breaks a rule of its layout or does more than add
/// (spec/keys.md §1, spec/wire.md §7), judged alone: what the two say of each other is checked by whoever
/// opens them (`Founds`).
pub(crate) fn check_part(h: &osis_commit::Header, (ai, d): &(usize, osis_commit::Decoded)) -> crate::error::Result<()> {
    let (Some(a), Some(r)) = (h.aspects.get(*ai), &h.role) else { return Ok(()) };
    match a.ak.as_str() {
        "keys.0" => {
            let keys = keys_body(d.fragment()).ok_or(crate::error::Error::BadInput("keys.0 does other than add"))?;
            Ok(osis_keys::well_formed(&a.tid, &r.supersedes, &keys, None)?)
        }
        "secrets.0" => secrets_body(d.fragment()).map(drop).ok_or(crate::error::Error::BadInput("secrets.0 does other than add")),
        // (a vouch is its one part and a list: spec/validity.md §1.7)
        "vouches.0" if h.frontier.is_none() || h.aspects.len() != 1 || vouch_body(d.fragment()).is_none() => Err(crate::error::Error::BadInput("vouches.0 that is no vouch")),
        _ => Ok(()),
    }
}

/// Notes what the parts `bodies` (by AK) of role commit `id` on `thing` say.
pub(crate) fn note(ix: &mut Indexes, id: &CommitId, thing: Tid, bodies: &[(&str, &Fragment)]) {
    let p = ix.said.get(id).cloned().unwrap_or_else(|| Part::of(thing)).with(bodies);
    if p != Part::of(thing) {
        ix.said.put(Said(()), *id, p);
    }
}

/// Part `ak` of commit `id` is held no more.
pub(crate) fn forget_part(ix: &mut Indexes, id: &CommitId, ak: &str) {
    if only_added(ak) {
        ix.found.take(Founds(()), id);
    }
    let Some(mut p) = ix.said.get(id).cloned() else { return };
    match ak {
        "keys.0" => p.keys = Keys::default(),
        "secrets.0" => (p.boxes, p.history) = Default::default(),
        "actor.0" => p.actor = None,
        "vouches.0" => p.against = None,
        _ => return,
    }
    if p == Part::of(p.thing) {
        ix.said.take(Said(()), id);
    } else {
        ix.said.put(Said(()), *id, p);
    }
}

/// Commit `id` is held no more.
pub(crate) fn forget_commit(ix: &mut Indexes, id: &CommitId) {
    ix.said.take(Said(()), id);
    ix.found.take(Founds(()), id);
}

/// What this node found of the boxes and history entries of each held role commit it opened any of
/// (`osis_keys::Found`): each is opened once.
pub struct Founds(());

impl Rec for Found {
    fn to(&self) -> Value {
        Value::List(vec![self.boxes.to_value(), self.history.to_value()])
    }
    fn from(v: &Value) -> Option<Found> {
        let Value::List(x) = v else { return None };
        let [boxes, history] = x.as_slice() else { return None };
        Some(Found { boxes: Codec::from_value(boxes).ok()?, history: Codec::from_value(history).ok()? })
    }
}

impl Fact for Founds {
    const PREFIX: &'static [u8] = b"kf/";
    type Map = JMap<CommitId, Found>;
    type By = ();
}

// ---- the secrets held ----

/// A secret this node opened, with the rest of its key ID's hash, by which whoever it is handed to
/// checks it (spec/keys.md §1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Secret {
    Key(ReadKey, [u8; 32]),
    /// A roles secret, of a key this node may not read by.
    Roles(Secret32, [u8; 32]),
}

impl Rec for Secret {
    fn to(&self) -> Value {
        let (whole, s, rest) = match self {
            Secret::Key(k, rest) => (true, k.secret(), rest),
            Secret::Roles(s, rest) => (false, s, rest),
        };
        Value::List(vec![Value::Bool(whole), Value::bytes(s.expose()), Value::bytes(rest)])
    }
    fn from(v: &Value) -> Option<Secret> {
        let Value::List(x) = v else { return None };
        let [Value::Bool(whole), Value::Bytes(s), rest] = x.as_slice() else { return None };
        let (s, rest) = (Secret32::from_bytes(s.as_slice().try_into().ok()?), rest.as_array()?);
        Some(if *whole { Secret::Key(ReadKey::new(s), rest) } else { Secret::Roles(s, rest) })
    }
}

/// The secrets held, by thing and key: shredded as they go. A derived key's is not here: it follows
/// its base's (`State::derived_keys`).
pub struct Opened(());

impl Fact for Opened {
    const PREFIX: &'static [u8] = b"k/";
    const SHRED: bool = true;
    type Map = JMap<(Tid, KeyId), Secret>;
    type By = ();
    fn map() -> Self::Map {
        JMap::by_run(|k| thing_run(&k.0))
    }
}
