//! A handle on a real runtime (notes/api.md, A node):
//! close and reopen, stores in use or unwritable, a text session's idle commit,
//! and the client socket's directory rules. Real timers run here; no assert is on wall time.

use crate::common::*;
use osis::{Error, Osis};

/// The store at `dir`, with no network.
fn at(dir: &std::path::Path) -> osis::internals::Opening {
    osis::internals::Opening::dir(dir)
}

// A store directory that cannot be opened fails `Storage` naming the path and the cause: the
// only trace a full disk leaves in a log.
#[test]
fn a_store_it_cannot_write_names_the_path() {
    let d = Dir::new("unwritable");
    // the store file's name taken by a directory: its open fails as a full disk's would
    std::fs::create_dir_all(d.0.join("db.redb")).unwrap();
    let e = osis::internals::create(at(&d.0)).map(drop).unwrap_err();
    assert!(matches!(&e, Error::Storage(m) if m.contains(d.0.to_str().unwrap())), "{e:?}");
}

// A folder one may write in and not list cannot be synced: a store is made there all the same.
#[cfg(unix)]
#[test]
fn a_store_is_made_in_a_folder_one_may_only_write_in() {
    use std::os::unix::fs::PermissionsExt;
    let d = Dir::new("write-only");
    std::fs::create_dir_all(&d.0).unwrap();
    let mode = |m| std::fs::set_permissions(&d.0, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o300);
    let made = osis::internals::create(at(&d.0.join("a"))).map(|db| db.close());
    mode(0o700);
    made.unwrap();
}

// notes/api.md Errors: a store that lost a file, or holds one of another time, is told by its files, and neither
// `create` nor `open` writes over what is left; whole again, it reads. A directory with none is `NoStore`, and
// opening it makes nothing.
#[test]
fn a_store_missing_a_file_is_told_and_never_replaced() {
    let d = Dir::new("missing-file");
    let (db_file, root) = (d.0.join("db.redb"), d.0.join("root"));
    let open = || osis::internals::open(at(&d.0));
    let create = || osis::internals::create(at(&d.0));
    assert_eq!(open().map(drop), Err(Error::NoStore));
    assert!(!d.0.exists() || d.0.read_dir().unwrap().next().is_none(), "opening makes nothing");
    let db = create().unwrap();
    let me = db.node_root();
    db.close();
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
    assert_eq!(open().unwrap().node_root(), me, "whole again");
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
        let _held = osis::internals::open(at(std::path::Path::new(&dir))).unwrap();
        println!("held");
        let _ = std::io::Read::read_to_end(&mut std::io::stdin(), &mut Vec::new());
        return;
    }
    let d = Dir::new("in-use");
    let open = || osis::internals::open(at(&d.0));
    let db = osis::internals::create(at(&d.0)).unwrap();
    assert_eq!(open().map(drop).unwrap_err(), Error::InUse, "a node of this process");
    db.close();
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
    open().unwrap().close();
}

