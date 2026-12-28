#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
// (until every test is on actors)
#![allow(dead_code)]
//! What the histories are played with: a test schema with one aspect per encoding, nodes that met, and
//! commits built by hand.

use osis_base::{Ak, Role, Tid, Time, Value};
use osis_commit::Kind;
use osis_engine::peer::{Package, Peer};
use osis_schema::core_types as ct;
use osis_schema::{Aspect, StaticSchema};

pub mod ear;
pub mod forge;
pub mod world;

pub const T0: Time = Time(1_700_000_000_000);

pub static TEST: StaticSchema = StaticSchema::new(
    "test.osis",
    r#"
revision 1;
type item = struct { name 0: string, n 1: int };
type shape = enum { dot 0, circle 1 (int) };
type book = struct { entries 0: map<string, string>, note 1: string };
aspect t:reg.0: string;
aspect t:count.0: counter<int>;
aspect t:hi.0: max<int>;
aspect t:lo.0: min<int>;
aspect t:rec.0: item;
aspect t:shape.0: shape;
aspect t:tags.0: set<string>;
aspect t:refs.0: set<ref>;
aspect t:map.0: map<string, item>;
aspect t:big.0: map<string, string>;
purge_by(writer) aspect t:gone.0: string;
purge_by(writer) aspect t:gone2.0: string;
purge_by(writer) aspect t:gonemap.0: map<string, string>;
expires(1h) aspect t:brief.0: string;
purge_by(writer) aspect t:kept.0: string;
purge_by(writer) aspect t:keptset.0: set<string>;
purge_by(writer) aspect t:keptmap.0: map<string, string>;
aspect t:list.0: list<string>;
ephemeral aspect t:log+.0: list<string>;
ephemeral aspect t:emap+.0: map<string, string>;
aspect t:listtext.0: list<text>;
aspect t:text.0: text;
aspect t:blob.0: blob;
aspect t:book.0: book;
aspect t:docs.0: map<string, text>;
"#,
);

pub const REG: Aspect<Value> = Aspect::new("t:reg.0", &TEST);
pub const TAGS: Aspect<Value> = Aspect::new("t:tags.0", &TEST);
pub const MAP: Aspect<Value> = Aspect::new("t:map.0", &TEST);
pub const BIG: Aspect<Value> = Aspect::new("t:big.0", &TEST);
pub const TEXT: Aspect<Value> = Aspect::new("t:text.0", &TEST);
pub const LIST: Aspect<Value> = Aspect::new("t:list.0", &TEST);
pub const LOG: Aspect<Value> = Aspect::new("t:log+.0", &TEST);

pub fn ak(s: &str) -> Ak {
    Ak::new(s).unwrap()
}

pub fn s(x: &str) -> Value {
    Value::Str(x.into())
}

pub fn item(name: &str, n: i64) -> Value {
    Value::Map([(Value::Int(0), s(name)), (Value::Int(1), Value::Int(n))].into_iter().collect())
}

pub fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// Every plaintext an attacker holding the device recovers (`Engine::forensic`).
pub fn plaintexts(p: &mut Peer) -> Vec<Vec<u8>> {
    p.engine.forensic(&p.backend).unwrap().into_iter().map(|r| r.plain).collect()
}

pub fn grant(role: Role) -> ct::Grant {
    ct::Grant { role, may_grant: false, floor: None }
}

/// A store of few units to a leaf of its key tree, and small pages: what is shredded elsewhere then seldom takes
/// a copy left unshredded with it, and the search for erased bytes (`plaintexts`) finds it.
pub fn small_leaves() -> osis_store::StoreConfig {
    osis_store::StoreConfig { arity: 4, page_max: 512, ..Default::default() }
}

/// `n` nodes at `T0`, each holding what it is granted by of the others: their node roots' role commits.
pub struct Nodes {
    pub peers: Vec<Peer>,
}

impl Nodes {
    pub fn new(n: usize, seed: u64) -> Nodes {
        Nodes::with(n, seed, Default::default())
    }

    pub fn with(n: usize, seed: u64, cfg: osis_store::StoreConfig) -> Nodes {
        let mut out = Nodes { peers: (0..n as u64).map(|i| Peer::with(seed * 1_000 + i, T0, cfg).unwrap()).collect() };
        out.meet();
        out
    }

    /// Gives every node the role commits on the others' own things.
    pub fn meet(&mut self) {
        let shown: Vec<Vec<Package>> = self.peers.iter_mut().map(shown).collect();
        for (i, p) in self.peers.iter_mut().enumerate() {
            for pack in shown.iter().enumerate().filter(|(j, _)| *j != i).flat_map(|(_, x)| x) {
                p.receive(pack).unwrap();
            }
        }
    }

    pub fn advance(&mut self, ms: u64) {
        self.peers.iter().for_each(|p| p.clock.advance(ms));
    }

    /// Copies of every node as it stands.
    pub fn copy(&mut self) -> Nodes {
        osis_base::copying::copying(|| Nodes { peers: self.peers.iter_mut().map(|p| p.copy().unwrap()).collect() })
    }
}

