//! Delta and snapshot decoders (spec/crdt.md §3, §8): never panic; a decoded fragment reads and
//! joins (twice: idempotent) without panicking, and decodes to itself from the bytes this
//! implementation writes for it. The first byte picks the form: 0 writer delta, 1 snapshot. Pages
//! are absent (a paged input fails with `Missing`).
#![no_main]

use libfuzzer_sys::fuzz_target;
use osis_base::{ActorId, Ts};
use osis_crdt::{CounterRange, DeltaCtx, DeltaKind, Fragment, Interner, MemoryPages, SESSION_NONCE_LEN, Session, Source, decode_delta, decode_snapshot, encode_delta, encode_snapshot};

fuzz_target!(|data: &[u8]| {
    let Some((&form, bytes)) = data.split_first() else { return };
    let ts = Ts::from_u64(1_700_000_000_000 << 16).unwrap_or_default();
    let (kind, own, range) = match form % 2 {
        0 => (DeltaKind::Writer, [1; 32], CounterRange { lo: 1, hi: 1000 }),
        _ => (DeltaKind::Snapshot, [9; 32], CounterRange::EMPTY),
    };
    let own = Source::session(Session { author: ActorId::from_bytes(own), nonce: [0; SESSION_NONCE_LEN] });
    let cx = DeltaCtx { ts, own, range, kind };
    // the fragment read, and the bytes this implementation writes for it
    let read = |bytes: &[u8], pages: &mut MemoryPages| {
        if kind == DeltaKind::Snapshot {
            let s = decode_snapshot(bytes, &cx, &mut Interner::new(), Some(pages)).ok()?;
            let again = encode_snapshot(&s, &cx, Some(pages));
            Some((s.fragment, again))
        } else {
            let d = decode_delta(bytes, &cx, &mut Interner::new(), Some(pages)).ok()?;
            let again = encode_delta(&d, &cx, Some(pages));
            Some((d.fragment, again))
        }
    };
    let mut pages = MemoryPages::new();
    if let Some((f, again)) = read(bytes, &mut pages) {
        let again = again.expect("a decoded delta encodes");
        assert_eq!(read(&again, &mut pages).map(|x| x.0).as_ref(), Some(&f), "its own encoding reads alike");
        let shown = f.read();
        let mut st = Fragment::default();
        st.join(f.clone());
        assert_eq!(st.read(), shown);
        st.join(f);
        assert_eq!(st.read(), shown);
    }
});
