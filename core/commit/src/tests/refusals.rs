//! Every rule that refuses a peer's commit (spec/wire.md §4, spec/commits.md §2, §3, §4): tables of
//! one change to a valid header, blob, section, path entry or delta, each with the exact outcome,
//! so a row shows its own rule and no earlier one. `Ok` rows stand at a rule's edge. Chunk trees:
//! tree.rs.

use crate::Error::{self, Cbor, Invalid, Malformed, UnknownVersion};
use crate::tests::build::{content, key, purging, rng};
use crate::tests::verify::{dedup, one_commit, sec};
use crate::tests::{SESSION, header_value, sample_header, t, ts};
use crate::*;
use osis_base::DecodeError::Shape;
use osis_base::cbor::Item;
use osis_base::format::{CHUNK_THRESHOLD, MAX_PATH_THINGS};
use osis_base::{Actor, Ak, CommitId, KeyActorId, KeyId, Link, Tid, Value, encode};
use osis_crdt::{AnyView, Delta, Interner, Writer, create, encode_delta};
use osis_crypto::{Secret32, delta_hash};
use osis_schema::PurgeBy;
use std::collections::BTreeMap;

type Row<'a, T> = (&'a str, &'a dyn Fn(&mut T), Result<(), Error>);

/// `base` passes `judge`, and with each row's change gives the row's outcome.
fn table<T: Clone>(base: &T, judge: &dyn Fn(&T) -> Result<(), Error>, rows: &[Row<T>]) {
    judge(base).unwrap();
    for (name, spoil, want) in rows {
        let mut x = base.clone();
        spoil(&mut x);
        assert_eq!(judge(&x), *want, "{name}");
    }
}

/// A header as a peer sends it: decoded, then validated.
fn received(h: &Header) -> Result<(), Error> {
    Header::decode(&h.encode())?.validate()
}

fn ak(s: &str) -> Ak {
    Ak::new(s).unwrap()
}

fn tids(n: usize) -> Vec<Tid> {
    (0..n).map(|i| t(i as u8 + 100)).collect()
}

fn list(items: &[Value]) -> Value {
    Value::List(items.to_vec())
}

fn bytes(n: usize) -> Value {
    Value::Bytes(vec![7; n])
}

fn link() -> Link {
    Link { hash: [1; 32], blob: osis_base::BlobId([2; 32]), suite: 1, key: [7; 32], salt: [0; 16] }
}

/// A role commit writing `name` of one thing, its first.
pub(crate) fn role(name: &str) -> Header {
    let mut h = Header { kind: Kind::Role, form: Form::Commit, path: Paths::default(), ..sample_header() };
    h.aspects[0].ak = ak(name);
    h.aspects[0].expires = None;
    h.aspects[0].purge_by = retention::ROLE_PURGE_BY;
    h.role = Some(RoleHead::default());
    h
}

/// What role commit `h` says besides its aspects.
fn says(h: &mut Header) -> &mut RoleHead {
    h.role.as_mut().unwrap()
}

/// The sample thing's `purge.0`, what a request naming it is carried by.
fn request() -> AspectEntry {
    AspectEntry { ak: ak("purge.0"), expires: None, replaces: None, original_floor: 0, ..sample_header().aspects[0].clone() }
}

fn snapshot() -> Header {
    let mut h = Header { kind: Kind::Snapshot, form: Form::Commit, undoes: None, ..sample_header() };
    let a = &mut h.aspects[0];
    (a.lo, a.hi, a.purge_by) = (0, 0, PurgeBy::Writer);
    h
}

const COUNTERS: Error = Malformed("counter range");
const NO_COUNTERS: Error = Malformed("counter range of a commit without own writes");
const CLASS: Error = Invalid("aspect of the wrong class for the commit kind");
const RECORD: Error = Invalid("created.0 in a commit without own writes or an ephemeral one");
const REPLACE: Error = Invalid("purge on replace of a delta that is no value's write");
const FORM: Error = Invalid("session form outside a content commit");
const OWN_COVER: Error = Invalid("own cover not a durable snapshot");
const CREATED_ITEM: Error = Invalid("purge item on created.0 by commit");
const GROUP: Error = Malformed("aspect group arity");
const UNSORTED: Error = Malformed("list items not sorted and distinct");

const ONE_THING: Error = Malformed("a role commit of other than one thing");
const NO_END_PART: Error = Invalid("an end or a grant without the part that makes it");
const OPENS: Error = Invalid("opening a grant it does not end");
const FRONTIER: Error = Invalid("frontier outside a role commit");
const RELAY: Error = Invalid("relay-only commit not a snapshot, or with an expiry or an undo");
const UNPLACED: Error = Invalid("purge item on a thing without its purge.0");
const APART: Error = Invalid("a blob of deltas ending at different times");
const FIXED: Error = Malformed("purge-by of a fixed-retention aspect");

