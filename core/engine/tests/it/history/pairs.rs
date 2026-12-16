//! Every two features together: half the wrong rules found in osis were where two rules met.
//!
//! A feature is a few steps in two halves. A pair plays both first halves, then both second
//! halves, under `check`, in either order. Most features write the register; one that writes
//! elsewhere brings the other's writes there (`meet_at`). A pair here claims nothing of its own:
//! that every node shows the same and holds nothing purged or expired is the test.

use super::*;

/// A feature: its name and its two halves, the values it writes ending in `n`, so a feature
/// pairs with itself.
type Feature = (&'static str, fn(&str) -> [Vec<Step>; 2]);

const FEATURES: &[Feature] = &[
    ("expiry", |n| [vec![B.sets(&v("brief", n)).expiring(2 * HOUR)], vec![wait(3 * HOUR)]]),
    // an ended delta covers a lasting write; of the other two one lasts and is purged, one ends later
    ("deltas ending apart", |n| {
        let mixed = B.sets(&v("soon", n)).expiring(2 * HOUR).with(B.adds(&v("late", n)).expiring(9 * HOUR)).with(B.puts("k", &v("never", n)));
        [vec![C.sets(&v("under", n)), mixed], vec![A.purges(&v("never", n)), wait(3 * HOUR)]]
    }),
    ("purge", |n| [vec![B.sets(&v("purged", n))], vec![A.purges(&v("purged", n))]]),
    ("purge on replace", |n| [vec![B.sets(&v("secret", n)).purged_on_replace()], vec![C.sets(&v("public", n))]]),
    ("snapshot", |n| [vec![B.sets(&v("compacted", n)).with(B.adds(&v("tag", n)))], vec![C.snapshots()]]),
    ("undo", |n| [vec![C.sets(&v("right", n))], vec![B.sets(&v("mistake", n)), B.undoes(&v("mistake", n))]]),
    ("shorter history", |n| [vec![B.sets(&v("early", n)), C.sets(&v("later", n))], vec![wait(2 * HOUR), A.keeps(HOUR + n.len() as u64)]]),
    ("removed", |n| [vec![B.sets(&v("seen", n))], vec![apart(B), B.sets(&v("unseen", n)), A.removes(B), meet()]]),
    ("granted again", |n| [vec![B.sets(&v("before", n))], vec![A.removes(B), A.grants(B, Role::Write), B.sets(&v("back", n))]]),
    ("write in another's entry", |n| [vec![B.puts("k", &v("entry", n))], vec![C.counts("k", 6 + n.len() as i64)]]),
    ("paged", |n| [vec![A.stuffs(), B.puts("k", &v("inside", n))], vec![C.puts("k", &v("instead", n))]]),
    ("paged set", |n| [vec![A.stuffs(), B.adds(&v("member", n))], vec![C.drops(&v("member", n))]]),
    ("commit of two parts", |n| [vec![B.sets(&v("left", n)).with(B.puts("k", &v("other", n)))], vec![C.sets(&v("over", n))]]),
    ("permanent", |n| [vec![A.keeps(100_000 * DAY + n.len() as u64)], vec![B.sets(&v("lasting", n)), C.sets(&v("newest", n))]]),
    ("signal", |n| [vec![B.fires(&v("ping", n))], vec![C.fires(&v("pong", n))]]),
    ("destroyed", |n| [vec![A.mints(&v("note", n)), B.sets(&v("text", n)).on(&v("note", n))], vec![A.destroys(&v("note", n))]]),
    ("ephemeral", |n| [vec![B.shows(&v("away", n)).expiring(DAY), B.shows(&v("typing", n)).expiring(2 * DAY)], vec![C.shows(&v("gone", n))]]),
    ("false copy", |n| [vec![B.sets(&v("true", n))], vec![C.misquotes(&v("true", n), B.sets(&v("a forgery", n)))]]),
];

fn v(name: &str, n: &str) -> String {
    format!("{name}{n}")
}

/// Pairs a step of which is rightly refused, and how many steps.
const REFUSED: &[(&str, &str, usize)] = &[
    // the undo would write back what is purged on replace
    ("undo", "purge on replace", 1),
    // B writes after its removal
    ("removed", "undo", 2),
    ("removed", "removed", 1),
    ("removed", "permanent", 1),
    // the entry went with the put that made it (issues/put-over-an-expiring-entry.md)
    ("purge", "write in another's entry", 1),
    ("expiry", "write in another's entry", 1),
];

/// Pairs that fail, each with its issue: one that passes again is taken out.
const FAILING: &[(&str, &str, &str)] = &[
    ("shorter history", "purge on replace", "issues/purge-history-expiry.md"),
    ("snapshot", "destroyed", "issues/undo-beside-a-destroyed-thing.md"),
    ("commit of two parts", "destroyed", "issues/undo-beside-a-destroyed-thing.md"),
    ("paged", "destroyed", "issues/undo-beside-a-destroyed-thing.md"),
    ("paged set", "destroyed", "issues/undo-beside-a-destroyed-thing.md"),
];

/// The steps `steps` of feature `other`, writing where feature `name` (of values ending in `n`) does:
/// in its map entry, as fires of its signal, or on the thing it destroys.
fn meet_at(name: &str, n: &str, other: &str, steps: Vec<Step>) -> Vec<Step> {
    let write = |mut x: Step, to: fn(&str) -> Step| {
        let parts = match &mut x.what {
            What::Write(parts) if !parts.iter().any(|p| p.aspect == ITEMS) => parts.iter_mut().collect(),
            What::FalseCopy { part, .. } => vec![part],
            _ => vec![],
        };
        for p in parts.into_iter().filter(|p| p.aspect == REGISTER) {
            let What::Write(mut there) = to(p.name.as_deref().unwrap()).what else { unreachable!() };
            let there = there.remove(0);
            (p.aspect, p.op) = (there.aspect, there.op);
        }
        x
    };
    let there = |x: Step| match name {
        "write in another's entry" | "paged" => write(x, |v| A.puts("k", v)),
        "paged set" => write(x, |v| A.adds(v)),
        // undoing a fire writes nothing, and no snapshot carries one
        "signal" if !["undo", "false copy"].contains(&other) && x.on == THING => write(x, |v| A.fires(v)),
        "destroyed" if x.on == THING && matches!(x.what, What::Write(_) | What::FalseCopy { .. } | What::Keep(_) | What::Purge(_) | What::Snapshot) => x.on(&v("note", n)),
        _ => x,
    };
    steps.into_iter().map(there).collect()
}

/// Plays `name` with every feature: its halves first, and the other's between and after.
fn with_every(name: &str) {
    let f = FEATURES.iter().find(|x| x.0 == name).unwrap();
    let mut wrong = Vec::new();
    for g in FEATURES {
        let ([a, x], [b, y]) = ((f.1)("1"), (g.1)("22"));
        let refused = REFUSED.iter().find(|x| (x.0, x.1) == (f.0, g.0)).map_or(0, |x| x.2);
        let issue = FAILING.iter().find(|x| (x.0, x.1) == (f.0, g.0)).map(|x| x.2);
        let r = std::panic::catch_unwind(|| {
            let [a, x] = [a, x].map(|s| meet_at(g.0, "22", f.0, s));
            // what follows a destruction finds nothing to write on
            let [b, y] = [b, y].map(|s| if f.0 == "destroyed" { s } else { meet_at(f.0, "1", g.0, s) });
            let mut steps = [vec![A.keeps(DAY)], a, b, x, y].concat();
            if g.0 == "destroyed" && f.0 != "destroyed" {
                steps.retain(|s| !matches!(s.what, What::Mint(_)));
                steps.splice(0..0, [A.mints("note22"), A.keeps(DAY).on("note22")]);
            }
            let h = play_allowing(&steps);
            assert_eq!(h.refused.len(), refused, "refused: {:#?}", h.refused);
            check(&h, |_| {});
        });
        match (r, issue) {
            (Ok(()), None) | (Err(_), Some(_)) => {}
            (Ok(()), Some(issue)) => wrong.push(format!("{name} + {}: passes, so {issue} may be solved", g.0)),
            (Err(_), None) => wrong.push(format!("{name} + {}", g.0)),
        }
    }
    assert!(wrong.is_empty(), "see the panics above; {} pairs are wrong:\n{}", wrong.len(), wrong.join("\n"));
}

macro_rules! rows {
    ($($test:ident: $name:literal,)*) => {
        $(#[test]
        fn $test() {
            with_every($name);
        })*
    };
}

rows! {
    expiry: "expiry",
    deltas_ending_apart: "deltas ending apart",
    purge: "purge",
    purge_on_replace: "purge on replace",
    snapshot: "snapshot",
    undo: "undo",
    shorter_history: "shorter history",
    removed: "removed",
    granted_again: "granted again",
    write_in_anothers_entry: "write in another's entry",
    commit_of_two_parts: "commit of two parts",
    paged: "paged",
    paged_set: "paged set",
    permanent: "permanent",
    signal: "signal",
    destroyed: "destroyed",
    ephemeral: "ephemeral",
    false_copy: "false copy",
}