// notes/api.md, A node: `close` returns only once the node's sync driver is gone, and osis's runtime is shut down after
// it, never from it: a task that shuts its runtime down goes on polling it, and a timer
// it registers panics. The driver waits after a step (`Knobs::driver_step`, after a client's arrival) until `close` has ended its
// wire (a call to it fails), then goes on; once `close` returns the driver has dropped the hook it keeps until it ends.
#[test]
fn close_returns_once_the_driver_is_gone() {
    use std::sync::{atomic::AtomicBool, atomic::Ordering, mpsc, Arc, Mutex};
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
    let mut o = at(&dir.0);
    o.net = Some(osis::internals::dialing(Vec::new()));
    o.knobs.no_listen = true;
    o.knobs.driver_step = Some(hook.clone());
    let db = osis::internals::create(o).unwrap();
    // a client's arrival is a step of the driver's; the client's own outcome does not matter
    let path = dir.0.clone();
    let client = std::thread::spawn(move || drop(block_on(Osis::connect(&osis::Login::Store(path)))));
    stepped_rx.recv().unwrap();
    let other = db.clone();
    let closing = std::thread::spawn(move || db.close());
    while other.role(other.node_root()) != Err(Error::Closed) {
        std::thread::yield_now();
    }
    assert!(!closing.is_finished(), "the driver runs yet");
    gone_tx.send(()).unwrap();
    closing.join().unwrap();
    assert_eq!(Arc::strong_count(&hook), 1, "the driver's hook dropped");
    client.join().unwrap();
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
    assert!(matches!(socket_dir(&open, uid), Err(Error::Storage(_))), "open to others");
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

// spec/sync-transport.md §3 (`peer://`), §6 (main session): a node with direct sync starts its dialable listener on the fixed
// port or, held by another node of this host, on any; listening at a URL of its own, and for this user's programs, works on
// both, and each is found by its store.
#[test]
fn two_nodes_of_one_host_listen() {
    let dirs = [Dir::new("listen-a"), Dir::new("listen-b")];
    let net = osis::Net { listen: vec!["quic://127.0.0.1:0".into()], dial: vec![], lan: false };
    let dbs: Vec<Osis> = dirs.iter().map(|d| Osis::create(&d.0, Some(net.clone())).unwrap()).collect();
    for (db, d) in dbs.iter().zip(&dirs) {
        assert_eq!(db.addresses().unwrap().len(), 1);
        assert_eq!(Osis::open(&d.0, None).map(drop), Err(Error::InUse));
        let here = block_on(Osis::connect(&osis::Login::Store(d.0.clone()))).unwrap();
        assert_eq!((here.actor(), here.node_root(), here.addresses()), (db.actor(), db.node_root(), db.addresses()));
        let before = here.addresses().unwrap();
        here.rotate_peer_address().unwrap();
        assert_ne!(here.addresses().unwrap(), before, "a new key, asked for from elsewhere");
    }
    dbs.into_iter().for_each(Osis::close);
    for d in &dirs {
        Osis::open(&d.0, None).unwrap().close();
    }
}

// notes/api.md A node: making a node that cannot listen where it is to makes none, so it can be made again.
#[test]
fn a_node_that_cannot_listen_is_not_made() {
    let d = Dir::new("make-listen");
    let taken = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let net = osis::Net { listen: vec![format!("quic://{}", taken.local_addr().unwrap())], dial: vec![], lan: false };
    assert!(matches!(Osis::create(&d.0, Some(net.clone())).map(drop), Err(Error::Network(_))));
    assert_eq!(Osis::open(&d.0, None).map(drop), Err(Error::NoStore));
    Osis::create(&d.0, None).unwrap().close();
    // one that was there stays
    assert!(matches!(Osis::open(&d.0, Some(net)).map(drop), Err(Error::Network(_))));
    Osis::open(&d.0, None).unwrap().close();
}

// notes/api.md A node: with reads, writes, a watch and a redeem under way at other handles, the store on disk is free as `close`
// returns, and each of them is told.
#[test]
fn close_under_way_frees_the_store() {
    let d = Dir::new("close-busy");
    let net = osis::Net { listen: vec!["quic://127.0.0.1:0".into()], dial: vec![], lan: false };
    let (nobody, mut db) = (Osis::in_memory(Some(net.clone())).unwrap(), Osis::create(&d.0, Some(net.clone())).unwrap());
    let link = nobody.make_link(nobody.node_root(), osis::Role::Read, nobody.node_root(), Default::default()).unwrap();
    nobody.close();
    let root = db.node_root();
    for _ in 0..8 {
        let (tx, told) = std::sync::mpsc::channel();
        let _watch = db.watch(move |w| drop(tx.send(w.read(|r| r.at(root, osis::core::NAME).get()))));
        told.recv().unwrap().unwrap();
        let (begun, go) = std::sync::mpsc::channel();
        let until = |begun: std::sync::mpsc::Sender<()>, mut f: Box<dyn FnMut(usize) -> osis::Result<()> + Send>| std::thread::spawn(move || {
            for i in 0.. {
                if let Err(e) = f(i) {
                    return e;
                }
                let _ = begun.send(());
            }
            unreachable!()
        });
        let mut all: Vec<_> = (0..3).map(|_| {
            let db = db.clone();
            until(begun.clone(), Box::new(move |_| db.at(root, osis::core::HOLDS).get().and(db.history(&osis::Scope::Thing(root), osis::Start::Newest, 9)).map(drop)))
        }).collect();
        let (writes, redeems, link) = (db.clone(), db.clone(), link.clone());
        all.push(until(begun.clone(), Box::new(move |i| {
            let mut w = writes.write();
            w.at(root, osis::core::NAME).set(&format!("{i}"))?;
            w.commit().map(drop)
        })));
        let redeem = std::thread::spawn(move || block_on(redeems.redeem(&link, root)));
        (0..8).for_each(|_| go.recv().unwrap());
        db.close();
        db = Osis::open(&d.0, Some(net.clone())).expect("the store is free");
        all.into_iter().for_each(|x| assert_eq!(x.join().unwrap(), Error::Closed));
        assert_eq!(redeem.join().unwrap(), Err(Error::Closed));
        assert_eq!(told.iter().find(|x| x.is_err()), Some(Err(Error::Closed)));
    }
    db.close();
}

// notes/client-port.md §1: a program whose node's own program was killed is told at once, opens the node itself over what was left,
// its socket too, and a handle from before finds it again.
#[test]
fn the_program_that_has_the_node_is_killed() {
    let net = osis::Net { listen: vec![], dial: vec![], lan: false };
    if let Some(dir) = std::env::var_os("OSIS_HOLD_STORE") {
        let _held = Osis::open(std::path::Path::new(&dir), Some(net)).unwrap();
        println!("held");
        let _ = std::io::Read::read_to_end(&mut std::io::stdin(), &mut Vec::new());
        return;
    }
    let d = Dir::new("killed");
    Osis::create(&d.0, None).unwrap().close();
    let mut other = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "runtime::the_program_that_has_the_node_is_killed", "--nocapture", "--test-threads", "1"])
        .env("OSIS_HOLD_STORE", &d.0)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = std::io::BufRead::lines(std::io::BufReader::new(other.stdout.take().unwrap()));
    assert!(out.by_ref().any(|l| l.unwrap().contains("held")), "the other program opened the node");
    let here = block_on(Osis::connect(&osis::Login::Store(d.0.clone()))).unwrap();
    let root = here.node_root();
    let (tx, told) = std::sync::mpsc::channel();
    let _watch = here.watch(move |w| drop(tx.send(w.read(|r| r.at(root, osis::core::NAME).get()))));
    assert_eq!(told.recv().unwrap(), Ok(None));
    other.kill().unwrap();
    other.wait().unwrap();
    assert!(matches!(told.recv().unwrap(), Err(Error::Network(_))));
    assert!(matches!(here.at(root, osis::core::NAME).get(), Err(Error::Network(_))));
    let db = Osis::open(&d.0, Some(net)).unwrap();
    let mut w = db.write();
    w.at(root, osis::core::NAME).set(&"back".into()).unwrap();
    w.commit().unwrap();
    assert!(told.iter().any(|x| x == Ok(Some("back".into()))));
    db.close();
}