#[test]
fn content_headers() {
    let item = |tid, a: &str| PurgeItem::Aspect { tid: t(tid), ak: ak(a) };
    let wall = sample_header().ts.wall_ms().0;
    table(&sample_header(), &received, &[
        ("no aspect", &|h| h.aspects.clear(), Err(Malformed("no aspects"))),
        ("an aspect twice", &|h| h.aspects.push(h.aspects[0].clone()), Err(Malformed("aspects not sorted and distinct"))),
        ("an empty counter range", &|h| h.aspects[0].lo = 2, Err(COUNTERS)),
        ("counter 0", &|h| h.aspects[0].lo = 0, Err(COUNTERS)),
        ("a role aspect", &|h| { h.aspects[0].ak = ak("roles.0"); h.aspects[0].purge_by = PurgeBy::Admin }, Err(CLASS)),
        ("a record not purgeable by admin", &|h| h.aspects[0].ak = ak("created.0"), Err(Invalid("created.0 not purgeable by admin"))),
        ("a record, expiring", &|h| { h.aspects[0].ak = ak("created.0"); h.aspects[0].purge_by = PurgeBy::Admin }, Ok(())),
        ("a value purged on replace", &|h| h.aspects[0].purge_on_replace = true, Ok(())),
        ("a signal purged on replace", &|h| { h.aspects[0].purge_on_replace = true; h.aspects[0].ak = ak("app:ping~0") }, Err(REPLACE)),
        ("a fixed-retention aspect purged on replace", &|h| { h.aspects[0].purge_on_replace = true; h.aspects[0].ak = ak("purge.0") }, Err(REPLACE)),
        ("another purge-by than the fixed one", &|h| { h.aspects[0].ak = ak("purge.0"); (h.aspects[0].purge_by, h.aspects[0].expires) = (PurgeBy::Writer, None) }, Err(FIXED)),
        ("a fixed-retention aspect, expiring", &|h| h.aspects[0].ak = ak("purge.0"), Err(Invalid("expires on a fixed-retention aspect"))),
        ("a history setting, expiring", &|h| h.aspects[0].ak = ak("retention^.0"), Ok(())),
        ("expired as written", &|h| h.aspects[0].expires = Some(wall), Err(Invalid("expires not after the commit's ts"))),
        ("expiring just after", &|h| h.aspects[0].expires = Some(wall + 1), Ok(())),
        ("expiring as late as can be", &|h| h.aspects[0].expires = Some(FOREVER), Ok(())),
        ("purge items out of order", &|h| h.purge = vec![item(4, "a.0"), item(3, "a.0")], Err(Malformed("list items not sorted and distinct"))),
        ("a purge item twice", &|h| h.purge = vec![item(3, "a.0"); 2], Err(Malformed("list items not sorted and distinct"))),
        ("purging a role aspect", &|h| h.purge = vec![item(3, "roles.0")], Err(Invalid("purge request naming role-class deltas"))),
        ("destroying a thing", &|h| { h.purge = vec![item(3, "created.0")]; h.aspects.insert(0, request()) }, Ok(())),
        ("purging without a purge.0", &|h| h.purge = vec![item(3, "a.0")], Err(UNPLACED)),
        ("with one on another thing alone", &|h| { h.purge = vec![item(4, "a.0")]; h.aspects.insert(0, request()) }, Err(UNPLACED)),
        ("two deltas ending apart", &|h| h.aspects.push(AspectEntry { ak: ak("app:title.10"), expires: Some(FOREVER), ..h.aspects[0].clone() }), Ok(())),
        ("the second expired as written", &|h| h.aspects.push(AspectEntry { ak: ak("app:title.10"), expires: Some(wall), ..h.aspects[0].clone() }), Err(Invalid("expires not after the commit's ts"))),
        ("purging a record by commit", &|h| h.purge = vec![PurgeItem::Commit { tid: t(3), ak: ak("created.0"), ts: ts(1), src: osis_crdt::Source::commit(CommitId([7; 32])) }], Err(CREATED_ITEM)),
        ("a frontier", &|h| h.frontier = Some([].into()), Err(FRONTIER)),
        ("an own cover", &|h| h.own_cover = true, Err(OWN_COVER)),
    ]);
}

