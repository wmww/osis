//! Text sessions (`osis_kit::text_session`) follow their field, whoever writes it, and a keystroke never waits for a save.

use osis::{MemStore, Osis, Scope, Start, Store, Tid, Value};
use osis_kit::text_session::{SaveHook, TextSession, Told};
use osis_undo::Undo;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SCHEMA: &str = "revision 1;\naspect n:body.0: text;\naspect n:title.0: string;\n";
/// Long past any test: nothing commits by itself.
const NEVER: Duration = Duration::from_secs(3600);

fn setup() -> (Osis, Tid, osis::Aspect<Value>) {
    setup_with(SCHEMA)
}

/// A node with a thing that keeps the history of what is written on it a day: its commits stay commits of their own (no
/// snapshot stands for them, spec/sync-compaction.md §1 trigger), and undo has what it needs.
fn setup_with(schema: &str) -> (Osis, Tid, osis::Aspect<Value>) {
    let db = Osis::create(Store::Memory(MemStore::new()), Default::default()).unwrap();
    let schema = osis::Schema::parse("t.osis", schema).unwrap();
    let key = |k: &str| match schema.key(&osis::Ak::new(k).unwrap()) {
        Some(osis::AnyKey::Aspect(k)) => k,
        k => panic!("{k:?}"),
    };
    let mut w = db.write();
    let t = w.create(db.author(), None).unwrap();
    w.at(db.node_root(), osis::core::HOLDS).add(&osis::Strong(t)).unwrap();
    let day = osis::core::RetentionEntry { history: Some(osis::History::AfterReplaced(Duration::from_secs(86_400))), ..Default::default() };
    w.at(t, osis::core::RETENTION).set(&osis::core::RetentionSetting { default: Some(day), ..Default::default() }).unwrap();
    w.at(t, key("n:title.0")).set(&Value::Str("t".into())).unwrap();
    w.commit().unwrap();
    let k = key("n:body.0");
    (db, t, k)
}

fn recv<T>(rx: &Receiver<T>) -> T {
    rx.recv_timeout(Duration::from_secs(20)).expect("nothing came")
}

fn write(db: &Osis, t: Tid, k: &osis::Aspect<Value>, v: Option<&str>) {
    let mut w = db.write();
    match v {
        Some(v) => w.at(t, k.clone()).set(&Value::Str(v.into())).unwrap(),
        None => w.at(t, k.clone()).remove().unwrap(),
    }
    w.commit().unwrap();
}

/// A save's hook that stops the first one between its snapshot and its commit: `saving`
/// hears when it stopped, a send on `go` lets it go on.
fn stopped() -> (SaveHook, Receiver<()>, Sender<()>) {
    let (saving_tx, saving) = channel();
    let (go, go_rx) = channel::<()>();
    let first = Mutex::new(Some((saving_tx, go_rx)));
    let hook = Arc::new(move || {
        let stop = first.lock().unwrap().take();
        if let Some((tx, rx)) = stop {
            tx.send(()).unwrap();
            rx.recv().unwrap();
        }
    });
    (hook, saving, go)
}

/// A session on the field, and the texts it merged.
fn open_at(db: &Osis, t: Tid, k: &osis::Aspect<Value>, pause: Duration, hook: Option<SaveHook>) -> (TextSession, Receiver<String>) {
    let (tx, rx) = channel();
    let tell = move |t: Told<'_>| drop(tx.send(match t {
        Told::Merged(text, _) => text.to_string(),
        Told::Failed(e) => format!("failed: {e}"),
    }));
    (TextSession::open_with(db, &Undo::default(), t, k.clone(), osis::p![], tell, pause, hook).unwrap(), rx)
}

fn open(db: &Osis, t: Tid, k: &osis::Aspect<Value>) -> (TextSession, Receiver<String>) {
    open_at(db, t, k, NEVER, None)
}

