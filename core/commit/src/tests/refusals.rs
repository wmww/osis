//! Every rule that refuses a peer's commit (spec/wire.md §4, spec/commits.md §2, §3, §4): tables of
//! one change to a valid header, blob, section or delta, each with the exact outcome,
//! so a row shows its own rule and no earlier one. `Ok` rows stand at a rule's edge. Chunk trees:
//! tree.rs.

use crate::Error::{self, Cbor, Invalid, Malformed, UnknownVersion};
use crate::tests::build::{content, key, rng};
use crate::tests::verify::{dedup, one_commit, sec};
use crate::tests::{SESSION, header_value, sample_header, t, ts};
use crate::*;
use osis_base::DecodeError::Shape;
use osis_base::format::CHUNK_THRESHOLD;
use osis_base::{Ak, CommitId, KeyId, Link, Tid, Value, encode};
use osis_crdt::{AnyView, Delta, Interner, Writer, create, encode_delta};
use osis_crypto::{Secret32, delta_hash};
use osis_schema::PurgeBy;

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
    let mut h = Header { kind: Kind::Role, form: Form::Commit, ..sample_header() };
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
    AspectEntry { ak: ak("purge.0"), purge_by: retention::ROLE_PURGE_BY, expires: None, replaces: None, original_floor: 0, ..sample_header().aspects[0].clone() }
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
const DESTROYS: Error = Invalid("a destruction that is no role commit of its own, or another purge request on one");
const ARITY: Error = Malformed("a thing's aspects arity");
const UNSORTED: Error = Malformed("list items not sorted and distinct");

const ONE_THING: Error = Malformed("a role commit of other than one thing");
const LIST: Error = Invalid("a list outside a role commit");
const ITSELF: Error = Invalid("a role commit of an actor on itself that is no record, succession or destruction");
const SUCCESSION: Error = Invalid("a succession beside another part, or of another actor");
const VOUCH: Error = Invalid("a vouch beside another part, or with no list or nothing it is against");
const RELAY: Error = Invalid("relay-only commit not a snapshot, or with an expiry or an undo");
const UNPLACED: Error = Invalid("purge item on a thing without its purge.0");
const UNPURGED: Error = Invalid("purge request naming role parts or purge.0");
const NO_ITEM: Error = Invalid("purge.0 on a thing without a purge item");
const SNAPSHOT: Error = Invalid("a snapshot of an aspect never compacted");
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
        ("purging a role aspect", &|h| { h.purge = vec![item(3, "roles.0")]; h.aspects.insert(0, request()) }, Err(UNPURGED)),
        ("purging a purge.0", &|h| { h.purge = vec![item(3, "purge.0")]; h.aspects.insert(0, request()) }, Err(UNPURGED)),
        ("purging a value", &|h| { h.purge = vec![item(3, "a.0")]; h.aspects.insert(0, request()) }, Ok(())),
        ("a purge.0 with no request", &|h| h.aspects.insert(0, request()), Err(NO_ITEM)),
        ("one on a thing no item names", &|h| { h.purge = vec![item(3, "a.0")]; h.aspects.insert(0, request()); h.aspects.push(AspectEntry { tid: t(4), ..request() }) }, Err(NO_ITEM)),
        ("destroying a thing", &|h| { h.purge = vec![item(3, "created.0")]; h.aspects.insert(0, request()) }, Err(DESTROYS)),
        ("purging without a purge.0", &|h| h.purge = vec![item(3, "a.0")], Err(UNPLACED)),
        ("with one on another thing alone", &|h| { h.purge = vec![item(4, "a.0")]; h.aspects.insert(0, request()) }, Err(UNPLACED)),
        ("two deltas ending apart", &|h| h.aspects.push(AspectEntry { ak: ak("app:title.10"), expires: Some(FOREVER), ..h.aspects[0].clone() }), Ok(())),
        ("the second expired as written", &|h| h.aspects.push(AspectEntry { ak: ak("app:title.10"), expires: Some(wall), ..h.aspects[0].clone() }), Err(Invalid("expires not after the commit's ts"))),
        ("purging a record by commit", &|h| h.purge = vec![PurgeItem::Commit { tid: t(3), ak: ak("created.0"), ts: ts(1), src: osis_crdt::Source::commit(CommitId([7; 32])) }], Err(DESTROYS)),
        ("a list", &|h| h.list = Some([].into()), Err(LIST)),
        ("an own cover", &|h| h.own_cover = true, Err(OWN_COVER)),
    ]);
}