#[test]
fn other_kinds_of_header() {
    table(&role("roles.0"), &received, &[
        ("session form", &|h| h.form = SESSION, Err(FORM)),
        ("acting for another", &|h| h.path = Paths::One(Path::through(t(9))), Err(Invalid("a path this commit may not state"))),
        ("through another, for its author", &|h| h.path = Paths::One(Path { purge: 0, ..Path::through(t(9)) }), Ok(())),
        ("a content aspect", &|h| h.aspects[0].ak = ak("app:title.0"), Err(CLASS)),
        ("a record", &|h| h.aspects[0].ak = ak("created.0"), Ok(())),
        ("expiring", &|h| h.aspects[0].expires = Some(FOREVER), Err(Invalid("expires on a role commit"))),
        ("purging", &|h| h.purge = vec![PurgeItem::Aspect { tid: t(3), ak: ak("app:title.0") }], Err(Invalid("purge request on a role commit"))),
        ("another purge-by than the fixed one", &|h| h.aspects[0].purge_by = PurgeBy::Writer, Err(FIXED)),
        ("purged on replace", &|h| h.aspects[0].purge_on_replace = true, Err(REPLACE)),
        ("ends, each kind of actor", &|h| says(h).ends = vec![Actor::Key(KeyActorId([9; 32])), Actor::PUBLIC, t(7).into()], Ok(())),
        ("a mark", &|h| says(h).marks = vec![[1; 32]], Ok(())),
        ("marks out of order", &|h| says(h).marks = vec![[2; 32], [1; 32]], Err(UNSORTED)),
        ("opening a grant it ends", &|h| (says(h).ends, says(h).opens) = (vec![t(7).into()], Some(Opens { keys: None, secrets: vec![[1; 32]] })), Ok(())),
        ("opening and marking", &|h| (says(h).ends, says(h).marks, says(h).opens) = (vec![t(7).into()], vec![[2; 32]], Some(Opens { keys: None, secrets: vec![[1; 32]] })), Err(Invalid("a leave that puts a grant"))),
        ("opening with no end", &|h| says(h).opens = Some(Opens { keys: None, secrets: vec![[1; 32]] }), Err(OPENS)),
        ("opening with another's keys", &|h| (says(h).ends, says(h).opens) = (vec![t(7).into()], Some(Opens { keys: Some(osis_base::ActorKeys::new([4; 32], [5; osis_base::KEM_KEY_LEN])), secrets: vec![[1; 32]] })), Err(OPENS)),
        ("an end saying retain", &|h| (says(h).ends, says(h).retains) = (vec![t(7).into(), t(8).into()], vec![t(8).into()]), Ok(())),
        ("an end twice", &|h| says(h).ends = vec![t(7).into(); 2], Err(UNSORTED)),
        ("ends out of order", &|h| says(h).ends = vec![t(7).into(), Actor::Key(KeyActorId([9; 32]))], Err(UNSORTED)),
        ("closing with no actor.0", &|h| says(h).closes = true, Err(NO_END_PART)),
        ("a lowering's frontier", &|h| h.frontier = Some([].into()), Ok(())),
        ("superseded keys with no keys.0", &|h| says(h).supersedes = vec![KeyId([1; 32])], Err(Invalid("superseded keys without a new one"))),
        ("a commit twice in its basis", &|h| says(h).basis = vec![CommitId([1; 32]); 2], Err(UNSORTED)),
        ("a commit beside its basis twice", &|h| says(h).beside = vec![CommitId([1; 32]); 2], Err(UNSORTED)),
        ("a commit in its basis and beside it", &|h| (says(h).basis, says(h).beside) = (vec![CommitId([1; 32])], vec![CommitId([1; 32])]), Err(Malformed("a role head's lists not sorted and distinct"))),
        ("its basis out of order", &|h| says(h).basis = vec![CommitId([2; 32]), CommitId([1; 32])], Err(UNSORTED)),
        ("two things", &|h| h.aspects.push(AspectEntry { tid: t(4), ..h.aspects[0].clone() }), Err(ONE_THING)),
        ("no basis at all", &|h| h.role = None, Err(GROUP)),
    ]);
    table(&role("keys.0"), &received, &[
        ("superseding", &|h| says(h).supersedes = vec![KeyId([1; 32]), KeyId([2; 32])], Ok(())),
        ("an end with no roles.0", &|h| says(h).ends = vec![t(7).into()], Err(NO_END_PART)),
        ("a grant with no roles.0", &|h| says(h).marks = vec![[1; 32]], Err(NO_END_PART)),
        ("a key superseded twice", &|h| says(h).supersedes = vec![KeyId([1; 32]); 2], Err(UNSORTED)),
        ("ephemeral", &|h| h.ephemeral = Some(EphClass::Plain), Err(Invalid("ephemeral commit neither a content commit nor a snapshot"))),
    ]);
    table(&role("actor.0"), &received, &[("closing", &|h| says(h).closes = true, Ok(()))]);
    table(&snapshot(), &received, &[
        ("a first counter", &|h| h.aspects[0].lo = 1, Err(NO_COUNTERS)),
        ("a last counter", &|h| h.aspects[0].hi = 1, Err(NO_COUNTERS)),
        ("session form", &|h| h.form = SESSION, Err(FORM)),
        ("a record", &|h| h.aspects[0].ak = ak("created.0"), Err(RECORD)),
        ("purgeable by admin", &|h| h.aspects[0].purge_by = PurgeBy::Admin, Err(Invalid("snapshot delta not purgeable by writer"))),
        ("purged on replace", &|h| h.aspects[0].purge_on_replace = true, Err(REPLACE)),
        ("an own cover", &|h| h.own_cover = true, Ok(())),
        ("an ephemeral own cover", &|h| { h.own_cover = true; h.ephemeral = Some(EphClass::Plain) }, Err(OWN_COVER)),
        ("ephemeral", &|h| h.ephemeral = Some(EphClass::Plain), Ok(())),
    ]);
    let mut e = sample_header();
    e.ephemeral = Some(EphClass::Plain);
    e.aspects[0].purge_by = PurgeBy::Writer;
    table(&e, &received, &[
        ("commit form", &|h| h.form = Form::Commit, Ok(())),
        ("a record", &|h| h.aspects[0].ak = ak("created.0"), Err(RECORD)),
        ("a purge request", &|h| { h.purge = vec![PurgeItem::Aspect { tid: t(3), ak: ak("a.0") }]; h.aspects.insert(0, request()) }, Err(Invalid("ephemeral commit with a purge or linked lists"))),
        ("purgeable by admin", &|h| h.aspects[0].purge_by = PurgeBy::Admin, Err(Invalid("ephemeral commit with a purge-by other than writer"))),
        ("relay-only", &|h| { h.ephemeral = Some(EphClass::Relay); (h.aspects[0].expires, h.undoes) = (None, None) }, Err(RELAY)),
    ]);
    let mut relay = Header { ephemeral: Some(EphClass::Relay), ..snapshot() };
    relay.aspects[0].expires = None;
    table(&relay, &received, &[
        ("an expiry", &|h| h.aspects[0].expires = Some(FOREVER), Err(RELAY)),
        ("an undo", &|h| h.undoes = Some(CommitId([4; 32])), Err(RELAY)),
    ]);
}

// What decoding refuses before `validate` reads it, or only a resolved header shows: the rules hold
// for what a builder is given, and for linked lists.
#[test]
fn headers_in_hand() {
    let item = |tid| PurgeItem::Aspect { tid: t(tid), ak: ak("a.0") };
    table(&sample_header(), &Header::validate, &[
        ("an aspect twice", &|h| h.aspects.push(h.aspects[0].clone()), Err(Malformed("aspects not sorted and distinct"))),
        ("a purge item twice", &|h| h.purge = vec![item(3); 2], Err(Malformed("purge not sorted and distinct"))),
        ("the last counter", &|h| h.aspects[0].hi = FOREVER, Ok(())),
        ("a counter past it", &|h| h.aspects[0].hi = FOREVER + 1, Err(Malformed("integer above 2^63 - 1"))),
        ("an expiry past it", &|h| h.aspects[0].expires = Some(FOREVER + 1), Err(Malformed("integer above 2^63 - 1"))),
        ("a list not resolved", &|h| h.links.purge = Some(link()), Err(Error::Missing)),
        ("an ephemeral commit's linked list", &|h| { h.ephemeral = Some(EphClass::Plain); h.links.aspects = Some(link()) }, Err(Invalid("ephemeral commit with a purge or linked lists"))),
    ]);
}