fn field(db: &Osis, t: Tid, k: &osis::Aspect<Value>) -> Option<String> {
    match db.at(t, k.clone()).get().unwrap() {
        Some(Value::Str(s)) => Some(s),
        None => None,
        v => panic!("not text: {v:?}"),
    }
}

/// How many commits wrote the field.
fn commits(db: &Osis, t: Tid, k: &osis::Aspect<Value>) -> usize {
    db.history(&Scope::Aspects(vec![(t, k.name())]), Start::Newest, usize::MAX).unwrap().items.len()
}

// A session commits after a pause without typing, with no further call.
#[test]
fn text_session_commits_when_idle() {
    let (db, t, k) = setup();
    let (s, _) = open_at(&db, t, &k, Duration::from_millis(20), None);
    let (tx, rx) = channel();
    let key = k.clone();
    let _w = db.watch(move |w| drop(tx.send(w.read(|r| r.at(t, key.clone()).get()).unwrap())));
    assert_eq!(recv(&rx), None);
    s.edit("", "typed");
    assert_eq!(recv(&rx), Some(Value::Str("typed".into())));
}

// A `remove` of the field empties an open session and is reported as a merge.
#[test]
fn text_remove_empties_open_session() {
    let (db, t, k) = setup();
    let (s, merged) = open(&db, t, &k);
    s.edit("", "hello");
    s.commit().unwrap();
    write(&db, t, &k, None);
    db.settle().unwrap();
    assert_eq!(s.text(), "");
    assert_eq!(merged.try_iter().collect::<Vec<_>>(), [""]);
    s.edit("", "new");
    s.commit().unwrap();
    assert_eq!(field(&db, t, &k).as_deref(), Some("new"), "typing after the remove writes only itself");
}

// Two sessions on one field of one node: each one's typing reaches the other, both texts kept.
#[test]
fn text_two_sessions_keep_both_texts() {
    let (db, t, k) = setup();
    let ((a, _a), (b, _b)) = (open(&db, t, &k), open(&db, t, &k));
    a.edit("", "one");
    b.edit("", "two");
    a.commit().unwrap();
    // b merges a's commit, committing its own typing first; a then merges b's
    db.settle().unwrap();
    db.settle().unwrap();
    let f = field(&db, t, &k).unwrap();
    assert!(f.contains("one") && f.contains("two"), "{f}");
    assert_eq!(a.text(), f);
    assert_eq!(b.text(), f);
    assert!(!a.commit().unwrap());
    assert!(!b.commit().unwrap());
}

// spec/data-model.md §3 (standard named types): a field the schema types by a name standing for
// text, `markdown` or an alias of it, is text as core expands it: two sessions keep both texts.
#[test]
fn text_named_types_are_text() {
    for ty in ["markdown", "note"] {
        let (db, t, k) = setup_with(&format!("revision 1;\ntype note = markdown;\naspect n:body.0: {ty};\naspect n:title.0: string;\n"));
        let ((a, _a), (b, _b)) = (open(&db, t, &k), open(&db, t, &k));
        a.edit("", "one");
        b.edit("", "two");
        a.commit().unwrap();
        db.settle().unwrap();
        db.settle().unwrap();
        let f = field(&db, t, &k).unwrap();
        assert!(f.contains("one") && f.contains("two"), "{ty}: {f}");
    }
}

// A session's own commit is its echo: no merge reported, pending typing not committed by it.
#[test]
fn text_own_commit_reports_and_commits_nothing() {
    let (db, t, k) = setup();
    let (s, merged) = open(&db, t, &k);
    s.edit("", "a");
    s.commit().unwrap();
    s.edit("a", "ab");
    db.settle().unwrap();
    assert_eq!(commits(&db, t, &k), 1, "the commit, and no other");
    assert_eq!(merged.try_iter().count(), 0, "nothing merged");
    assert_eq!(s.text(), "ab");
    assert_eq!(field(&db, t, &k).as_deref(), Some("a"), "b still pending");
    s.commit().unwrap();
    db.settle().unwrap();
    assert_eq!(commits(&db, t, &k), 2);
    assert_eq!(merged.try_iter().count(), 0);
}

