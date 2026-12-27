//! A handle on a real runtime (notes/api.md Handle and lifecycle; `Runtime::Own`, `Runtime::Tokio`):
//! close and reopen, stores in use or unwritable, `keep_alive`, a text session's idle commit,
//! and the client socket's directory rules. Real timers run here; no assert is on wall time.

use crate::common::*;
use osis::internals::Internals as _;
use osis::{Error, Osis, Runtime, Store, Value};
use std::time::Duration;

fn at(dir: &std::path::Path, rt: Runtime) -> osis::internals::Opening {
    let mut c = osis::internals::Opening::at(Store::Dir(dir.to_path_buf()));
    c.runtime = rt;
    c
}

// A store directory that cannot be opened fails `Storage` naming the path and the cause: the
// only trace a full disk leaves in a log.
#[test]
fn a_store_it_cannot_write_names_the_path() {
    let d = Dir::new("unwritable");
    // the store file's name taken by a directory: its open fails as a full disk's would
    std::fs::create_dir_all(d.0.join("db.redb")).unwrap();
    let e = osis::internals::create(at(&d.0, Runtime::None)).map(drop).unwrap_err();
    assert!(matches!(&e, Error::Storage(m) if m.contains(d.0.to_str().unwrap())), "{e:?}");
}

// notes/api.md Errors: a store that lost a file, or holds one of another time, is told by its files, and neither
// `create` nor `open` writes over what is left; whole again, it reads. A directory with none is `NoStore`, and
// opening it makes nothing.
#[test]
fn a_store_missing_a_file_is_told_and_never_replaced() {
    let d = Dir::new("missing-file");
    let (db_file, root) = (d.0.join("db.redb"), d.0.join("root"));
    let open = || osis::internals::open(at(&d.0, Runtime::None));
    let create = || osis::internals::create(at(&d.0, Runtime::None));
    assert_eq!(open().map(drop), Err(Error::NoStore));
    assert!(!d.0.exists() || d.0.read_dir().unwrap().next().is_none(), "opening makes nothing");
    let db = create().unwrap();
    let me = db.node();
    assert_eq!(db.close().unwrap(), osis::Close::Closed);
    let (rows, key) = (std::fs::read(&db_file).unwrap(), std::fs::read(&root).unwrap());
    // what is wrong names the file it is wrong with
    let told = |r: osis::Result<Osis>, says: &str| match r.map(drop) {
        Err(Error::Storage(m)) => assert!(m.contains(says) && m.contains("Nothing was changed"), "{m}"),
        r => panic!("{r:?}"),
    };
    let (no_root, no_rows) = (format!("{} is missing or damaged", root.display()), format!("{} is missing or empty", db_file.display()));
    for torn in [None, Some(&key[..50])] {
        match torn {
            None => std::fs::remove_file(&root).unwrap(),
            Some(b) => std::fs::write(&root, b).unwrap(),
        }
        told(create(), &no_root);
        told(open(), &no_root);
        assert_eq!(std::fs::read(&root).ok().as_deref(), torn, "no new root");
    }
    std::fs::write(&root, &key).unwrap();
    for empty in [false, true] {
        match empty {
            false => std::fs::remove_file(&db_file).unwrap(),
            true => std::fs::write(&db_file, b"").unwrap(),
        }
        told(create(), &no_rows);
        told(open(), &no_rows);
        assert_eq!((std::fs::read(&db_file).ok(), std::fs::read(&root).unwrap() == key), (empty.then(Vec::new), true));
    }
    std::fs::write(&db_file, &rows).unwrap();
    told(create(), "holds a store already");
    assert_eq!(open().unwrap().node(), me, "whole again");
    // a file cut short is damage, not a panic
    std::fs::write(&db_file, &rows[..rows.len() / 2]).unwrap();
    std::fs::write(&root, &key).unwrap();
    let e = open().map(drop).unwrap_err();
    assert!(matches!(&e, Error::Storage(m) if m.contains(&format!("{} is damaged", db_file.display())) && m.contains("Nothing was repaired")), "{e:?}");
}