/// The header of `items`, decoded.
fn read(items: &[Value]) -> Result<(), Error> {
    Header::decode(&encode(&list(items))).map(drop)
}

#[test]
fn header_fields() {
    const SIZE: Error = Malformed("expected a byte string of its length");
    const LOSSY: Error = Malformed("not canonical");
    const FIELDS: Error = Malformed("header arity");
    const FRONTIER: Error = Malformed("frontier");
    let (me, int) = (Value::bytes(t(1).as_bytes()), Value::Int);
    let Value::List(fields) = header_value(&sample_header()) else { unreachable!() };
    let set = |i: usize, v: Value| move |h: &mut Vec<Value>| h[i] = v.clone();
    table(&fields, &|f| read(f), &[
        ("version 0", &set(0, int(0)), Err(LOSSY)),
        ("version 2", &set(0, int(2)), Err(UnknownVersion(2))),
        ("a short author", &set(1, bytes(14)), Err(SIZE)),
        ("author and key", &set(1, list(&[me.clone(), bytes(32)])), Ok(())),
        ("a key actor's whole key", &set(1, list(&[me.clone(), Value::Enum(1, Some(Box::new(bytes(32))))])), Err(SIZE)),
        ("an author alone in its array", &set(1, list(std::slice::from_ref(&me))), Err(Malformed("author"))),
        ("two keys", &set(1, list(&[me.clone(), bytes(32), bytes(32)])), Err(Malformed("author"))),
        ("a short key", &set(1, list(&[me.clone(), bytes(31)])), Err(SIZE)),
        ("kind 3", &set(3, int(3)), Err(Malformed("kind"))),
        ("dot form 1 alone", &set(5, int(1)), Err(Malformed("dot form"))),
        ("dot form 2", &set(5, list(&[int(2), bytes(16)])), Err(Malformed("dot form"))),
        ("a short session nonce", &set(5, list(&[int(1), bytes(15)])), Err(SIZE)),
        ("a short blind", &set(9, bytes(15)), Err(SIZE)),
        ("ephemeral marker 2", &set(11, list(&[int(2)])), Err(Malformed("ephemeral marker"))),
        ("a frontier of another shape", &set(10, list(&[int(5)])), Err(Cbor(Shape))),
        ("a frontier of no set", &set(10, list(&[Value::Map([(int(0), list(&[]))].into())])), Err(Cbor(Shape))),
        ("a frontier under field 1", &set(10, list(&[Value::Map([(int(1), Value::Set(Default::default()))].into())])), Err(FRONTIER)),
        ("a frontier of two fields", &set(10, list(&[Value::Map([(int(0), Value::Set(Default::default())), (int(1), int(0))].into())])), Err(FRONTIER)),
        ("flags 0", &|h| h.push(int(0)), Err(LOSSY)),
        ("a reserved flag", &|h| h.push(int(2)), Err(LOSSY)),
        ("a field past the flags", &|h| h.extend([int(1), int(1)]), Err(FIELDS)),
        ("a field missing", &|h| drop(h.pop()), Err(FIELDS)),
    ]);
    // the one group `[tid, ak, lo, hi, by, expires, hash, replaces]`
    let Value::List(groups) = &fields[6] else { unreachable!() };
    let Value::List(group) = &groups[0] else { unreachable!() };
    let id = bytes(32);
    let judge = |g: &Vec<Value>| {
        let mut f = fields.clone();
        f[6] = list(&[list(g)]);
        read(&f)
    };
    table(group, &judge, &[
        ("no aspect", &|g| g.truncate(1), Err(GROUP)),
        ("an aspect cut short", &|g| g.truncate(7), Err(GROUP)),
        ("purge-by 0", &set(4, int(0)), Err(Malformed("purge-by class"))),
        ("purge-by 4", &set(4, int(4)), Err(Malformed("purge-by class"))),
        ("two expiries", &set(5, list(&[int(1), int(2)])), Err(Malformed("aspect expires arity"))),
        ("a short delta hash", &set(6, bytes(31)), Err(Cbor(Shape))),
        ("a replaced fire's floor 0", &set(7, list(&[id.clone(), int(0)])), Err(Malformed("aspect replaces floor 0"))),
        ("a third item in it", &set(7, list(&[id.clone(), int(1), int(1)])), Err(Malformed("aspect replaces arity"))),
    ]);
    // a linked list is read without the header's re-encode: its groups ascend, with nothing after
    let groups = |tids: [u8; 2]| encode(&list(&tids.map(|n| list(&[&[Value::bytes(t(n).as_bytes())], &group[1..]].concat()))));
    let linked = |b: &[u8]| sample_header().read_list(ListField::Aspects, b);
    linked(&groups([3, 4])).unwrap();
    for tids in [[4, 3], [3, 3]] {
        assert_eq!(linked(&groups(tids)), Err(Malformed("aspect groups not sorted and distinct")));
    }
    assert_eq!(linked(&[groups([3, 4]), vec![0]].concat()), Err(Cbor(osis_base::DecodeError::Trailing)));
    let mut b = encode(&Value::Map([(int(0), Value::Set([bytes(32), Value::Bytes(vec![8; 32])].into()))].into()));
    assert_eq!(frontier_ids(&b).unwrap().len(), 2);
    let at = b.len() - 68;
    b[at..].rotate_left(34);
    assert_eq!(frontier_ids(&b), Err(Malformed("list items not sorted and distinct")));
    // a purge item by commit names a session or a commit; items have two to four fields
    let purge = |p: &[Value]| {
        let mut f = fields.clone();
        f[7] = list(&[list(p)]);
        read(&f)
    };
    let base = [me, Value::Str("a.0".into()), int(1 << 20)];
    for n in [31, 32] {
        purge(&[&base[..], &[bytes(n)]].concat()).unwrap();
    }
    assert_eq!(purge(&[&base[..], &[bytes(30)]].concat()), Err(Malformed("purge source")));
    assert_eq!(purge(&base[..1]), Err(Malformed("purge item arity")));
}