// An undo of the session's own commit shows in it while it stays open.
#[test]
fn text_undo_shows_in_open_session() {
    let (db, t, k) = setup();
    let (u, on) = (Undo::default(), osis::Scope::Thing(t));
    let (tx, merged) = channel();
    let tell = move |t: Told<'_>| if let Told::Merged(text, _) = t { drop(tx.send(text.to_string())) };
    let s = TextSession::open_with(&db, &u, t, k.clone(), osis::p![], tell, NEVER, None).unwrap();
    s.edit("", "hello");
    s.commit().unwrap();
    s.edit("hello", "hello world");
    s.commit().unwrap();
    u.undo(&db, &on).unwrap().unwrap();
    db.settle().unwrap();
    assert_eq!(s.text(), "hello");
    assert_eq!(merged.try_iter().collect::<Vec<_>>(), ["hello"]);
    u.redo(&db, &on).unwrap().unwrap();
    db.settle().unwrap();
    assert_eq!(s.text(), "hello world");
}

// A save in flight holds no lock a keystroke takes.
// The save stops between its snapshot and its commit until the keystroke has returned; the save
// writes its snapshot, the keystroke stays pending, and nothing is committed twice.
#[test]
fn text_keystroke_does_not_wait_for_a_save() {
    let (db, t, k) = setup();
    let (hook, saving, go) = stopped();
    let s = Arc::new(open_at(&db, t, &k, NEVER, Some(hook)).0);
    s.edit("", "a");
    let s2 = s.clone();
    let saver = std::thread::spawn(move || s2.commit().unwrap());
    recv(&saving);
    let (typed_tx, typed) = channel();
    let s3 = s.clone();
    let typist = std::thread::spawn(move || {
        s3.edit("a", "ab");
        typed_tx.send(s3.text()).unwrap();
    });
    assert_eq!(recv(&typed), "ab", "the keystroke returned while the save was stopped");
    go.send(()).unwrap();
    typist.join().unwrap();
    assert!(saver.join().unwrap());
    assert_eq!(field(&db, t, &k).as_deref(), Some("a"), "the save wrote its snapshot");
    db.settle().unwrap();
    assert_eq!(s.text(), "ab", "the echo merged nothing");
    s.commit().unwrap();
    assert_eq!(field(&db, t, &k).as_deref(), Some("ab"), "each edit applied once");
    db.settle().unwrap();
    assert_eq!(commits(&db, t, &k), 2);
}

// A merge whose save is in flight while the user types: the keystroke does not wait, the merge
// commits the typing by another round, and every edit is applied once.
#[test]
fn text_typing_during_a_merge_goes_round_again() {
    let (db, t, k) = setup();
    let (hook, saving, go) = stopped();
    let (s, merged) = open_at(&db, t, &k, NEVER, Some(hook));
    s.edit("", "x");
    write(&db, t, &k, Some("B"));
    // the merge stopped in its save of "x"
    recv(&saving);
    s.edit("x", "xy");
    assert_eq!(s.text(), "xy", "the keystroke returned while the merge's save was stopped");
    go.send(()).unwrap();
    db.settle().unwrap();
    db.settle().unwrap();
    let f = field(&db, t, &k).unwrap();
    assert!(f.contains('B') && f.contains("xy") && f.len() == 3, "{f}");
    assert_eq!(s.text(), f);
    assert_eq!(merged.try_iter().collect::<Vec<_>>(), std::slice::from_ref(&f));
    assert!(!s.commit().unwrap(), "nothing left pending");
    assert_eq!(commits(&db, t, &k), 3, "the write, then x, then y");
}

