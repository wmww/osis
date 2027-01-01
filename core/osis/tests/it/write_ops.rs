#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
//! The `Write` recorder: ranges, clashes.

use crate::common::*;
use osis::Value;

// notes/api.md Writing: a backward range moves nothing and says so
#[test]
fn a_backward_move_range_is_invalid() {
    let db = db(0);
    let k = ak("app:m.0");
    let mut w = db.write();
    let t = w.create_held().unwrap();
    #[allow(clippy::reversed_empty_ranges)]
    let back = 2..1;
    assert!(matches!(w.at(t, crate::common::of(&k)).move_range(back, 0), Err(osis::Error::Invalid(_))));
}

// notes/api.md Writing: what clashes is judged on what the ops ask, not on what they turn out to
// write, so the same calls clash whatever the state: a `set` of the value already there counts.
#[test]
fn a_clash_is_judged_on_what_is_asked() {
    let db = db(0);
    let t = db.commit_with(|w| {
        let t = w.create_held()?;
        w.at(t, untyped("app:a.0")).set(&Value::Int(0))?;
        Ok(t)
    })
    .unwrap();
    let (d, brief) = (untyped("app:d.0"), untyped("app:p+.0"));
    db.commit_set(t, d.clone(), &Value::Int(1)).unwrap();
    let mut w = db.write();
    w.at(t, d.clone()).set(&Value::Int(1)).unwrap();
    w.at(t, brief.clone()).set(&Value::Int(1)).unwrap();
    assert!(matches!(w.commit(), Err(osis::Error::Invalid(m)) if m.contains("app:d.0") && m.contains("app:p+.0")));
    assert_eq!(db.at(t, brief).get().unwrap(), None);
}