#[test]
fn stated_paths() {
    const LISTED: Error = Malformed("path longer than MAX_PATH_THINGS, or listing a thing twice or its author");
    const MARKS: Error = Malformed("path marks not canonical or past its hops");
    // [index, tid*, marks?]
    let judge = |p: &Vec<Value>| Path::read(Item::parse(&encode(&list(p)), &crate::header::LIMITS)?, &t(1)).map(drop);
    let things = |v: Vec<Tid>| move |p: &mut Vec<Value>| p.splice(1.., v.iter().map(|t| Value::bytes(t.as_bytes()))).for_each(drop);
    let marks = |m: &[u8]| {
        let m = Value::bytes(m);
        move |p: &mut Vec<Value>| p.push(m.clone())
    };
    table(&vec![Value::Int(1), Value::bytes(t(2).as_bytes())], &judge, &[
        ("the empty path", &|p| *p = vec![Value::Int(0)], Ok(())),
        ("no index", &|p| p.clear(), Err(Malformed("empty path"))),
        ("an index past its things", &|p| p[0] = Value::Int(2), Err(Malformed("purge-author index out of range"))),
        ("MAX_PATH_THINGS", &things(tids(MAX_PATH_THINGS)), Ok(())),
        ("one more", &things(tids(MAX_PATH_THINGS + 1)), Err(LISTED)),
        ("a thing twice", &things(vec![t(2), t(2)]), Err(LISTED)),
        ("its author", &things(vec![t(1)]), Err(LISTED)),
        ("marks on both hops", &marks(&[0b11]), Ok(())),
        ("empty marks", &marks(&[]), Err(MARKS)),
        ("a zero byte last", &marks(&[1, 0]), Err(MARKS)),
        ("a hop past the last", &marks(&[0b100]), Err(MARKS)),
        ("marks past the bits read", &marks(&[&[1][..], &[0; 15], &[1]].concat()), Err(MARKS)),
        ("marks on a path past 127 things", &|p| { things(vec![t(2); 200])(p); marks(&[1])(p) }, Err(LISTED)),
    ]);

    // entry `n` of class `k`: its commitment distinct per `n`
    let e = |k: usize, n: u8| [vec![n], vec![7u8; entry_len(k).unwrap() - 1]].concat();
    let split = |author, entries: &[Vec<u8>]| {
        let p = Paths::Split(Split { author, entries: entries.to_vec() });
        move |h: &mut Header| h.path = p.clone()
    };
    const LENGTH: Error = Malformed("path entry of no padded length");
    const COUNT: Error = Malformed("split path entries other than one per thing written");
    let two = |h: Header| {
        let mut x = h.clone();
        x.aspects.push(AspectEntry { tid: t(4), ..h.aspects[0].clone() });
        split(Some(t(2)), &[e(0, 0), e(64, 1)])(&mut x);
        x
    };
    table(&two(sample_header()), &received, &[
        ("one entry", &split(None, &[e(0, 0)]), Err(Malformed("split path of fewer than two things"))),
        ("an entry too many", &split(None, &[e(0, 0), e(0, 1), e(0, 2)]), Err(COUNT)),
        ("an entry of no class's length", &split(None, &[e(0, 0), e(0, 1)[1..].to_vec()]), Err(LENGTH)),
        ("two entries of one key", &split(None, &[e(0, 3), e(16, 3)]), Err(Malformed("path entries committing to one key"))),
        ("its author as purge author", &split(Some(t(1)), &[e(0, 0), e(0, 1)]), Err(Malformed("split path naming its author as purge author"))),
        ("on a role commit", &|h| *h = Header { path: h.path.clone(), ..two(role("roles.0")) }, Err(ONE_THING)),
    ]);
}

