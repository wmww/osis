//! What reads of a store depend on: its rows' change stamps (notes/local-store.md, Stamps).

use crate::store::kind;
use osis_base::memo::{Changes, StampKey, Stamps};

/// The store's change stamps (`osis_base::memo`): what a memo reading the store depends on.
/// A catalog row is stamped by its key (a scan by its prefix), a table's rows as the catalog row
/// owning the table (`Table`). A transaction stamps each row it writes, and again each it undoes
/// (a savepoint rolled back, an abort), so a memo that read a row written and then undone moves.
/// The rows are stamped in families, a stamp table each (by catalog kind; a local or peer record
/// row by its key's next byte as well): a memo's debug comparison runs again when a table it read changed
/// (`osis_base::memo`, Checks), so one table for the whole store would compare every memo reading
/// it at nearly every transaction.
pub(crate) struct Stamping {
    families: std::sync::Arc<[Stamps]>,
    /// Moved by every change of a row: counts them (`Store::row_changes`). Read by no memo.
    all: Stamps,
    /// What the open or suspended transaction wrote, in order: stamped again if it is undone.
    log: Vec<Logged>,
}

/// The same stamps; inside a world copy (`osis_base::copying`), each family the copy's.
impl Clone for Stamping {
    fn clone(&self) -> Stamping {
        let families = match osis_base::copying::in_copy() {
            true => self.families.iter().cloned().collect(),
            false => self.families.clone(),
        };
        Stamping { families, all: self.all.clone(), log: self.log.clone() }
    }
}

/// Stamp tables: one per catalog kind (kinds are below `KINDS`), then one per byte after the kind
/// of a local row's key, then of a peer record row's (`record.rs`: its LRU rows move at every use
/// of a record, and a removal moves what read an absent row of the same table, so they share no
/// table with the module rows sync judges by).
const KINDS: usize = 16;

/// The kinds stamped per their key's next byte, each with the first of its 256 tables.
fn split(k: u8) -> Option<usize> {
    match k {
        kind::LOCAL => Some(KINDS),
        kind::RECORD => Some(KINDS + 256),
        _ => None,
    }
}

impl Default for Stamping {
    fn default() -> Stamping {
        // each family named by its kind and key byte (`Effects` causes), made once per process
        static NAMES: std::sync::OnceLock<Vec<&'static str>> = std::sync::OnceLock::new();
        let names = NAMES.get_or_init(|| {
            let name = |i: usize| match i {
                i if i == usize::from(kind::BLOB) => "store: blobs".to_string(),
                i if i < KINDS => format!("store: catalog kind {i}"),
                i if i < KINDS + 256 => format!("store: local rows {:#04x}", i - KINDS),
                i => format!("store: record rows {:#04x}", i - KINDS - 256),
            };
            (0..KINDS + 512).map(|i| &*Box::leak(name(i).into_boxed_str())).collect()
        });
        Stamping { families: names.iter().map(|n| Stamps::named(n)).collect(), all: Stamps::named("store: catalog"), log: Vec::new() }
    }
}

/// The family of catalog key (or prefix) `key`: `None` for a prefix naming no single family (a
/// split kind alone, `split`).
fn family(key: &[u8]) -> Option<usize> {
    match key {
        [k, rest @ ..] => match split(*k) {
            Some(first) => rest.first().map(|b| first + usize::from(*b)),
            None => Some(usize::from(*k) % KINDS),
        },
        [] => None,
    }
}

/// The catalog row owning a table: its family and stamp key. A table's rows are stamped in its
/// owner's family as the owner's key bytes then the row's key (`row_key`), so a read of a row, or
/// of a range sharing a prefix, moves with the writes there alone; a read of the table whole (its
/// length, a rank, an open range) reads the owner, which every write of a row moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Owner(usize, StampKey);

impl Owner {
    /// The stamps of a table owned by catalog row `key`: in its family, apart from the row's own
    /// stamp, so a write of a table row moves no read of the catalog row (a table's handle).
    pub fn of(key: &[u8]) -> Owner {
        Owner(family(key).unwrap_or(0), Stamps::key(&(b"table", key)))
    }
    /// The stamp bytes of row `key` of the table.
    fn row_key(&self, key: &[u8]) -> Vec<u8> {
        [self.1.bytes().as_slice(), key].concat()
    }
}