#[test]
fn other_kinds_of_header() {
    table(&role("roles.0"), &received, &[
        ("session form", &|h| h.form = SESSION, Err(FORM)),
        ("a content aspect", &|h| h.aspects[0].ak = ak("app:title.0"), Err(CLASS)),
        ("a record", &|h| h.aspects[0].ak = ak("created.0"), Ok(())),
        ("expiring", &|h| h.aspects[0].expires = Some(FOREVER), Err(Invalid("expires on a role commit"))),
        ("purging", &|h| h.purge = vec![PurgeItem::Aspect { tid: t(3), ak: ak("app:title.0") }], Err(DESTROYS)),
        ("another purge-by than the fixed one", &|h| h.aspects[0].purge_by = PurgeBy::Writer, Err(FIXED)),
        ("purged on replace", &|h| h.aspects[0].purge_on_replace = true, Err(REPLACE)),
        ("revokes saying retain", &|h| says(h).retains = vec![Tid::PUBLIC, t(7)], Ok(())),
        ("one twice", &|h| says(h).retains = vec![t(7); 2], Err(UNSORTED)),
        ("out of order", &|h| says(h).retains = vec![t(7), Tid::PUBLIC], Err(UNSORTED)),
        ("a lowering's list", &|h| h.list = Some([].into()), Ok(())),
        ("superseded keys with no keys.0", &|h| says(h).supersedes = vec![KeyId([1; 32])], Err(Invalid("superseded keys without a new one"))),
        ("a commit twice in its basis", &|h| says(h).basis = vec![CommitId([1; 32]); 2], Err(UNSORTED)),
        ("a commit beside its basis twice", &|h| says(h).beside = vec![CommitId([1; 32]); 2], Err(UNSORTED)),
        ("a commit in its basis and beside it", &|h| (says(h).basis, says(h).beside) = (vec![CommitId([1; 32])], vec![CommitId([1; 32])]), Err(Malformed("a role head's lists not sorted and distinct"))),
        ("speaking against a commit twice", &|h| says(h).against = vec![CommitId([1; 32]); 2], Err(UNSORTED)),
        ("against one of its basis", &|h| (says(h).basis, says(h).against) = (vec![CommitId([1; 32])], vec![CommitId([1; 32])]), Ok(())),
        ("on its author", &|h| h.aspects[0].tid = t(1), Err(ITSELF)),
        ("its author's record", &|h| (h.aspects[0].tid, h.aspects[0].ak) = (t(1), ak("created.0")), Ok(())),
        ("its basis out of order", &|h| says(h).basis = vec![CommitId([2; 32]), CommitId([1; 32])], Err(UNSORTED)),
        ("two things", &|h| h.aspects.push(AspectEntry { tid: t(4), ..h.aspects[0].clone() }), Err(ONE_THING)),
        ("no basis at all", &|h| h.role = None, Err(ARITY)),
    ]);
    // a destruction is a role commit of its own (spec/history.md §11)
    let mut destruction = role("roles.0");
    let item = |n, a: &str| PurgeItem::Aspect { tid: t(n), ak: ak(a) };
    (destruction.aspects[0].ak, destruction.aspects[0].purge_by, destruction.purge) = (ak("purge.0"), retention::ROLE_PURGE_BY, vec![item(3, "created.0")]);
    table(&destruction, &received, &[
        ("alone", &|_| {}, Ok(())),
        ("with no item", &|h| h.purge.clear(), Err(CLASS)),
        ("another item beside", &|h| h.purge.insert(0, item(3, "a.0")), Err(DESTROYS)),
        ("another item", &|h| h.purge = vec![item(3, "a.0")], Err(DESTROYS)),
        ("a grant beside", &|h| h.aspects.push(role("roles.0").aspects[0].clone()), Err(DESTROYS)),
        ("of another thing", &|h| h.purge = vec![item(4, "created.0")], Err(DESTROYS)),
        ("by commit", &|h| h.purge = vec![PurgeItem::Commit { tid: t(3), ak: ak("created.0"), ts: ts(1), src: osis_crdt::Source::commit(CommitId([7; 32])) }], Err(DESTROYS)),
    ]);
    let mut succession = role("succession.0");
    succession.aspects[0].tid = t(1);
    table(&succession, &received, &[
        ("of another", &|h| h.aspects[0].tid = t(3), Err(SUCCESSION)),
        ("a record beside", &|h| h.aspects.insert(0, AspectEntry { ak: ak("created.0"), ..h.aspects[0].clone() }), Err(SUCCESSION)),
    ]);
    let mut vouch = role("vouches.0");
    (vouch.list, says(&mut vouch).against) = (Some([].into()), vec![CommitId([1; 32])]);
    table(&vouch, &received, &[
        ("without a list", &|h| h.list = None, Err(VOUCH)),
        ("against nothing", &|h| says(h).against.clear(), Err(VOUCH)),
        ("a grant beside", &|h| h.aspects.insert(0, role("roles.0").aspects[0].clone()), Err(VOUCH)),
    ]);
    table(&role("keys.0"), &received, &[
        ("superseding", &|h| says(h).supersedes = vec![KeyId([1; 32]), KeyId([2; 32])], Ok(())),
        ("saying retain with no roles.0", &|h| says(h).retains = vec![t(7)], Err(Invalid("a revoke said to retain without a grant write"))),
        ("a key superseded twice", &|h| says(h).supersedes = vec![KeyId([1; 32]); 2], Err(UNSORTED)),
        ("ephemeral", &|h| h.ephemeral = Some(EphClass::Plain), Err(Invalid("ephemeral commit neither a content commit nor a snapshot"))),
    ]);
    table(&snapshot(), &received, &[
        ("a first counter", &|h| h.aspects[0].lo = 1, Err(NO_COUNTERS)),
        ("a last counter", &|h| h.aspects[0].hi = 1, Err(NO_COUNTERS)),
        ("session form", &|h| h.form = SESSION, Err(FORM)),
        ("a record", &|h| h.aspects[0].ak = ak("created.0"), Err(RECORD)),
        ("what carries requests", &|h| h.aspects[0].ak = ak("purge.0"), Err(SNAPSHOT)),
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
    const KEYS: Error = Malformed("signing keys none, or not sorted and distinct");
    const LOSSY: Error = Malformed("not canonical");
    const FIELDS: Error = Malformed("header arity");
    const LIST: Error = Malformed("commit list");
    let (me, int) = (Value::bytes(t(1).as_bytes()), Value::Int);
    let Value::List(fields) = header_value(&sample_header()) else { unreachable!() };
    let set = |i: usize, v: Value| move |h: &mut Vec<Value>| h[i] = v.clone();
    table(&fields, &|f| read(f), &[
        ("version 0", &set(0, int(0)), Err(LOSSY)),
        ("version 2", &set(0, int(2)), Err(UnknownVersion(2))),
        ("a short author", &set(1, bytes(14)), Err(SIZE)),
        ("no key", &set(2, list(&[])), Err(KEYS)),
        ("two keys", &set(2, list(&[Value::Bytes(vec![1; 32]), Value::Bytes(vec![2; 32])])), Ok(())),
        ("out of order", &set(2, list(&[Value::Bytes(vec![2; 32]), Value::Bytes(vec![1; 32])])), Err(KEYS)),
        ("a key twice", &set(2, list(&[bytes(32), bytes(32)])), Err(KEYS)),
        ("a short key", &set(2, list(&[bytes(31)])), Err(SIZE)),
        ("kind 3", &set(3, int(3)), Err(Malformed("kind"))),
        ("dot form 1 alone", &set(5, int(1)), Err(Malformed("dot form"))),
        ("dot form 2", &set(5, list(&[int(2), bytes(16)])), Err(Malformed("dot form"))),
        ("a short session nonce", &set(5, list(&[int(1), bytes(15)])), Err(SIZE)),
        ("a short inner author", &set(11, list(&[bytes(31)])), Err(SIZE)),
        ("ephemeral marker 2", &set(10, list(&[int(2)])), Err(Malformed("ephemeral marker"))),
        ("a list of another shape", &set(9, list(&[int(5)])), Err(Cbor(Shape))),
        ("a list of no set", &set(9, list(&[Value::Map([(int(0), list(&[]))].into())])), Err(Cbor(Shape))),
        ("a list under field 1", &set(9, list(&[Value::Map([(int(1), Value::Set(Default::default()))].into())])), Err(LIST)),
        ("a list of two fields", &set(9, list(&[Value::Map([(int(0), Value::Set(Default::default())), (int(1), int(0))].into())])), Err(LIST)),
        ("flags 0", &|h| h.push(int(0)), Err(LOSSY)),
        ("a reserved flag", &|h| h.push(int(2)), Err(LOSSY)),
        ("a field past the flags", &|h| h.extend([int(1), int(1)]), Err(FIELDS)),
        ("a field missing", &|h| drop(h.pop()), Err(FIELDS)),
    ]);
    // the one thing `[tid, ak, lo, hi, by, expires, hash, replaces]`
    let Value::List(things) = &fields[6] else { unreachable!() };
    let Value::List(parts) = &things[0] else { unreachable!() };
    let id = bytes(32);
    let judge = |g: &Vec<Value>| {
        let mut f = fields.clone();
        f[6] = list(&[list(g)]);
        read(&f)
    };
    table(parts, &judge, &[
        ("no aspect", &|g| g.truncate(1), Err(ARITY)),
        ("an aspect cut short", &|g| g.truncate(7), Err(ARITY)),
        ("purge-by 0", &set(4, int(0)), Err(Malformed("purge-by class"))),
        ("purge-by 4", &set(4, int(4)), Err(Malformed("purge-by class"))),
        ("two expiries", &set(5, list(&[int(1), int(2)])), Err(Malformed("aspect expires arity"))),
        ("a short delta hash", &set(6, bytes(31)), Err(Cbor(Shape))),
        ("a replaced fire's floor 0", &set(7, list(&[id.clone(), int(0)])), Err(Malformed("aspect replaces floor 0"))),
        ("a third item in it", &set(7, list(&[id.clone(), int(1), int(1)])), Err(Malformed("aspect replaces arity"))),
    ]);
    // a linked list is read without the header's re-encode: its things ascend, with nothing after
    let things = |tids: [u8; 2]| encode(&list(&tids.map(|n| list(&[&[Value::bytes(t(n).as_bytes())], &parts[1..]].concat()))));
    let linked = |b: &[u8]| sample_header().read_list(ListField::Aspects, b);
    linked(&things([3, 4])).unwrap();
    for tids in [[4, 3], [3, 3]] {
        assert_eq!(linked(&things(tids)), Err(Malformed("things not sorted and distinct")));
    }
    assert_eq!(linked(&[things([3, 4]), vec![0]].concat()), Err(Cbor(osis_base::DecodeError::Trailing)));
    let mut b = encode(&Value::Map([(int(0), Value::Set([bytes(32), Value::Bytes(vec![8; 32])].into()))].into()));
    assert_eq!(list_ids(&b).unwrap().len(), 2);
    let at = b.len() - 68;
    b[at..].rotate_left(34);
    assert_eq!(list_ids(&b), Err(Malformed("list items not sorted and distinct")));
    // a purge item by commit names a session or a commit; items have two to four fields
    let purge = |p: &[Value]| {
        let mut f = fields.clone();
        f[7] = list(&[list(p)]);
        read(&f)
    };
    let base = [me, Value::Str("a.0".into()), int(1 << 20)];
    for n in [osis_crdt::SESSION_LEN, 32] {
        purge(&[&base[..], &[bytes(n)]].concat()).unwrap();
    }
    assert_eq!(purge(&[&base[..], &[bytes(31)]].concat()), Err(Malformed("purge source")));
    assert_eq!(purge(&base[..1]), Err(Malformed("purge item arity")));
}

fn secret() -> Secret32 {
    Secret32::from_bytes([1; 32])
}

#[test]
fn opened_blobs() {
    const ORDER: Error = Malformed("parts not sorted and distinct");
    const ARITY: Error = Malformed("commit blob arity");
    const INNER_AUTHOR: Error = Malformed("another inner author than the header's");
    let judge = |c: &CommitBlob| CommitBlob::decode(&c.encode()).map(drop);
    table(&one_commit(), &judge, &[
        ("a part twice", &|c| c.parts.push(c.parts[0].clone()), Err(ORDER)),
        ("a delta that is no array", &|c| c.parts[0].delta = vec![3], Err(Malformed("part delta"))),
        ("no part", &|c| c.parts.clear(), Ok(())),
        ("an inner author the header does not hold", &|c| c.sigs.inner_author = Some([1][..].into()), Err(INNER_AUTHOR)),
        ("a header's inner author missing", &|c| c.header.inner_author = Some([1; 32]), Err(INNER_AUTHOR)),
        ("its inner author", &|c| (c.header.inner_author, c.sigs.inner_author) = (Some(osis_base::hash::hash(&[1])), Some([1][..].into())), Ok(())),
    ]);
    let Value::List(items) = osis_base::decode(&one_commit().encode(), &osis_base::Limits::DEFAULT).unwrap() else { unreachable!() };
    let judge = |c: &Vec<Value>| CommitBlob::decode(&encode(&list(c))).map(drop);
    const COUNT: Error = Malformed("signatures other than one per key");
    table(&items, &judge, &[
        ("three items", &|c| c.truncate(3), Err(ARITY)),
        ("five", &|c| c.push(list(&[])), Err(ARITY)),
        ("a short signature", &|c| c[1] = list(&[bytes(63)]), Err(Error::Crypto(osis_crypto::Error::Malformed("signature length")))),
        ("no signature", &|c| c[1] = list(&[]), Err(COUNT)),
        ("one too many", &|c| if let Value::List(s) = &mut c[1] { s.push(s[0].clone()) }, Err(COUNT)),
    ]);
}

#[test]
fn envelopes_and_sections() {
    let c = content(2).build(&key(), &[], &dedup, &mut MemoryBlobs::default(), &mut rng()).unwrap().commit;
    let env = seal_commit(&c, |ai| ai, |ai, _| Some((secret(), Some(KeyId([*ai as u8; 32])))), &[], &mut rng()).unwrap();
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
        ("a section of no part", &|e| e.sections[0].ais.clear(), Err(AIS)),
    ]);
    // a blob's deltas end at one time, its prefix's (spec/wire.md §5)
    let judge = |(h, ais, end): &(Header, Vec<usize>, Option<u64>)| blob_end(h, ais).map(|e| assert_eq!(e, *end));
    let relay = relay_end(c.header.ts.wall_ms().0);
    table(&(c.header.clone(), vec![0, 1], None), &judge, &[
        ("both ending then", &|(h, _, end)| { h.aspects.iter_mut().for_each(|a| a.expires = Some(9)); *end = Some(9) }, Ok(())),
        ("one ending sooner", &|(h, _, _)| (h.aspects[0].expires, h.aspects[1].expires) = (Some(9), Some(10)), Err(APART)),
        ("one ending", &|(h, _, _)| h.aspects[1].expires = Some(9), Err(APART)),
        ("the one that ends, alone", &|(h, ais, end)| { h.aspects[1].expires = Some(9); (*ais, *end) = (vec![1], Some(9)) }, Ok(())),
        ("a purge request beside another", &|(h, _, _)| h.aspects[1].ak = ak("purge.0"), Err(Invalid("a blob of a purge request and other deltas"))),
        ("the request alone", &|(h, ais, _)| { h.aspects[1].ak = ak("purge.0"); *ais = vec![1] }, Ok(())),
        ("the other alone", &|(h, ais, _)| { h.aspects[1].ak = ak("purge.0"); *ais = vec![0] }, Ok(())),
        ("no delta", &|(h, ais, _)| { h.aspects.iter_mut().for_each(|a| a.expires = Some(9)); ais.clear() }, Ok(())),
        ("a relay-only commit's", &|(h, _, end)| { h.ephemeral = Some(EphClass::Relay); *end = Some(relay) }, Ok(())),
    ]);
    // a section's plaintext `[Part*]`
    let open = |h: &Header, pt: &Value| {
        let (nonce, _, ciphertext) = osis_crypto::seal_section(&secret(), &h.id(), &encode(pt), &mut rng()).unwrap();
        Section { ais: vec![0], under: None, nonce, ciphertext }.open(&h.id(), &secret()).map(drop)
    };
    let part = |ai: i64| list(&[Value::Int(ai), list(&[])]);
    const UNLISTED: Error = Malformed("section parts disagree with its aspect list");
    table(&vec![part(0)], &|v| open(&sample_header(), &list(v)), &[
        ("a part not listed", &|v| v.push(part(1)), Err(UNLISTED)),
        ("a listed part missing", &|v| v.clear(), Err(UNLISTED)),
        ("a part twice", &|v| v.push(part(0)), Err(Malformed("parts not sorted and distinct"))),
        ("a part of three items", &|v| v[0] = list(&[Value::Int(0), list(&[]), list(&[])]), Err(Malformed("part arity"))),
    ]);
}