// notes/api.md Errors: a store open elsewhere, by a node of this process not yet closed or by
// another process, fails `InUse` (nothing is wrong with it), and opens once closed.
#[test]
fn a_store_open_elsewhere_is_in_use() {
    // the other process: this test run again, holding the store until its stdin closes
    if let Some(dir) = std::env::var_os("OSIS_HOLD_STORE") {
        let _held = osis::internals::open(at(std::path::Path::new(&dir), Runtime::None)).unwrap();
        println!("held");
        let _ = std::io::Read::read_to_end(&mut std::io::stdin(), &mut Vec::new());
        return;
    }
    let d = Dir::new("in-use");
    let open = || osis::internals::open(at(&d.0, Runtime::None));
    let db = osis::internals::create(at(&d.0, Runtime::None)).unwrap();
    assert_eq!(open().map(drop).unwrap_err(), Error::InUse, "a node of this process");
    assert_eq!(db.close().unwrap(), osis::Close::Closed);
    let mut other = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "runtime::a_store_open_elsewhere_is_in_use", "--nocapture", "--test-threads", "1"])
        .env("OSIS_HOLD_STORE", &d.0)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = std::io::BufRead::lines(std::io::BufReader::new(other.stdout.take().unwrap()));
    assert!(out.by_ref().any(|l| l.unwrap().contains("held")), "the other process opened the store");
    assert_eq!(open().map(drop).unwrap_err(), Error::InUse, "another process");
    drop(other.stdin.take());
    out.for_each(drop);
    assert!(other.wait().unwrap().success());
    assert_eq!(open().unwrap().close().unwrap(), osis::Close::Closed, "free once the other process ends");
}

/// A node in memory on `Runtime::Own`, on manual clock `c`.
fn own(c: &std::sync::Arc<osis::internals::ManualClock>) -> Osis {
    let mut o = cfg(0, osis::MemStore::new(), c);
    o.runtime = Runtime::Own;
    o.app.idle_commit = Duration::from_millis(20);
    osis::internals::create(o).unwrap()
}

// notes/ephemeral.md Values that live while their author is there: a kept-alive value (expiring
// 60 ms after each write) is rewritten while its `KeepAlive` lives and is gone by its expiry once dropped; a key without a default expiry is refused, and so is a
// handle with no runtime. Expiry reads a manual clock moved only here, the rewrites run on real
// timers, so no scheduling gap lets a value lapse.
#[test]
fn keep_alive_rewrites_until_dropped() {
    let c = clock();
    let db = own(&c);
    db.register_schema("c.osis", "revision 1;\nexpires(60ms) ephemeral aspect c:on+.0: int;\nephemeral aspect c:flag+.0: int;\n").unwrap();
    let (on, flag) = (db.aspect_key("c:on+.0").unwrap(), db.aspect_key("c:flag+.0").unwrap());
    let t = db.commit_with(|w| w.create_held()).unwrap();
    assert!(matches!(db.at(t, flag).keep_alive(&Value::Int(1)), Err(Error::Invalid(_))), "no default expiry");
    let none = osis::internals::create(cfg(1, osis::MemStore::new(), &c)).unwrap();
    none.register_schema("c.osis", "revision 1;\nexpires(60ms) ephemeral aspect c:on+.0: int;\n").unwrap();
    let u = none.commit_with(|w| w.create_held()).unwrap();
    assert!(matches!(none.at(u, none.aspect_key("c:on+.0").unwrap()).keep_alive(&Value::Int(1)), Err(Error::Network(_))), "no runtime");
    let ka = db.at(t, on.clone()).keep_alive(&Value::Int(1)).unwrap();
    let get = || db.at(t, on.clone()).get().unwrap();
    // the commit the value reads from: a rewrite is a new one
    let newest = || db.engine(|e| e.places(&[(t, on.name())], osis_engine::engine::listing::CommitFrom::Newest, 1).first().map(|p| p.id));
    assert_eq!(get(), Some(Value::Int(1)));
    // after each rewrite seen the clock moves 20 ms: five moves outlast the first write's 60 ms
    for _ in 0..5 {
        let before = newest();
        let end = std::time::Instant::now() + Duration::from_secs(20);
        while newest() == before {
            assert!(std::time::Instant::now() < end, "no rewrite");
            std::thread::sleep(Duration::from_millis(5));
        }
        c.advance(20);
        assert_eq!(get(), Some(Value::Int(1)));
    }
    drop(ka);
    // a read waits for a rewrite under way as the drop came, if any: none lands after it, so past
    // the expiry the value is gone for good
    get();
    c.advance(61);
    assert_eq!(get(), None, "rewritten after the drop");
    // past the timer's next turns
    std::thread::sleep(Duration::from_millis(90));
    assert_eq!(get(), None, "rewritten after the drop");
}

