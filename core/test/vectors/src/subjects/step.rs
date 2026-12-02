//! `step/`: steps (spec/wire.md §8, spec/sync-store.md §3). Generated.
//! Unit `0a`; secrets: write `0b`, admin `09`, sync `0d`; step keys are
//! inputs.

use super::{case, generated_header, s32};
use crate::file::{Record, VecFile};
use crate::hex;
use osis_base::Tid;
use osis_crypto::X25519Secret;
use osis_blob::{Step, StepKeys};

const SPEC: &str = "spec/wire.md §8";

fn step_fields(r: Record, s: &Step) -> Record {
    r.with("unit", hex(s.unit_tid.as_bytes()))
        .with("sync-pk", hex(&s.keys.sync.to_bytes()))
        .with("write-pk", hex(&s.keys.write.to_bytes()))
        .with("delete-pk", hex(&s.keys.delete.to_bytes()))
        .with("deposit-pk", hex(&s.keys.deposit.to_bytes()))
        .with("step-key", hex(&s.step_key))
        .with("step", hex(&s.to_bytes()))
        .with("step-id", hex(&s.id().0))
}

pub fn steps() -> VecFile {
    let (write, admin, sync) = (s32(0x0b), s32(0x09), s32(0x0d));
    let unit_tid = Tid::from_bytes([0x0a; osis_base::format::TID_LEN]);
    let keys = StepKeys::derive(&sync, &write, &admin);
    // a root (spec/wire.md §8)
    let sk = X25519Secret::from_secret(&s32(0x31)).public();
    let s0 = Step::root(unit_tid, keys, sk);
    let mut cases = vec![step_fields(
        case("root", SPEC)
            .with("sync-secret", hex(sync.expose()))
            .with("write-secret", hex(write.expose()))
            .with("admin-secret", hex(admin.expose())),
        &s0,
    )];

    // Child step: a rotation of every role (secrets 1b, 19, sync 1d).
    let (w1, a1, y1) = (s32(0x1b), s32(0x19), s32(0x1d));
    let keys1 = StepKeys::derive(&y1, &w1, &a1);
    let sk1 = X25519Secret::from_secret(&s32(0x41)).public();
    let s1 = Step::child(&s0, keys1, sk1);
    cases.push(step_fields(
        case("child step", SPEC)
            .with("parent-step-id", hex(&s0.id().0))
            .with("sync-secret", hex(y1.expose()))
            .with("write-secret", hex(w1.expose()))
            .with("admin-secret", hex(a1.expose())),
        &s1,
    ));
    VecFile { header: generated_header("step", SPEC), cases }
}