// spec/commits.md §4 Path entries, spec/crypto.md §4: an entry opening to anything but a padded
// canonical list, or to a path breaking its rules, leaves its thing's path bad, at any reader.
#[test]
fn path_entries() {
    let k = [3u8; 32];
    // a commit of its own each: its blind drawn anew
    let entry = |pt: &[u8]| [&key_commitment(&k)[..], &osis_crypto::seal_path_entry(&k, &osis_crypto::aead::draw(&mut rng()), pt).unwrap()].concat();
    let good = Split::seal(&k, &osis_crypto::aead::draw(&mut rng()), &[t(2)], 0).unwrap();
    assert_eq!(Split::open(&k, &good), Some(Some((vec![t(2)], 0))));
    assert_eq!(Split::open(&[4; 32], &good), None, "no key of this entry");
    let pt = osis_crypto::open_path_entry(&k, &good[COMMITMENT_LEN..]).unwrap();
    assert_eq!(entry(&pt), good);
    let mut dirty = pt.clone();
    *dirty.last_mut().unwrap() = 1;
    let wide = [&pt[..], &vec![0; entry_len(5).unwrap() - good.len()]].concat();
    let not_listed = [&[0x81, 1][..], &vec![0; pt.len() - 2]].concat();
    for (name, pt) in [("padding not zeros", dirty), ("padded to a larger class", wide), ("no list of things", not_listed), ("no canonical item", vec![0xff; pt.len()])] {
        assert_eq!(Split::open(&k, &entry(&pt)), Some(None), "{name}");
    }
    // the things listed for t(3), the purge author t(2), the author t(1)
    for (name, listed, purge_author, known) in [
        ("through the purge author", vec![t(9), t(2)], t(2), Some((2, vec![t(9), t(2)]))),
        ("the thing itself its purge author, not listed", vec![t(9)], t(3), Some((2, vec![t(9), t(3)]))),
        ("its author the purge author", vec![t(9)], t(1), Some((0, vec![t(9)]))),
        ("a thing twice", vec![t(9), t(9), t(2)], t(2), None),
        ("the author", vec![t(1), t(2)], t(2), None),
        ("the thing, not last", vec![t(3), t(2)], t(2), None),
        ("without the purge author", vec![t(9)], t(2), None),
    ] {
        let want = known.map_or(ThingPath::Bad, |(purge, things)| ThingPath::Known(Path { purge, things, direct: 0 }));
        assert_eq!(crate::path::thing_path(Some((listed, 0)), &t(1), &purge_author, &t(3)), want, "{name}");
    }
}

/// A commit writing two things along paths of their own, sealed a section each under `[1; 32]`.
fn split_commit(purge: Vec<PurgeItem>) -> CommitBlob {
    let mut b = content(2);
    purging(&mut b, purge);
    b.split = Some(SplitWrite { author: Some(t(2)), things: b.aspects.iter().map(|a| (a.tid, ((vec![t(2)], 0), sec(9, &a.tid)))).collect() });
    b.build(&key(), &dedup, &mut MemoryBlobs::default(), &mut rng()).unwrap().commit
}

fn secret() -> Secret32 {
    Secret32::from_bytes([1; 32])
}

#[test]
fn opened_blobs() {
    const ORDER: Error = Malformed("parts not sorted and distinct");
    const ARITY: Error = Malformed("commit blob arity");
    let judge = |c: &CommitBlob| CommitBlob::decode(&c.encode()).map(drop);
    table(&one_commit().0, &judge, &[
        ("a part twice", &|c| c.parts.push(c.parts[0].clone()), Err(ORDER)),
        ("a delta that is no array", &|c| c.parts[0].delta = vec![3], Err(Malformed("part delta"))),
        ("a path key", &|c| { c.keys.insert(0, [1; 32]); }, Err(Malformed("a path key beside a path in the clear"))),
    ]);
    table(&split_commit(vec![]), &judge, &[
        ("no part", &|c| c.parts.clear(), Ok(())),
        ("a part without its thing's key", &|c| { c.keys.remove(&0); }, Err(Malformed("a part without its thing's path"))),
        ("a key of no entry", &|c| { c.keys.insert(2, [1; 32]); }, Err(Malformed("a path key out of range"))),
        ("a key its entry does not commit to", &|c| { c.keys.insert(0, [1; 32]); }, Err(Malformed("a path key its entry does not commit to"))),
    ]);
    let Value::List(items) = osis_base::decode(&split_commit(vec![]).encode(), &osis_base::Limits::DEFAULT).unwrap() else { unreachable!() };
    let judge = |c: &Vec<Value>| CommitBlob::decode(&encode(&list(c))).map(drop);
    table(&items, &judge, &[
        ("two items", &|c| c.truncate(2), Err(ARITY)),
        ("five", &|c| c.push(list(&[])), Err(ARITY)),
        ("a short signature", &|c| c[1] = bytes(63), Err(Error::Crypto(osis_crypto::Error::Malformed("signature length")))),
        ("an empty path key list", &|c| { c[2] = list(&[]); c[3] = list(&[]) }, Err(Malformed("commit blob not canonical"))),
        ("path keys out of order", &|c| if let Value::List(k) = &mut c[3] { k.swap(0, 1) }, Err(Malformed("path keys not ascending by index"))),
        ("a path key twice", &|c| if let Value::List(k) = &mut c[3] { k[1] = k[0].clone() }, Err(Malformed("path keys not ascending by index"))),
    ]);
}