// notes/api.md Text editing sessions, notes/principles.md (Core permits: one commit per editing
// pause): with a runtime, a session commits after `idle_commit` without edits, with no further
// edit or call.
#[test]
fn a_text_session_commits_when_idle() {
    let db = own(&clock());
    db.register_schema("t.osis", "revision 1;\naspect n:body.0: text;\n").unwrap();
    let k = db.aspect_key("n:body.0").unwrap();
    let t = db.commit_with(|w| w.create_held()).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let _w = db.on_write(&one(t, &k), move |_, e| drop(tx.send(e))).unwrap();
    let s = db.at(t, k.clone()).path(osis::p![]).edit_text().unwrap();
    s.edit("", "typed").unwrap();
    recv(&rx);
    assert_eq!(db.at(t, k).get().unwrap(), Some(Value::Str("typed".into())));
    drop(s);
}

// notes/api.md Handle and lifecycle: `close` returns `Closed` only once the node's sync driver is
// gone, on the app's runtime (so the app may shut it down next) and on osis's own (shut down after
// the driver, never from it: a task that shuts its runtime down goes on polling it, and a timer
// it registers panics). The driver waits after a step (`Knobs::driver_step`, after a socket
// client's arrival) until `close` has let the node go (a value the node keeps for its life
// dropped), then goes on; once `close` returns the driver has dropped the hook it keeps until it
// ends.
#[test]
fn close_returns_once_the_driver_is_gone() {
    use std::sync::{atomic::AtomicBool, atomic::Ordering, mpsc, Arc, Mutex};
    struct Dropped(mpsc::Sender<()>);
    impl Drop for Dropped {
        fn drop(&mut self) {
            let _ = self.0.send(());
        }
    }
    let app = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    for (name, rt) in [("app", Runtime::Tokio(app.handle().clone())), ("own", Runtime::Own)] {
        let dir = Dir::new("close-driver");
        let (stepped_tx, stepped_rx) = mpsc::channel();
        let (gone_tx, gone_rx) = mpsc::channel();
        let (armed, gone_rx) = (AtomicBool::new(true), Mutex::new(gone_rx));
        let hook: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            if armed.swap(false, Ordering::AcqRel) {
                stepped_tx.send(()).unwrap();
                gone_rx.lock().unwrap().recv().unwrap();
            }
        });
        let mut o = at(&dir.0, rt);
        o.app.internals.no_listen = true;
        o.app.internals.driver_step = Some(hook.clone());
        let kept = Dropped(gone_tx);
        o.app.internals.text_save = Some(Arc::new(move || {
            let _ = &kept;
        }));
        let db = osis::internals::create(o).unwrap();
        db.listen(&[osis::socket_url(&dir.0).unwrap()]).unwrap();
        // a client's arrival is a step of the driver's; the client's own outcome does not matter
        let path = dir.0.clone();
        let client = std::thread::spawn(move || drop(block_on(Osis::connect(&osis::NodeLogin::Socket(osis::socket_url(&path).unwrap()), osis::AppConfig::default()))));
        stepped_rx.recv().unwrap();
        assert_eq!((db.close().unwrap(), Arc::strong_count(&hook)), (osis::Close::Closed, 1), "{name}: closed, the driver's hook dropped");
        client.join().unwrap();
    }
    drop(app);
}