/// A row written (`Stamping::log`).
#[derive(Clone)]
enum Logged {
    Row(Vec<u8>),
    TableRow(Owner, Vec<u8>),
}

impl Stamping {
    /// The same stamps, for a view: nothing written yet.
    pub fn of_view(&self) -> Stamping {
        Stamping { log: Vec::new(), ..self.clone() }
    }
    /// Counts the changes of the store's rows, each write and each undo.
    pub fn changes(&self) -> Changes {
        self.all.counter()
    }
    fn table(&self, f: usize) -> Option<&Stamps> {
        self.families.get(f)
    }
    pub fn read(&self, key: &[u8]) {
        if let Some(t) = family(key).and_then(|f| self.table(f)) {
            t.read(key);
        }
    }
    pub fn read_prefix(&self, p: &[u8]) {
        match family(p) {
            Some(f) => {
                if let Some(t) = self.table(f) {
                    t.read_prefix(p);
                }
            }
            // a split kind alone reads its 256 tables; the empty prefix, every table
            None => {
                let (from, n) = p.first().and_then(|k| split(*k)).map_or((0, self.families.len()), |f| (f, 256));
                self.families.iter().skip(from).take(n).for_each(|t| t.read_prefix(p))
            }
        }
    }
    pub fn stamp(&self, key: &[u8]) -> u64 {
        family(key).and_then(|f| self.table(f)).map_or(0, |t| t.stamp(key))
    }
    /// Row `key` of `o`'s table is read, or (`prefix`) every row starting with it.
    pub fn read_table_rows(&self, o: Owner, key: &[u8], prefix: bool) {
        if let Some(t) = self.table(o.0) {
            match prefix {
                true => t.read_prefix(&o.row_key(key)),
                false => t.read(&o.row_key(key)[..]),
            }
        }
    }
    pub fn read_owner(&self, o: Owner) {
        if let Some(t) = self.table(o.0) {
            t.read_key(o.1);
        }
    }
    fn stamp_row(&self, key: &[u8], present: bool) {
        if let Some(t) = family(key).and_then(|f| self.table(f)) {
            t.wrote_bytes(key, present);
        }
        self.all.moved();
    }
    fn stamp_owner(&self, o: Owner, present: bool) {
        if let Some(t) = self.table(o.0) {
            t.wrote_key(o.1, present);
        }
        self.all.moved();
    }
    pub fn row(&mut self, key: &[u8], present: bool) {
        self.stamp_row(key, present);
        self.log.push(Logged::Row(key.to_vec()));
    }
    /// Row `key` of `o`'s table was written: moves what read it, a prefix of it or the table whole.
    pub fn table_row(&mut self, o: Owner, key: &[u8], present: bool) {
        self.stamp_table_row(o, key, present);
        self.log.push(Logged::TableRow(o, key.to_vec()));
    }
    fn stamp_table_row(&self, o: Owner, key: &[u8], present: bool) {
        if let Some(t) = self.table(o.0) {
            t.wrote_bytes(&o.row_key(key), present);
        }
        self.stamp_owner(o, true);
    }
    /// How much is logged, to undo back to (`undo_to`).
    pub fn logged(&self) -> usize {
        self.log.len()
    }
    /// What is logged is committed.
    pub fn keep(&mut self) {
        self.log.clear();
    }
    /// Stamps again what was written after the first `len` of the log, and forgets it. Each is
    /// stamped as removed, whether the undo leaves it there or not: a removal moves the key and
    /// keeps no stamp of its own for it (a row there reads as one never written), so a row created and
    /// undone leaves no stamp behind.
    pub fn undo_to(&mut self, len: usize) {
        let undone = self.log.split_off(len.min(self.log.len()));
        for l in undone {
            match l {
                Logged::Row(k) => self.stamp_row(&k, false),
                Logged::TableRow(o, k) => {
                    self.stamp_table_row(o, &k, false);
                    self.stamp_owner(o, false);
                }
            }
        }
    }
}

/// A transaction's hold on `Stamping`: undone on drop unless done (committed, or suspended with
/// its log kept in the store for the transaction that resumes it).
pub(crate) struct StampTxn<'a> {
    pub s: &'a mut Stamping,
    pub done: bool,
}

impl Drop for StampTxn<'_> {
    fn drop(&mut self) {
        if !self.done {
            self.s.undo_to(0);
        }
    }
}