// A merge lands in the buffer after the UI took the text it shows and before its keystroke
// arrives (forced: the keystroke waits for `on_merge`): the keystroke, given as the change of
// the shown text, lands where the user typed it, the merge kept. A position taken from the shown
// text would land inside the merge.
#[test]
fn text_edit_after_an_unshown_merge_lands_where_typed() {
    let (db, t, k) = setup();
    let (s, merged) = open(&db, t, &k);
    s.edit("", "hello world");
    s.commit().unwrap();
    let shown = s.text();
    let (other, _) = open(&db, t, &k);
    other.edit("hello world", "hello brave world");
    other.commit().unwrap();
    db.settle().unwrap();
    assert_eq!(recv(&merged), "hello brave world", "merged into the buffer, not shown");
    s.edit(&shown, "hello world!");
    assert_eq!(s.text(), "hello brave world!");
    s.commit().unwrap();
    assert_eq!(field(&db, t, &k).as_deref(), Some("hello brave world!"));
}

// Merges the UI does not show yet in two places: typing and deleting between them land where
// the user did them, both merges kept.
#[test]
fn text_edit_between_unshown_merges_lands_where_typed() {
    let (db, t, k) = setup();
    let (s, _) = open(&db, t, &k);
    let shown = "one two three";
    s.edit("", shown);
    s.edit(shown, "zero one two three four");
    s.edit(shown, "one twos three");
    assert_eq!(s.text(), "zero one twos three four", "typed between them");
    s.edit("one twos three", "one tos three");
    assert_eq!(s.text(), "zero one tos three four", "deleted between them");
}

// Random shown text, merged edit and local edit (one splice each, over a 2-letter alphabet so
// diffs are ambiguous). Disjoint edits give both applied, under some reading of each edit as one
// splice (`aa -> aaa` inserts at any of three points); overlapping ones keep the typed text and
// lose only chars the user removed.
#[test]
fn text_edit_random_against_reference() {
    let (db, t, k) = setup();
    let (s, _) = open(&db, t, &k);
    let mut rnd = osis::internals::base::testenv::picker(0);
    let word = |rnd: &mut dyn FnMut(usize) -> usize, n: usize| -> Vec<char> { (0..rnd(n)).map(|_| if rnd(2) == 0 { 'a' } else { 'b' }).collect() };
    let apply = |t: &[char], at: usize, del: usize, ins: &[char]| -> Vec<char> { [&t[..at], ins, &t[at + del..]].concat() };
    // every (at, del, ins) with apply(a, at, del, ins) == b
    let readings = |a: &[char], b: &[char]| -> Vec<(usize, usize, Vec<char>)> {
        let mut v = vec![];
        for at in 0..=a.len() {
            for del in 0..=a.len() - at {
                let keep = a.len() - del;
                if keep <= b.len() && a[..at] == b[..at] && a[at + del..] == b[b.len() - (a.len() - at - del)..] {
                    v.push((at, del, b[at..b.len() - (a.len() - at - del)].to_vec()));
                }
            }
        }
        v
    };
    let st = |v: &[char]| v.iter().collect::<String>();
    for _ in 0..5000 {
        let sh = word(&mut rnd, 9);
        let (rat, ldat) = (rnd(sh.len() + 1), rnd(sh.len() + 1));
        let (rdel, ldel) = (rnd(sh.len() - rat + 1), rnd(sh.len() - ldat + 1));
        let (rins, lins) = (word(&mut rnd, 4), word(&mut rnd, 4));
        let remote = apply(&sh, rat, rdel, &rins);
        let new = apply(&sh, ldat, ldel, &lins);
        s.edit(&s.text(), &st(&remote));
        s.edit(&st(&sh), &st(&new));
        let got: Vec<char> = s.text().chars().collect();
        let case = format!("shown {:?} remote {:?} new {:?} got {:?}", st(&sh), st(&remote), st(&new), st(&got));
        if ldat + ldel <= rat || ldat >= rat + rdel {
            let mut want = vec![];
            for (ra, rd, ri) in readings(&sh, &remote) {
                for (la, ld, li) in readings(&sh, &new) {
                    if la + ld <= ra {
                        want.push(apply(&remote, la, ld, &li));
                    }
                    if la >= ra + rd {
                        want.push(apply(&remote, la + ri.len() - rd, ld, &li));
                    }
                }
            }
            assert!(want.contains(&got), "{case}: want one of {:?}", want.iter().map(|w| st(w)).collect::<Vec<_>>());
        } else {
            let ok = readings(&sh, &new).into_iter().any(|(_, ld, li)| {
                st(&got).contains(&st(&li)) && got.len() + ld >= remote.len() + li.len() && got.len() <= remote.len() + li.len()
            });
            assert!(ok, "{case}");
        }
    }
    // two merges, anywhere: the typed text lands whole, and only chars the user removed go
    for _ in 0..2000 {
        let sh = word(&mut rnd, 9);
        let mut remote = sh.clone();
        for _ in 0..2 {
            let at = rnd(remote.len() + 1);
            let (del, ins) = (rnd(remote.len() - at + 1), word(&mut rnd, 4));
            remote = apply(&remote, at, del, &ins);
        }
        let ldat = rnd(sh.len() + 1);
        let new = apply(&sh, ldat, rnd(sh.len() - ldat + 1), &word(&mut rnd, 4));
        s.edit(&s.text(), &st(&remote));
        s.edit(&st(&sh), &st(&new));
        let got: Vec<char> = s.text().chars().collect();
        let ok = readings(&sh, &new).into_iter().any(|(_, ld, li)| st(&got).contains(&st(&li)) && got.len() + ld >= remote.len() + li.len() && got.len() <= remote.len() + li.len());
        assert!(ok, "shown {:?} remote {:?} new {:?} got {:?}", st(&sh), st(&remote), st(&new), st(&got));
    }
}