// spec/sync-transport.md §6 (a path socket), notes/client-port.md §5: the socket directory is
// made 0700 and used only when it is this uid's, mode 0700 and not a symlink; the socket's name
// fits `sun_path`, one per store however its path is spelled; a runtime directory too deep for a
// socket fails `Storage`, which a daemon survives.
#[test]
fn socket_dir_rules() {
    use osis::internals::{own_uid, socket_dir, socket_path_under, SOCKET_MAX_PATH};
    use std::os::unix::fs::PermissionsExt;
    let uid = own_uid().unwrap();
    let d = Dir::new("socket");
    let ok = d.0.join("ok");
    socket_dir(&ok, uid).unwrap();
    assert_eq!(std::fs::metadata(&ok).unwrap().permissions().mode() & 0o777, 0o700);
    socket_dir(&ok, uid).unwrap();
    let open = d.0.join("open");
    std::fs::create_dir(&open).unwrap();
    std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(matches!(socket_dir(&open, uid), Err(Error::Storage(_))), "group/other access");
    let link = d.0.join("link");
    std::os::unix::fs::symlink(&ok, &link).unwrap();
    assert!(matches!(socket_dir(&link, uid), Err(Error::Storage(_))), "a symlink");
    assert!(matches!(socket_dir(&ok, uid.wrapping_add(1)), Err(Error::Storage(_))), "another uid's");
    let run = Some(d.0.as_path());
    let store = d.0.join("real-store");
    std::fs::create_dir(&store).unwrap();
    let sock = socket_path_under(run, &store).unwrap();
    assert!(sock.as_os_str().len() <= SOCKET_MAX_PATH && sock.extension().is_some_and(|e| e == "sock"), "{sock:?}");
    let alias = d.0.join("alias");
    std::os::unix::fs::symlink(&store, &alias).unwrap();
    assert_eq!(socket_path_under(run, &alias).unwrap(), sock, "through a symlink");
    assert_eq!(socket_path_under(run, &store.join(".")).unwrap(), sock);
    assert_eq!(socket_path_under(run, &alias.join("..").join("real-store")).unwrap(), sock, "with ..");
    assert_ne!(socket_path_under(run, &ok).unwrap(), sock, "another store, another socket");
    let deep = d.0.join("d".repeat(SOCKET_MAX_PATH));
    std::fs::create_dir(&deep).unwrap();
    assert!(matches!(socket_path_under(Some(&deep), &store), Err(Error::Storage(_))));
}

// spec/sync-transport.md §3 (`peer://`), §6 (main session): a node with direct sync starts its dialable listener on the fixed port or, held by another node of this host, on
// any; listening at its client socket and a URL beside it (as `osis serve` does) works on both
// nodes.
#[test]
fn two_nodes_of_one_host_listen() {
    let dirs = [Dir::new("listen-a"), Dir::new("listen-b")];
    let dbs: Vec<Osis> = dirs
        .iter()
        .map(|d| {
            let mut o = at(&d.0, Runtime::Own);
            o.cfg.lan = osis::Lan::Off;
            osis::internals::create(o).unwrap()
        })
        .collect();
    for (db, d) in dbs.iter().zip(&dirs) {
        db.listen(&[osis::socket_url(&d.0).unwrap(), "quic://127.0.0.1:0".parse().unwrap()]).unwrap();
    }
    for db in dbs {
        assert_eq!(db.close().unwrap(), osis::Close::Closed);
    }
}
