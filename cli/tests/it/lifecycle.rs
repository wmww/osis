//! The daemon's lifecycle as a user runs it: the real `osis` binary as separate processes, `serve`
//! stopped by a signal and started again, the store reopened. A clean stop (SIGINT, SIGTERM) is
//! told as clean and a kill as unclean at the next open, and nothing written through the daemon is
//! lost either way (notes/cli.md Streaming, notes/notifications.md Failed store).

use std::io::{BufRead, Write};
use std::process::{Child, Command, Output, Stdio};
use std::time::Duration;

/// A store directory and the runtime directory its daemon's socket goes in, both removed when
/// dropped.
struct Store {
    dir: super::cli::Tmp,
    xdg: super::cli::Tmp,
}

impl Store {
    fn empty(name: &str) -> Store {
        let s = Store { dir: super::cli::tmp(name), xdg: super::cli::tmp(&format!("{name}-xdg")) };
        std::fs::create_dir_all(&*s.xdg).unwrap();
        s
    }

    fn new(name: &str) -> Store {
        let s = Store::empty(name);
        assert!(s.run(&["init"]).status.success());
        s
    }

    fn cmd(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_osis")); c.args(["--no-lan", "-s", self.dir.to_str().unwrap()]);
        c.env("XDG_RUNTIME_DIR", &*self.xdg).args(args);
        c
    }

    /// One invocation to its end: through the daemon while one serves the store.
    fn run(&self, args: &[&str]) -> Output {
        self.cmd(args).stdin(Stdio::null()).output().unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let o = self.run(args);
        assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8(o.stdout).unwrap()
    }

    /// `serve`, once it takes clients (its socket line printed).
    fn serve(&self) -> Child {
        let mut c = self.cmd(&["serve"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let out = std::io::BufReader::new(c.stdout.take().unwrap());
        let (tx, rx) = std::sync::mpsc::channel();
        // the reader goes on past the socket line: a closed stdout does not end `serve`, but the
        // notifications it prints must find a reader
        std::thread::spawn(move || {
            let mut lines = out.lines().map_while(Result::ok);
            let _ = tx.send(lines.next());
            lines.for_each(drop);
        });
        let line = rx.recv_timeout(Duration::from_secs(60)).ok().flatten();
        assert!(line.is_some_and(|l| l.ends_with(".sock")), "serve takes clients");
        c
    }

    /// The `store` notifications told at an open now: the last session's end, if unclean.
    fn unclosed(&self) -> bool {
        self.ok(&["notifications"]).lines().any(|l| l.starts_with("store") && l.contains("without closing"))
    }
}

/// Sends `sig` to `c` and waits for it to end: whether it exited 0.
fn stop(c: &mut Child, sig: &str) -> bool {
    assert!(Command::new("kill").args([&format!("-{sig}"), &c.id().to_string()]).status().unwrap().success());
    // a daemon that ignores the signal hangs the test here: the harness stops a hung test
    c.wait().unwrap().success()
}

/// A daemon stopped by `sig` after a write through it: the write is kept, and the next open
/// tells an unclean end exactly when `unclean`. Started again, it serves the store as before.
fn stopped_by(name: &str, sig: &str, unclean: bool) {
    let s = Store::new(name);
    let mut d = s.serve();
    let t = s.ok(&["create", "t:made.0", "true"]).trim().to_string();
    let exited = stop(&mut d, sig);
    assert_eq!(s.ok(&["get", &t, "t:made.0"]).trim(), "true", "{sig}: the write through the daemon is kept");
    assert_eq!(s.unclosed(), unclean, "{sig}: the next open tells the last session's end as {}", if unclean { "unclean" } else { "clean" });
    if !unclean {
        assert!(exited, "{sig}: the daemon exits 0");
    }
    // started again on the store its last run left
    let mut d = s.serve();
    assert_eq!(s.ok(&["get", &t, "t:made.0"]).trim(), "true", "{sig}: served again");
    stop(&mut d, "KILL");
}

#[test]
fn a_daemon_stopped_by_sigint_closes_cleanly() {
    stopped_by("sigint", "INT", false);
}

#[test]
fn a_daemon_stopped_by_sigterm_closes_cleanly() {
    stopped_by("sigterm", "TERM", false);
}

#[test]
fn a_killed_daemon_is_told_unclean_at_the_next_open() {
    stopped_by("sigkill", "KILL", true);
}

/// A streaming command (`watch`) ended by Ctrl-C closes its store like any other end.
#[test]
fn a_watch_ended_by_sigint_closes_cleanly() {
    let s = Store::new("watch-int");
    let t = s.ok(&["create", "t:made.0", "true"]).trim().to_string();
    let mut w = s.cmd(&["watch", &t, "t:made.0"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    // its first line: the value now, the store open
    let mut first = String::new();
    std::io::BufReader::new(w.stdout.take().unwrap()).read_line(&mut first).unwrap();
    assert!(first.contains("true"), "{first}");
    assert!(stop(&mut w, "INT"), "watch exits 0");
    assert!(!s.unclosed(), "the next open tells a clean end");
}

/// Two processes pair through a daemon's listener: each pairing command ends, done, without
/// waiting out its time for the other.
#[test]
fn two_processes_pair() {
    let (a, b) = (Store::new("pair-a"), Store::empty("pair-b"));
    let mut d = a.cmd(&["serve", "--listen", "quic://127.0.0.1:0"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    let mut lines = std::io::BufReader::new(d.stdout.take().unwrap()).lines().map_while(Result::ok);
    let at = lines.next().unwrap();
    assert!(lines.next().unwrap().ends_with(".sock"), "serve takes clients");
    std::thread::spawn(move || lines.for_each(drop));
    let mut offer = a.cmd(&["pair", "offer"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let mut offered = String::new();
    let mut offer_out = std::io::BufReader::new(offer.stdout.take().unwrap());
    offer_out.read_line(&mut offered).unwrap();
    std::thread::spawn(move || offer_out.lines().for_each(drop));
    let mut join = b.cmd(&["--dial", &at, "pair", "join", offered.trim()]).stdout(Stdio::piped()).spawn().unwrap();
    let mut out = std::io::BufReader::new(join.stdout.take().unwrap()).lines().map_while(Result::ok);
    writeln!(offer.stdin.take().unwrap(), "{}", out.next().unwrap()).unwrap();
    assert!(offer.wait().unwrap().success(), "the offer ends with the node paired");
    out.for_each(drop);
    assert!(join.wait().unwrap().success());
    assert_eq!(a.ok(&["node", "ls"]).lines().count(), 2);
    assert!(stop(&mut d, "TERM"));
}