// A session whose commit is refused (here its role was lowered) says so at `commit` and keeps its edits; it commits them once
// it can write again; dropped while it cannot, it tells them lost. One whose thing was destroyed never makes it anew.
#[test]
fn text_session_refused_commit_keeps_edits() {
    use osis::internals::Internals as _;
    let (db, t, k) = setup();
    let (client, _) = osis::internals::client(&db, db.node_root(), None).unwrap();
    let on = db.acting_as(client);
    let role = |r| db.set_role(t, client, Some(osis::Grant { role: r, may_grant: false, history: true }), Default::default()).unwrap();
    role(osis::Role::Read);
    let (s, told) = open(&on, t, &k);
    s.edit("", "kept");
    assert!(matches!(s.commit(), Err(osis::Error::Permission { .. })));
    assert_eq!(s.text(), "kept");
    role(osis::Role::Write);
    assert!(s.commit().unwrap());
    assert_eq!(field(&db, t, &k).as_deref(), Some("kept"));
    role(osis::Role::Read);
    s.edit("kept", "lost kept");
    drop(s);
    assert!(recv(&told).starts_with("failed"));
    let (s, _) = open(&db, t, &k);
    s.edit("kept", "gone");
    db.destroy(t).unwrap();
    assert!(matches!(s.commit(), Err(osis::Error::UnknownThing { .. })));
    db.settle().unwrap();
    assert_eq!(s.text(), "gone");
}

// Nothing of a session keeps the node open once it is dropped: a call of its watch in flight ends first.
#[test]
fn a_dropped_session_lets_the_node_close() {
    let (db, t, k) = setup();
    let (entered, rx) = channel();
    let (go, wait) = channel::<()>();
    let wait = Mutex::new(wait);
    let s = TextSession::open(&db, &Undo::default(), t, k.clone(), osis::Path::root(), move |_| {
        entered.send(()).unwrap();
        let _ = wait.lock().unwrap().recv();
    }).unwrap();
    write(&db, t, &k, Some("a"));
    recv(&rx);
    let h = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(50));
        go.send(()).unwrap();
    });
    drop(s);
    assert_eq!(db.close().unwrap(), osis::Close::Closed);
    h.join().unwrap();
}