#[test]
fn envelopes_and_sections() {
    let c = split_commit(vec![]);
    let env = seal_commit(&c, &c.header, |ai| ai, |ai, _| Some((secret(), Some(KeyId([*ai as u8; 32])))), &[], &mut rng()).unwrap();
    const UNDER: Error = Malformed("a section under no key its commit gives it");
    const AIS: Error = Malformed("section aspects not ascending and distinct");
    let judge = |e: &Envelope| Envelope::decode(&e.encode()).map(drop);
    table(&env, &judge, &[
        ("sections out of order", &|e| e.sections.swap(0, 1), Err(Malformed("sections not sorted by first aspect"))),
        ("an aspect in two sections", &|e| e.sections[0].ais = vec![0, 1], Err(Malformed("an aspect in two sections"))),
        ("a section's aspects out of order", &|e| e.sections[1].ais = vec![2, 1], Err(AIS)),
        ("a section's aspect twice", &|e| e.sections[1].ais = vec![1, 1], Err(AIS)),
        ("a section under the blob key beside another", &|e| e.sections[0].under = None, Err(UNDER)),
        ("one alone", &|e| { e.sections.truncate(1); e.sections[0].under = None }, Ok(())),
        ("a role commit's under a read key", &|e| { e.sections.truncate(1); e.header = role("roles.0") }, Err(UNDER)),
        ("a role commit's under the blob key", &|e| { e.sections.truncate(1); e.sections[0].under = None; e.header = role("roles.0") }, Ok(())),
        ("a section of no part", &|e| e.sections[0].ais.clear(), Ok(())),
        ("the same beside a path in the clear", &|e| { e.sections[0].ais.clear(); e.header = sample_header() }, Err(AIS)),
    ]);
    // a blob's deltas end at one time, its prefix's (spec/wire.md §5): the split commit's two things
    let judge = |(h, ais, end): &(Header, Vec<usize>, Option<u64>)| blob_end(h, ais).map(|e| assert_eq!(e, *end));
    let relay = relay_end(c.header.ts.wall_ms().0);
    table(&(c.header.clone(), vec![0, 1], None), &judge, &[
        ("both ending then", &|(h, _, end)| { h.aspects.iter_mut().for_each(|a| a.expires = Some(9)); *end = Some(9) }, Ok(())),
        ("one ending sooner", &|(h, _, _)| (h.aspects[0].expires, h.aspects[1].expires) = (Some(9), Some(10)), Err(APART)),
        ("one ending", &|(h, _, _)| h.aspects[1].expires = Some(9), Err(APART)),
        ("the one that ends, alone", &|(h, ais, end)| { h.aspects[1].expires = Some(9); (*ais, *end) = (vec![1], Some(9)) }, Ok(())),
        ("no delta", &|(h, ais, _)| { h.aspects.iter_mut().for_each(|a| a.expires = Some(9)); ais.clear() }, Ok(())),
        ("a relay-only commit's", &|(h, _, end)| { h.ephemeral = Some(EphClass::Relay); *end = Some(relay) }, Ok(())),
    ]);
    // a section's plaintext `[[Part*], [PathKey*]]`, or `[Part*]` beside a path in the clear
    let open = |h: &Header, pt: &Value| {
        let (nonce, _, ciphertext) = osis_crypto::seal_section(&secret(), &h.id(), &encode(pt), &mut rng()).unwrap();
        Section { ais: vec![0], under: None, nonce, ciphertext }.open(&h.id(), h.is_split(), &secret()).map(drop)
    };
    let part = |ai: i64| list(&[Value::Int(ai), list(&[])]);
    let path_key = |i: i64| list(&[Value::Int(i), bytes(32)]);
    table(&vec![list(&[part(0)]), list(&[path_key(0), path_key(1)])], &|v| open(&c.header, &list(v)), &[
        ("no key list", &|v| v.truncate(1), Err(Malformed("section contents arity"))),
        ("keys out of order", &|v| v[1] = list(&[path_key(1), path_key(0)]), Err(Malformed("path keys not ascending by index"))),
        ("a key of three items", &|v| v[1] = list(&[list(&[Value::Int(0), bytes(32), bytes(32)])]), Err(Malformed("path key arity"))),
        ("a short key", &|v| v[1] = list(&[list(&[Value::Int(0), bytes(31)])]), Err(Malformed("expected a byte string of its length"))),
    ]);
    const UNLISTED: Error = Malformed("section parts disagree with its aspect list");
    table(&vec![part(0)], &|v| open(&sample_header(), &list(v)), &[
        ("a part not listed", &|v| v.push(part(1)), Err(UNLISTED)),
        ("a listed part missing", &|v| v.clear(), Err(UNLISTED)),
        ("a part twice", &|v| v.push(part(0)), Err(Malformed("parts not sorted and distinct"))),
        ("a part of three items", &|v| v[0] = list(&[Value::Int(0), list(&[]), list(&[])]), Err(Malformed("part arity"))),
    ]);
}

// spec/wire.md §4 `Contents`: a section carries the path keys of its parts' things and no other, or,
// of no part, of destroyed things and at least one; else it gives nothing and is kept as it came.
// Whose keys they are is read once the aspect list is resolved: before, its parts stand.
#[test]
fn a_sections_path_keys() {
    let gone = split_commit(vec![]).header.aspects[1].tid;
    let c = split_commit(vec![PurgeItem::Aspect { tid: gone, ak: ak("created.0") }]);
    let keys = |is: &[usize]| is.iter().map(|i| (*i, c.keys[i])).collect::<BTreeMap<_, _>>();
    let open = |h: &Header, parts: &[Part], keys: &BTreeMap<usize, [u8; 32]>| {
        let section = Section::seal(&h.id(), parts, Some(keys), None, &secret(), &mut rng()).unwrap();
        let o = Envelope { header: h.clone(), sigs: c.sigs.clone(), sections: vec![section] }.open(|_| Some(secret())).unwrap();
        assert_eq!(matches!(o.seals[0], SectionSeal::Verbatim(_)), o.commit.keys.is_empty());
        (o.commit.parts.len(), o.commit.keys.into_keys().collect::<Vec<_>>())
    };
    let mut linked = c.header.clone();
    linked.links.aspects = Some(link());
    linked.aspects = vec![];
    for (name, h, parts, ks, want) in [
        ("its part's", &c.header, &c.parts[..1], keys(&[0]), (1, vec![0])),
        ("another's too", &c.header, &c.parts[..1], keys(&[0, 1]), (0, vec![])),
        ("none", &c.header, &c.parts[..1], keys(&[]), (0, vec![])),
        ("one its entry does not commit to", &c.header, &c.parts[..1], BTreeMap::from([(0, [1; 32])]), (0, vec![])),
        ("of no entry", &c.header, &c.parts[..1], BTreeMap::from([(2, [1; 32])]), (0, vec![])),
        ("no part, a destroyed thing's", &c.header, &[], keys(&[1]), (0, vec![1])),
        ("no part, another thing's", &c.header, &[], keys(&[0]), (0, vec![])),
        ("no part and no key", &c.header, &[], keys(&[]), (0, vec![])),
        ("not resolved", &linked, &c.parts[..1], keys(&[0, 1]), (1, vec![0, 1])),
    ] {
        assert_eq!(open(h, parts, &ks), want, "{name}");
    }
}

