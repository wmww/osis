//! Retention and aspect order (spec/history.md §2, §9; spec/wire.md §4).

use crate::tests::{t, ts};
use crate::*;
use crate::header::aspect_order;
use osis_base::Tid;
use osis_schema::{PurgeBy};

// spec/history.md §2: fixed tables, write defaults (untyped: admin, no expiry), `nobody`
// refused, snapshot purge-by.
#[test]
fn purge_by_rules() {
    use osis_schema::AspectDefaults;
    use retention::*;
    assert_eq!(fixed_purge_by("secrets.0"), Some(ROLE_PURGE_BY));
    assert_eq!(fixed_purge_by("created.0"), None);
    assert_eq!(fixed_purge_by("retention^.0"), None);
    assert_eq!(fixed_purge_by("app:x.0"), None);
    assert_eq!(write_purge_by("app:x.0", None, None).unwrap(), PurgeBy::default());
    assert_eq!(PurgeBy::default(), PurgeBy::Admin);
    assert_eq!(write_expires("app:x.0", ts(10), None, None).unwrap(), None);
    let d = AspectDefaults { purge_by: PurgeBy::Writer, expires: Some(100) };
    assert_eq!(write_purge_by("app:x.0", Some(&d), None).unwrap(), d.purge_by);
    assert_eq!(write_expires("app:x.0", ts(10), Some(&d), None).unwrap(), Some(110));
    assert_eq!(write_expires("app:x.0", ts(10), Some(&d), Some(Some(50))).unwrap(), Some(50));
    assert_eq!(write_expires("app:x.0", ts(10), Some(&d), Some(None)).unwrap(), None);
    assert_eq!(write_expires("roles.0", ts(10), Some(&d), Some(Some(50))).unwrap(), None);
    assert!(write_purge_by("roles.0", None, Some(PurgeBy::Writer)).is_err());
    // past 2^63 - 1: refused, never clamped (spec/wire.md §1)
    assert!(write_expires("app:x.0", ts(10), Some(&AspectDefaults { expires: Some(u64::MAX - 5), ..d }), None).is_err());
    assert!(write_expires("app:x.0", ts(10), None, Some(Some(FOREVER + 1))).is_err());
    assert_eq!(write_purge_by("retention^.0", None, None).unwrap(), PurgeBy::default());
    // a snapshot is `writer`, its history the thing's setting; fixed retention keeps its own
    assert_eq!(snapshot_purge_by("app:x.0"), PurgeBy::Writer);
    assert_eq!(snapshot_purge_by("keys.0"), ROLE_PURGE_BY);
}

// spec/wire.md §4: aspects' sort key `[tid, ak]` orders as its canonical bytes do (the text
// head's width steps at 24, 256 and 65536 bytes)
#[test]
fn sort_orders_match_canonical_bytes() {
    use osis_base::cbor::{put_array, put_bytes, put_text};
    let mut aks = Vec::new();
    for len in [0, 1, 2, 22, 23, 24, 25, 254, 255, 256, 257, 65535, 65536, 65537] {
        for fill in *b"az" {
            let mut s = vec![fill; len];
            if let Some(last) = s.last_mut() {
                *last = b'm';
            }
            aks.push(String::from_utf8(s).unwrap());
        }
    }
    let items: Vec<(Tid, String, Vec<u8>)> = [t(0), t(1), t(0xff)]
        .into_iter()
        .flat_map(|tid| aks.iter().map(move |ak| (tid, ak.clone())))
        .map(|(tid, ak)| {
            let mut b = Vec::new();
            put_array(&mut b, 2);
            put_bytes(&mut b, tid.as_bytes());
            put_text(&mut b, &ak);
            (tid, ak, b)
        })
        .collect();
    for (ta, aa, ba) in &items {
        for (tb, ab, bb) in &items {
            assert_eq!(aspect_order(ta, aa).cmp(&aspect_order(tb, ab)), ba.cmp(bb), "{} {}", aa.len(), ab.len());
        }
    }
}
