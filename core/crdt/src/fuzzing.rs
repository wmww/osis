//! Fixed inputs of the `seq_follow` fuzz target (core/test/fuzz/fuzz_targets/seq_follow.rs), shared with
//! its seeds (osis-vectors `corpus.rs`), and under `--cfg fuzzing` the `seq_ops` target's script
//! replay. Not part of the API.

use crate::{DeltaBuilder, CounterRange, DeltaCtx, DeltaKind, Encoding, Fragment, Interner, Op, PathOp, SESSION_NONCE_LEN, Session, Snapshot, Source, View, Writer, decode_snapshot, encode_snapshot};
use osis_base::{Tid, Ts, Value};
use std::borrow::Cow;

/// A text position's view.
pub struct TextView;

impl View for TextView {
    fn encoding(&self) -> Option<Encoding> {
        Some(Encoding::Text)
    }
    fn project<'a>(&self, v: &'a Value) -> Option<Cow<'a, Value>> {
        Some(Cow::Borrowed(v))
    }
    fn field(&self, _: u64) -> Option<TextView> {
        None
    }
    fn field_default(&self, _: u64) -> Option<Value> {
        None
    }
    fn case(&self, _: u64) -> Option<TextView> {
        None
    }
    fn element(&self) -> Option<TextView> {
        None
    }
    fn key(&self) -> Option<TextView> {
        None
    }
}

/// Session source of writer `n`: tid and nonce all `n` bytes.
fn session(n: u8) -> Source {
    Source::session(Session { node: Tid::from_bytes([n; 15]), nonce: [n; SESSION_NONCE_LEN] })
}

/// The context frame `frame` of an input decodes under: writer `source % 4` at a rising time,
/// with counters of its own (a writer never reuses a dot, spec/crdt.md §2.3).
pub fn seq_follow_cx(source: u8, frame: u64) -> DeltaCtx {
    let ts = Ts::from_u64((1_700_000_000_000 + frame) << 16).unwrap_or_default();
    let lo = 1 + frame * (1 << 16);
    DeltaCtx { ts, own: session(source % 4 + 1), range: CounterRange { lo, hi: lo + (1 << 16) }, kind: DeltaKind::Writer }
}

/// The snapshot context of `seq_follow_state` and of the target's whole-pass check.
pub fn seq_follow_snap_cx() -> DeltaCtx {
    DeltaCtx { ts: Ts::from_u64(1_800_000_000_000 << 16).unwrap_or_default(), own: session(9), range: CounterRange::EMPTY, kind: DeltaKind::Snapshot }
}

/// A text of a few hundred records typed and deleted in runs by two writers, through a
/// snapshot, so its deleted stretches are range records.
pub fn seq_follow_state() -> Fragment {
    let srcs = [session(20), session(21)];
    let mut lo = [1u64; 2];
    let mut st = Fragment::default();
    let mut x = 7u64;
    for k in 0..40u64 {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let r = (x >> 33) as usize;
        let n = match st.read() {
            Some(Value::Str(s)) => s.chars().count(),
            _ => 0,
        };
        let op = if k % 3 == 2 && n > 10 { Op::Delete { at: r % (n - 8), len: 1 + r % 8 } } else { Op::Insert { at: r % (n + 1), items: vec![Value::Str("lorem ipsum ".into())] } };
        let i = (k % 2) as usize;
        let ts = Ts::from_u64((1_600_000_000_000 + k) << 16).unwrap_or_default();
        let (Some(src), Some(l)) = (srcs.get(i), lo.get_mut(i)) else { continue };
        let mut b = DeltaBuilder::new(&st, Writer::new(ts, src.clone(), *l));
        if b.apply(&PathOp { path: vec![], op }, &TextView).is_err() {
            continue;
        }
        let Some((d, range)) = b.finish() else { continue };
        *l = range.hi;
        st.join(d);
    }
    let cx = seq_follow_snap_cx();
    let snap = Snapshot { absorbed: Default::default(), facts: Default::default(), nonce: [0; 16], fragment: st.clone(), frontiers: Default::default() };
    encode_snapshot(&snap, &cx, None).and_then(|b| decode_snapshot(&b, &cx, &mut Interner::new(), None)).map_or(st, |s| s.fragment)
}

/// The `seq_ops` target's script and replay (src/fuzz_seq.rs); built only for fuzzing.
#[cfg(fuzzing)]
pub use crate::fuzz_seq::{LocalOp, Script, Stats, Step, replay};

/// The whole-delta decoders the streaming check replaced, the `delta` target's oracle
/// (`codec::oracle`); built only for fuzzing.
#[cfg(fuzzing)]
pub use crate::codec::oracle::{decode_delta as decode_delta_whole, decode_snapshot as decode_snapshot_whole};