/// The sample author's own writes, from counter 1.
fn writer() -> Writer {
    let h = sample_header();
    Writer::new(h.ts, SESSION.own_source(h.author, CommitId([0; 32])), 1)
}

/// A delta writing `v`, its counters below `hi`.
fn written(v: &Value, hi: u64) -> Vec<u8> {
    let h = sample_header();
    let fragment = create(&mut writer(), &AnyView, v).unwrap();
    encode_delta(&Delta { nonce: [5; 16], fragment }, &writer_ctx(SESSION, Kind::Content, h.ts, h.author, 1, hi), None).unwrap()
}

// spec/commits.md §4: a delta is judged by its header entry and its bytes, whole (`verify_part`) and
// streamed (`stream_part`) alike.
#[test]
fn deltas() {
    const UNCHUNKED: Error = Malformed("an unchunked value above CHUNK_THRESHOLD");
    const REMOVAL: Error = Malformed("keyed map removal outside a role-class aspect");
    let judge = |(h, p): &(Header, Part)| {
        let whole = verify_part(h, &h.id(), p, &sec(0xd0, &t(3)), &mut Interner::new(), None).map(drop);
        assert_eq!(stream_part(h, &h.id(), p, &sec(0xd0, &t(3)), &mut Interner::new(), None, &mut |_| Ok(())).map(drop), whole);
        whole
    };
    let delta = |name: &'static str, delta: Vec<u8>, hi: u64| {
        move |(h, p): &mut (Header, Part)| {
            let a = &mut h.aspects[0];
            (a.ak, a.hi, a.hash) = (ak(name), hi, delta_hash(&sec(0xd0, &t(3)), &delta));
            p.delta = delta.clone();
        }
    };
    let h = sample_header();
    let removal = |keyed| {
        let w = writer().keyed_removals(keyed);
        let dot = osis_crdt::Dot::new(SESSION.own_source(t(9), CommitId([0; 32])), 4);
        let fragment = osis_crdt::reset_entries(&w, &[(dot, Value::Weak(t(5)))]);
        encode_delta(&Delta { nonce: [5; 16], fragment }, &writer_ctx(SESSION, Kind::Content, h.ts, h.author, 1, 2), None).unwrap()
    };
    let long = |n: usize| written(&Value::Str("x".repeat(n)), 2);
    let hello = written(&Value::Str("hello".into()), 2);
    let (c, _) = one_commit();
    table(&(c.header.clone(), c.parts[0].clone()), &judge, &[
        ("another delta's hash", &|(h, _)| h.aspects[0].hash = [0; 32], Err(Error::DeltaHash { ai: 0 })),
        ("a part of no aspect", &|(_, p)| p.ai = 1, Err(Malformed("part index out of range"))),
        ("a write past its range", &delta("app:set.0", written(&Value::Set([Value::Int(1), Value::Int(2)].into()), 3), 2), Err(Error::Delta(osis_crdt::Error::Malformed("own dot above the counter range")))),
        ("a keyed removal", &delta("x:map.0", removal(true), 2), Err(REMOVAL)),
        ("a keyless one", &delta("x:map.0", removal(false), 2), Ok(())),
        ("a keyed one in a role aspect", &delta("roles.0", removal(true), 2), Ok(())),
        ("a keyed one in a thing's keys", &delta("keys.0", removal(true), 2), Err(Malformed("a part on a thing's keys that does more than add"))),
        ("a string where the core type takes one", &delta("name.0", hello.clone(), 2), Ok(())),
        ("a string where it takes none", &delta("settings^.0", hello, 2), Err(Malformed("a value the core type does not take"))),
        ("a value at the chunk threshold", &delta("app:title.0", long(CHUNK_THRESHOLD - 5), 2), Ok(())),
        ("one above it", &delta("app:title.0", long(CHUNK_THRESHOLD - 4), 2), Err(UNCHUNKED)),
        ("the same, ephemeral", &|x| { delta("app:title.0", long(CHUNK_THRESHOLD), 2)(x); x.0.ephemeral = Some(EphClass::Plain) }, Err(UNCHUNKED)),
    ]);
    // a role aspect chunks no value: a large one stands
    use osis_schema::core_types::{HistoryBox, Secrets};
    let entry = HistoryBox { nonce: [1; 16], roles: Default::default(), boxed: vec![7; CHUNK_THRESHOLD] };
    let secrets = Secrets { history: [(KeyId([7; 32]), entry)].into(), ..Default::default() };
    let f = create(&mut writer(), &osis_schema::core_schema().view("secrets.0").unwrap(), &osis_schema::Codec::to_value(&secrets)).unwrap();
    assert!(f.holds_unchunked());
    assert_eq!(crate::verify::check_fragment("secrets.0", &f), Ok(()));
}

// spec/wire.md §4: an end names its actor once, whatever its bit says
#[test]
fn an_end_twice_with_two_bits() {
    let mut h = role("roles.0");
    (says(&mut h).ends, says(&mut h).retains) = (vec![t(7).into(), t(8).into()], vec![t(8).into()]);
    use osis_schema::Codec;
    let (seven, eight) = (osis_base::encode(&Actor::from(t(7)).to_value()), osis_base::encode(&Actor::from(t(8)).to_value()));
    let mut b = h.encode();
    let at = b.windows(eight.len()).position(|w| w == eight.as_slice()).unwrap();
    b[at..at + eight.len()].copy_from_slice(&seven);
    assert_eq!(Header::decode(&b).map(|_| ()), Err(Malformed("an end twice")));
}