/// The sample author's own writes, from counter 1.
fn writer() -> Writer {
    let h = sample_header();
    Writer::new(h.ts, SESSION.own_source(h.author(), CommitId([0; 32])), 1)
}

/// A delta writing `v`, its counters below `hi`.
fn written(v: &Value, hi: u64) -> Vec<u8> {
    let h = sample_header();
    let fragment = create(&mut writer(), &AnyView, v).unwrap();
    encode_delta(&Delta { nonce: [5; 16], fragment }, &writer_ctx(SESSION, Kind::Content, h.ts, h.author(), 1, hi), None).unwrap()
}

// spec/commits.md §4: a delta is judged by its header entry and its bytes, whole (`verify_part`) and
// streamed (`stream_part`) alike.
#[test]
fn deltas() {
    const UNCHUNKED: Error = Malformed("an unchunked value above CHUNK_THRESHOLD");
    const REMOVAL: Error = Malformed("keyed map removal outside a role aspect");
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
        encode_delta(&Delta { nonce: [5; 16], fragment }, &writer_ctx(SESSION, Kind::Content, h.ts, h.author(), 1, 2), None).unwrap()
    };
    let long = |n: usize| written(&Value::Str("x".repeat(n)), 2);
    let hello = written(&Value::Str("hello".into()), 2);
    let c = one_commit();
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
    use osis_schema::core_types::{HistoryEntry, Secrets};
    let entry = HistoryEntry { nonce: [1; 16], roles: Default::default(), sealed: vec![7; CHUNK_THRESHOLD] };
    let secrets = Secrets { history: [(KeyId([7; 32]), entry)].into(), ..Default::default() };
    let f = create(&mut writer(), &osis_schema::core_schema().view("secrets.0").unwrap(), &osis_schema::Codec::to_value(&secrets)).unwrap();
    assert!(f.holds_unchunked());
    assert_eq!(crate::verify::check_fragment("secrets.0", &f), Ok(()));
}
