//! The model's close worlds (roles-model `paths-close`, `src/paths/close.rs`): un-makings,
//! destructions and expiries of groups that hold roles, read by the walk and by the model.
//! spec/permissions.md §1.5 Close, spec/validity.md §1, spec/history.md §11 Destruction.

use super::diff;
use crate::common::{seeded, sharded};
use roles_model::paths::{self as m, View};

/// Close worlds `start..start + n` (disputes in one world in ten); the failures, at most three.
pub fn run(start: u64, n: u64) -> Vec<String> {
    let mut fails = vec![];
    for i in start..start + n {
        let cw = m::close_world(i);
        if let Some(d) = diff(&cw.w, &View::all(&cw.w), i % 10 == 0) {
            fails.push(format!("close world {i}: {d}\n{:?}", cw.w.commits));
            if fails.len() >= 3 {
                return fails;
            }
        }
    }
    fails
}

// spec/permissions.md §1.5 Close: the walk reads the close worlds as the model does.
#[test]
fn paths_close_agree() {
    let f = run(0, 300);
    assert!(f.is_empty(), "{}", f.join("\n"));
}

// spec/permissions.md §1.5 Close: as above, a sample (a property).
#[test]
#[ignore = "property"]
fn paths_close_agree_large() {
    let f: Vec<String> = sharded(30_000, 0xc105_e0a1, |n, seed| run(seeded(seed) % (1 << 40), n)).concat();
    assert!(f.is_empty(), "{}", f.join("\n"));
}