/// Opens `p` again and holds it to what it was (`Engine::standing`): a restart is no event.
pub fn reopened(p: &mut Peer, seed: u64) {
    let was = p.engine.standing().unwrap();
    p.reopen_alone(seed).unwrap();
    let is = p.engine.standing().unwrap();
    let mut out = String::new();
    for (kind, was) in &was {
        let is = &is[kind];
        for k in was.keys().chain(is.keys()).collect::<std::collections::BTreeSet<_>>().into_iter().filter(|k| was.get(*k) != is.get(*k)) {
            out += &format!("{kind} {k}:\n  before {:?}\n  opened {:?}\n", was.get(k), is.get(k));
        }
    }
    assert!(out.is_empty(), "opened again, it differs:\n{out}");
    p.fetch_discarded().unwrap();
}

/// The role commits on node `p`'s own thing: what another grants it by.
pub fn shown(p: &mut Peer) -> Vec<Package> {
    let n = p.engine.tid();
    on(p, &n)
}

/// The role commits `p` holds on `t`, oldest first.
pub fn on(p: &mut Peer, t: &Tid) -> Vec<Package> {
    let mut ids: Vec<_> = p.engine.commit_ids().into_iter().filter_map(|c| p.engine.header(&c).map(|h| (h.ts, c, h))).filter(|(_, _, h)| h.kind == Kind::Role && h.aspects.iter().any(|a| a.tid == *t)).map(|x| (x.0, x.1)).collect();
    ids.sort();
    ids.iter().map(|(_, c)| p.engine.package(c).unwrap().unwrap()).collect()
}

/// What part `ai` of `b` reads as, where it has no page of its own.
pub fn read(b: &osis_commit::CommitBlob, ai: usize) -> Option<Value> {
    read_paged(b, ai, &Default::default())
}

/// The pages of commits, by blob.
#[derive(Clone, Default)]
pub struct Pages(pub std::collections::BTreeMap<osis_base::BlobId, Vec<u8>>);

impl osis_crdt::PageSource for Pages {
    fn get(&mut self, l: &osis_base::Link) -> Result<Vec<u8>, osis_crdt::PageError> {
        let b = self.0.get(&l.blob).ok_or(osis_crdt::PageError::Missing)?;
        osis_blob::open(b, &osis_crypto::Secret32::from_bytes(l.key)).map(|x| x.1.to_vec()).map_err(|_| osis_crdt::PageError::Corrupt)
    }
}

pub fn read_paged(b: &osis_commit::CommitBlob, ai: usize, pages: &Pages) -> Option<Value> {
    let mut interner = osis_crdt::Interner::new();
    osis_commit::read_part_whole(&b.header, &b.id(), ai, osis_crdt::Checked::verified(&b.part(ai)?.delta), &mut interner, Some(&mut pages.clone())).ok()?.fragment().read()
}

/// What the content snapshot `pack` holds in its one part.
pub fn snapshot_in(pack: &Package) -> osis_crdt::Snapshot {
    let b = osis_commit::CommitBlob::decode(&pack.bytes).unwrap();
    let mut interner = osis_crdt::Interner::new();
    match osis_commit::read_part_whole(&b.header, &b.id(), b.parts[0].ai, osis_crdt::Checked::verified(&b.parts[0].delta), &mut interner, None).unwrap() {
        osis_commit::Decoded::Snapshot(x) => x,
        osis_commit::Decoded::Delta(_) => panic!("no snapshot"),
    }
}

/// A content snapshot of `(t, a)` by node `p` at `ts` holding `snap`: hand-built, unchecked.
pub fn forge_snapshot(p: &mut Peer, t: Tid, a: &Ak, ts: osis_base::Ts, snap: &osis_crdt::Snapshot) -> Vec<u8> {
    use osis_commit::{Form, writer_ctx};
    let author = p.engine.tid();
    let bytes = osis_crdt::encode_snapshot(snap, &writer_ctx(Form::Commit, Kind::Snapshot, ts, author, 0, 0), None).unwrap();
    let mut aw = osis_commit::AspectWrite::new(t, a.clone(), 0, 0, bytes);
    aw.purge_by = osis_commit::retention::SNAPSHOT_PURGE_BY;
    let mut cb = osis_commit::CommitBuilder::new(Kind::Snapshot, ts, Form::Commit);
    cb.aspects.push(aw);
    sign(p, cb).encode()
}

/// `cb` signed by node `p`, past every writer rule.
pub fn sign(p: &mut Peer, cb: osis_commit::CommitBuilder) -> osis_commit::CommitBlob {
    let records: std::collections::BTreeMap<Tid, osis_base::CreationRecord> = cb.aspects.iter().map(|a| a.tid).map(|t| (t, p.engine.get_typed(&t, &ct::CREATED).unwrap().unwrap())).collect();
    let dedup = |t: &Tid| records.get(t).map(|r| osis_crypto::dedup_secret(r.nonce()));
    cb.build(&p.engine.identity().acting_keys().unwrap(), &[], &dedup, &mut osis_commit::MemoryBlobs::default(), &mut osis_crypto::SeededRng::from_u64(0)).unwrap().commit
}

/// The session form of `p`'s engine: what its own commits write under.
pub fn session_of(p: &Peer) -> osis_commit::Form {
    p.engine.own_session_form()
}
