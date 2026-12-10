//! Store views (notes/snapshot-reads-design.md, The store view): a view reads the store as its
//! commit left it, whatever commits after, on every backend.

use crate::common::*;
use osis_base::BlobId;
use osis_crypto::SeededRng;
use osis_store::{AspectUnit, Error, Shred};

/// What a view reads of the rows the test writes: an aspect unit, a local record, a memory row,
/// a table's rows and a blob.
type Read = (Option<AspectUnit>, Option<Vec<u8>>, Option<AspectUnit>, Vec<(Vec<u8>, Vec<u8>)>, Option<Vec<u8>>);

fn read_all(v: &osis_store::StoreView) -> Read {
    v.read(|t| {
        let table = t.table(&tid(1), &ak("big.0"), 0).unwrap();
        let rows = table.map(|tb| t.table_range(tb, b"", None, usize::MAX).unwrap()).unwrap_or_default();
        (t.get_aspect(&tid(1), &ak("name.0")).unwrap(), t.get_local(b"rec").unwrap(), t.get_aspect(&tid(1), &ak("x:e+.0")).unwrap(), rows, t.get_blob(&BlobId([7; 32])).unwrap())
    })
}

// A view keeps what its commit held while later transactions overwrite, delete and shred rows
// (the old rows and blobs gone from the backend, the root rotated), in both layers, and its
// writes fail without moving any stamp the store's readers follow. spec: none (a local store).
#[test]
fn a_view_reads_its_commit_whatever_commits_after() {
    for dev in devices("view") {
        let mut rng = SeededRng::from_u64(0);
        let mut s = create(&*dev, &mut rng);
        let unit = |b: &[u8]| AspectUnit { state: b.to_vec() };
        commit(&mut s, &mut rng, |t| {
            t.put_aspect(&tid(1), &ak("name.0"), &unit(b"one"), Shred::No).unwrap();
            t.put_local(b"rec", b"r1", Shred::No).unwrap();
            t.put_aspect(&tid(1), &ak("x:e+.0"), &unit(b"mem"), Shred::No).unwrap();
            let tb = t.create_table(&tid(1), &ak("big.0"), 0).unwrap();
            // enough rows for several pages and tree levels (`cfg`)
            for i in 0..200u32 {
                t.table_put(tb, &i.to_be_bytes(), vec![1; 40], Shred::No).unwrap();
            }
            t.put_blob(&BlobId([7; 32]), b"blob".to_vec()).unwrap();
        });
        let v = s.view().unwrap();
        let before = read_all(&v);
        assert_eq!(before.0, Some(unit(b"one")), "{}", dev.name());
        assert_eq!(before.3.len(), 200);
        commit(&mut s, &mut rng, |t| {
            t.put_aspect(&tid(1), &ak("name.0"), &unit(b"two"), Shred::Yes).unwrap();
            t.remove_local(b"rec", Shred::Yes).unwrap();
            t.remove_aspect(&tid(1), &ak("x:e+.0"), Shred::No).unwrap();
            t.drop_table(&tid(1), &ak("big.0"), 0).unwrap();
            t.delete_blob(&BlobId([7; 32]));
        });
        assert_eq!(read_all(&v), before, "{}: the view after a shredding commit", dev.name());
        let now = read_all(&s.view().unwrap());
        assert_eq!(now, (Some(unit(b"two")), None, None, Vec::new(), None), "{}: a new view", dev.name());
        // a write on the view fails and the store reads as before
        let w = v.read(|t| t.put_local(b"rec", b"x", Shred::No));
        assert!(matches!(w, Err(Error::Misuse(_))), "{}: {w:?}", dev.name());
        assert_eq!(read_all(&v), before);
        let mut t = s.transaction(&mut rng).unwrap();
        assert_eq!(t.get_local(b"rec").unwrap(), None);
    }
}
