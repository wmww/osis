//! A rotation's names (spec/crypto.md §4 Names): the grant writes on the thing its rotator held that
//! pin a holder below a role (each applied write lowering a holder, and each write giving a
//! holder a role that applied nothing there, marked void), read from its own role timeline and
//! carried in every history box the rotation writes; the keyset commits to them by their digest,
//! so an entry counts only as its rotation commit's. An epoch whose secret a node holds is
//! established there only once some history entry of it has its names met, so a node never uses
//! an epoch while it judges a named write otherwise than the epoch's rotator did.

use osis_base::{CommitId, Role, Tid, Value};
use std::collections::BTreeSet;

/// A commit's key (spec/validity.md §1.2 Order): its position in the role timeline's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Key {
    pub ts: u64,
    pub node: Tid,
    pub commit: CommitId,
}

/// One named grant write on the thing: its commit's key and the holder whose grant it writes;
/// `void`: it applied nothing at the rotator (else it applied, lowering the holder).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Name {
    pub key: Key,
    pub holder: Tid,
    pub void: bool,
}

impl Name {
    /// The write of the commit at `key` on `holder`'s grant, applied.
    pub fn applied(key: Key, holder: Tid) -> Name {
        Name { key, holder, void: false }
    }

    /// The write of the commit at `key` on `holder`'s grant, applying nothing.
    pub fn void(key: Key, holder: Tid) -> Name {
        Name { key, holder, void: true }
    }
}

/// The rotation commit itself, when it departs a holder of the thing (it cannot name its own
/// ID): its departs mark, its `ts`, author and header `blind` (two nodes of one account sign
/// as one author, so `ts` and author alone may repeat).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Own {
    pub ts: u64,
    pub author: Tid,
    pub blind: [u8; 16],
}

impl Own {
    /// Whether this mark names the commit of `key` whose header `blind` is `blind`.
    pub fn is_of(&self, key: &Key, blind: &[u8; 16]) -> bool {
        self.ts == key.ts && self.author == key.node && self.blind == *blind
    }
}

/// What one history entry names: the grant writes its rotator held that pin a holder below a
/// role, and the rotation commit itself when it departs a holder.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Names {
    pub list: BTreeSet<Name>,
    pub departs: Option<Own>,
}

/// The digest of a rotation's names, as its keyset publishes it (spec/wire.md §7).
pub type NamesDigest = [u8; 32];

impl Names {
    /// `[[name*], Opt([ts, author, blind])]`, each name `[ts, author, commit, holder, void]`,
    /// ascending (spec/wire.md §7).
    pub fn to_value(&self) -> Value {
        let list = self
            .list
            .iter()
            .map(|n| Value::List(vec![Value::uint(n.key.ts), Value::bytes(n.key.node.as_bytes()), Value::bytes(&n.key.commit.0), Value::bytes(n.holder.as_bytes()), Value::Bool(n.void)]))
            .collect();
        let own = self.departs.iter().map(|o| Value::List(vec![Value::uint(o.ts), Value::bytes(o.author.as_bytes()), Value::bytes(&o.blind)])).collect();
        Value::List(vec![Value::List(list), Value::List(own)])
    }

    /// The names of `v`; `None` unless it is exactly the encoding `to_value` writes (ascending,
    /// distinct).
    pub fn from_value(v: &Value) -> Option<Names> {
        let Value::List(f) = v else { return None };
        let [Value::List(items), Value::List(own)] = f.as_slice() else { return None };
        let departs = match own.as_slice() {
            [] => None,
            [Value::List(o)] => match o.as_slice() {
                [Value::Int(ts), Value::Bytes(author), Value::Bytes(blind)] => Some(Own { ts: u64::try_from(*ts).ok()?, author: Tid::from_bytes(author.as_slice().try_into().ok()?), blind: blind.as_slice().try_into().ok()? }),
                _ => return None,
            },
            _ => return None,
        };
        let mut list = BTreeSet::new();
        let mut last: Option<Name> = None;
        for it in items {
            let Value::List(x) = it else { return None };
            let [Value::Int(ts), Value::Bytes(node), Value::Bytes(commit), Value::Bytes(holder), Value::Bool(void)] = x.as_slice() else { return None };
            let n = Name {
                key: Key { ts: u64::try_from(*ts).ok()?, node: Tid::from_bytes(node.as_slice().try_into().ok()?), commit: CommitId(commit.as_slice().try_into().ok()?) },
                holder: Tid::from_bytes(holder.as_slice().try_into().ok()?),
                void: *void,
            };
            if last.is_some_and(|l| l >= n) {
                return None;
            }
            last = Some(n);
            list.insert(n);
        }
        Some(Names { list, departs })
    }

    /// BLAKE3 of the canonical bytes of `to_value` (spec/wire.md §7): what the rotation's keyset
    /// carries, binding the history entry to the signed rotation commit.
    pub fn digest(&self) -> NamesDigest {
        *blake3::hash(&osis_base::encode(&self.to_value())).as_bytes()
    }

    /// Every name and the departs mark met under `held` (spec/crypto.md §4 Names).
    pub fn met(&self, held: &dyn Held) -> bool {
        self.list.iter().all(|x| held.met(x)) && self.departs.is_none_or(|o| held.departed(&o))
    }
}

/// What a node holds for judging names (spec/crypto.md §4 Names), for one thing.
pub trait Held {
    /// `n`'s commit is applied here with its `roles.0` part on the thing, every entry its grant
    /// writes reset known, and its write on `n.holder`'s grant judged as the rotator judged it:
    /// standing here (`GrantWrite::stands`) for an applied name, applying nothing for a void one.
    fn met(&self, n: &Name) -> bool;
    /// `node` holds role `r` on the thing now, for keys (spec/crypto.md §4, Holds): a departure
    /// a rotation commit itself makes is covered by it while its signer does.
    fn holds(&self, node: &Tid, r: Role) -> bool;
    /// A held valid keyset of epoch `e` of role `r` (a rotation commit's or a compaction
    /// snapshot's body) publishes `digest` as its names' and its author holds `r` now
    /// (spec/crypto.md §4, Names: the entry is bound to that body; Covers).
    fn publishes(&self, r: Role, e: &osis_crypto::Epoch, digest: &NamesDigest) -> bool;
    /// The commit `own` names (by `ts`, author and `blind`) is a role commit applied here with
    /// its `roles.0` delta on the thing, resolved, each of its grant writes on the thing standing
    /// here (spec/crypto.md §4, Met).
    fn departed(&self, own: &Own) -> bool;
    /// Whether `own` is the departs mark of the held commit at `key` (`Own::is_of` its header).
    fn marks(&self, own: &Own, key: &Key) -> bool;
}

/// Every name met and every rotator holding its role (a node holding everything: tests, and the
/// views whose names were checked when they were made).
pub struct AllHeld;

impl Held for AllHeld {
    fn met(&self, _: &Name) -> bool {
        true
    }
    fn holds(&self, _: &Tid, _: Role) -> bool {
        true
    }
    fn departed(&self, _: &Own) -> bool {
        true
    }
    fn marks(&self, _: &Own, _: &Key) -> bool {
        true
    }
    fn publishes(&self, _: Role, _: &osis_crypto::Epoch, _: &NamesDigest) -> bool {
        true
    }
}
