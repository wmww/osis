#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
//! The `osis` binary run in-process (notes/cli.md Tests, default tests; one test spawns `serve`): commands over memory and
//! temp-dir stores, exit codes per error category, `--json`, `write` scripts, named
//! keys with a schema. No network, no sleeps.

use clap::CommandFactory;
use osis::{MemStore, Store};
use osis_cli::args::Cli;
use osis_cli::{Io, run};
use std::path::PathBuf;

struct Out {
    code: i32,
    out: String,
    err: String,
}

impl Out {
    fn line(&self) -> &str {
        self.out.trim_end()
    }
}

/// One store; every call is one invocation, with `pre` before its arguments.
struct S {
    sel: Store,
    pre: Vec<String>,
}

impl S {
    fn mem() -> S {
        let s = S { sel: Store::Memory(MemStore::new()), pre: Vec::new() };
        assert_eq!(s.ok(&["init"]).code, 0);
        s
    }

    /// The store directory `d`, not created.
    fn dir(d: &std::path::Path) -> S {
        S { sel: Store::Dir(d.to_path_buf()), pre: Vec::new() }
    }

    fn call(&self, args: &[&str], stdin: &str) -> Out {
        let (mut o, mut e) = (Vec::new(), Vec::new());
        let mut i = stdin.as_bytes();
        let code = run(["osis", "--no-lan"].into_iter().chain(self.pre.iter().map(String::as_str)).chain(args.iter().copied()), Some(self.sel.clone()), Io { stdin: &mut i, stdout: &mut o, stderr: &mut e, tty: false });
        Out { code, out: String::from_utf8(o).unwrap(), err: String::from_utf8(e).unwrap() }
    }

    fn ok(&self, args: &[&str]) -> Out {
        let o = self.call(args, "");
        assert_eq!(o.code, 0, "{args:?}: {}", o.err);
        o
    }

    fn code(&self, args: &[&str]) -> i32 {
        self.call(args, "").code
    }

    /// This store's account.
    fn me(&self) -> String {
        self.ok(&["whoami"]).out.lines().find_map(|l| l.strip_prefix("me\t")).unwrap().to_string()
    }

    fn node(&self) -> String {
        self.ok(&["whoami"]).out.lines().find_map(|l| l.strip_prefix("node\t")).unwrap().to_string()
    }

    fn thing(&self) -> String {
        self.ok(&["create", "t:made.0", "true"]).line().to_string()
    }

    /// A thing whose setting (`retention^.0`, written in its creating commit) keeps every
    /// aspect's history for good.
    fn kept_thing(&self) -> String {
        let keep = "{history: #some(#keep({until: #some(9223372036854775807), after: #none})), expires: #none, final: false, purge_on_replace: false}";
        let setting = format!("{{rules: {{}}, retain: false, default: #some({keep}), history_holds_targets: false}}");
        self.ok(&["create", "t:made.0", "true", "retention^.0", &setting]).line().to_string()
    }
}

/// A test's own directory under the target's tmp, absent at first and removed when dropped (also
/// when the test fails).
pub(crate) struct Tmp(PathBuf);

impl std::ops::Deref for Tmp {
    type Target = std::path::Path;
    fn deref(&self) -> &std::path::Path {
        &self.0
    }
}

impl AsRef<std::path::Path> for Tmp {
    fn as_ref(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn tmp(name: &str) -> Tmp {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("osis-cli-{name}-{}", std::process::id()));
    Tmp(d)
}

// notes/cli.md Tests: argument parsing for every command (clap's debug_assert).
#[test]
fn command_tree_is_consistent_plan_cli_tests() {
    Cli::command().debug_assert();
}

// CLI Things and aspects: create, get, set, replace, rm, show, aspects, delete.
#[test]
fn things_and_aspects_plan_cli_4() {
    let s = S::mem();
    let t = s.ok(&["create", "note:title.0", "\"hi\"", "note:n.0", "3", "note:neg.0", "-3"]).line().to_string();
    assert_eq!(s.ok(&["get", &t, "note:neg.0"]).line(), "-3");
    assert!(t.starts_with("osis://"));
    assert_eq!(s.ok(&["get", &t, "note:title.0"]).line(), "\"hi\"");
    s.ok(&["set", &t, "note:m.0", "{\"a\": [1, 2.5], 1: #{h'00'}}"]);
    assert_eq!(s.ok(&["get", &t, "note:m.0"]).line(), "{1: #{h'00'}, \"a\": [1, 2.5]}");
    assert_eq!(s.ok(&["get", &t, "note:m.0", "[\"a\"]"]).line(), "[1, 2.5]");
    assert_eq!(s.ok(&["get", &t, "note:m.0", "[1]"]).line(), "#{h'00'}");
    s.ok(&["set", &t, "note:m.0", "[\"b\"]", "true"]);
    assert_eq!(s.ok(&["get", &t, "note:m.0", "[\"b\"]"]).line(), "true");
    s.ok(&["rm", &t, "note:m.0", "[\"b\"]"]);
    assert_eq!(s.code(&["get", &t, "note:m.0", "[\"b\"]"]), 3);
    s.ok(&["overwrite", &t, "note:n.0", "4"]);
    assert_eq!(s.ok(&["get", &t, "note:n.0"]).line(), "4");
    // --purge-by names who may purge the write besides admins
    s.ok(&["set", "--purge-by", "writer", &t, "note:n.0", "5"]);
    assert_eq!(s.code(&["set", "--purge-by", "nobody", &t, "note:n.0", "6"]), 2);
    assert_eq!(s.ok(&["get", &t, "note:n.0"]).line(), "5");
    let aks = s.ok(&["aspects", &t]).out;
    assert!(aks.contains("note:title.0") && aks.contains("created.0"), "{aks}");
    let show = s.ok(&["show", &t]).out;
    assert!(show.contains("note:title.0\t\"hi\"") && show.contains("role\tadmin") && show.contains("created.0\t{admin: weak(osis://"), "{show}");
    s.ok(&["rm", &t, "note:title.0"]);
    assert_eq!(s.code(&["get", &t, "note:title.0"]), 3);
    // notes/api.md Large values: a value written from stdin streams back raw; its length reads
    // without materializing
    let big = "x".repeat(300_000);
    assert_eq!(s.call(&["set", &t, "a:doc.0", "--stream"], &big).code, 0);
    assert_eq!(s.ok(&["get", &t, "a:doc.0", "--len"]).line(), "300000");
    assert_eq!(s.ok(&["--json", "get", &t, "a:doc.0", "--len"]).line(), "{\"len\":300000}");
    let o = s.ok(&["get", &t, "a:doc.0", "--stream"]);
    assert!(o.out.as_bytes() == big.as_bytes(), "untyped: stored as a blob, streamed raw");
    assert_eq!(s.code(&["get", &t, "a:none.0", "--len"]), 3);
    // `backlinks T`: the things whose values reference T, one `tid aspect` line each
    let a = s.thing();
    let before = s.ok(&["backlinks", &t]).out;
    s.ok(&["set", &a, "note:link.0", &format!("weak({t})")]);
    let out = s.ok(&["backlinks", &t]).out;
    assert!(out.lines().count() == before.lines().count() + 1 && out.contains(&format!("{a} note:link.0\n")), "{out}");
    assert!(s.ok(&["--json", "backlinks", &t]).line().contains(&format!("{{\"tid\":\"{a}\",\"ak\":\"note:link.0\"}}")));
}

// notes/cli.md Exit codes: exit codes by error category.
#[test]
fn exit_codes_plan_cli_6() {
    let s = S::mem();
    let t = s.thing();
    // 2: usage, unparsable argument
    assert_eq!(s.code(&["get"]), 2);
    assert_eq!(s.code(&["set", &t, "a:b.0", "{oops"]), 2);
    assert_eq!(s.code(&["get", "not-a-tid", "a:b.0"]), 2);
    // 3: absent, unknown thing; a failure always says why
    let o = s.call(&["get", &t, "a:b.0"], "");
    assert_eq!((o.code, o.err.trim_end()), (3, format!("error: absent: a:b.0 of {t}").as_str()));
    let other = "osis://AAAAAAAAAAAAAAAAAAAA";
    assert_eq!(s.code(&["set", other, "a:b.0", "1"]), 3);
    // 7: invalid (role-class aspects are written only through sharing calls)
    assert_eq!(s.code(&["set", &t, "roles.0", "{}"]), 7);
    // 8: store missing
    let d = tmp("missing");
    assert_eq!(S::dir(&d).code(&["whoami"]), 8);
    // a secret is read from `@FILE` or `-` (a link need not sit in argv)
    let o = s.call(&["link", "redeem", "@/nonexistent/link"], "");
    assert_eq!(o.code, 2, "{}", o.err);
    assert!(o.err.contains("/nonexistent/link"), "{}", o.err);
    assert_eq!(s.code(&["link", "redeem", "x"]), 7, "malformed link");
}

// notes/cli.md Design: one process at a time; a second opener fails with exit 8.
#[test]
fn store_dir_init_lock_plan_cli_2() {
    let d = tmp("lock");
    let s = S::dir(&d);
    assert!(s.ok(&["init"]).out.starts_with("me\tosis://"));
    // spec/crypto.md, Deleted stays deleted (local keys): the store directory, its node and its
    // root key are the owner's only
    #[cfg(unix)]
    for (p, m) in [(d.to_path_buf(), 0o700), (d.join("db.redb"), 0o600), (d.join("root"), 0o600)] {
        let mode = std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&p).unwrap().permissions());
        assert_eq!(mode & 0o777, m, "{}", p.display());
    }
    assert_eq!(s.code(&["init"]), 8, "refuses a non-empty store");
    let t = s.thing();
    assert_eq!(s.ok(&["get", &t, "t:made.0"]).out, "true\n");
    let held = osis::internals::open(osis::internals::Opening::dir(&*d)).unwrap();
    let o = s.call(&["whoami"], "");
    assert!(o.code == 8 && o.err.contains("store in use"), "{}", o.err);
    drop(held);
    s.ok(&["whoami"]);
}

// notes/cli.md Design (daemon), notes/client-port.md §0 (a main session is the node), notes/dogfood.md
// Through the daemon: beside a node serving the store's socket, every command the dogfood runs
// works there as on the store itself (none refused, as `Unsupported` would be): reads, writes,
// holds, chat read and watch (listings and a commit listener), contact link, profile and add
// (a row that waits), sync, notifications, sharing (grant, set-role, chat add, kick, link, relay (a wait
// timing out) and join, link ls), clients, pairing and nodes.
#[test]
fn commands_run_through_the_daemon_plan_cli() {
    let d = tmp("daemon");
    let s = S::dir(&d);
    let ok = |args: &[&str]| s.ok(args).out;
    // a relay's grant on a link's K, which any node may hold, with no peer: it runs to the
    // timeout (notes/cli.md Delivering commands); reaching the daemon is outside that bound
    let waits = |args: &[&str]| {
        let o = s.call(&[&["--timeout", "1s"][..], args].concat(), "");
        assert_eq!(o.code, 6, "{args:?}: {}", o.err);
        o.out
    };
    ok(&["init"]);
    let c = ok(&["chat", "create", "--name", "room"]).trim().to_string();
    let one = ok(&["chat", "post", &c, "one"]).trim().to_string();
    let mut o = osis::internals::Opening::dir(&*d);
    o.runtime = osis::Runtime::Own;
    o.app.internals.no_listen = true;
    let held = osis::internals::open(o).unwrap();
    held.listen(&[osis::socket_url(&d).unwrap()]).unwrap();
    assert_eq!(s.code(&["inspect", "thing", "me"]), 8, "inspect holds the store itself");
    assert_eq!(s.node(), held.node().to_uri(), "the node itself");
    // reaching the daemon is reaching this node: no `--timeout`, however short, bounds it
    assert_eq!(s.code(&["--timeout", "1ms", "whoami"]), 0);
    ok(&["status"]);
    let t = ok(&["create", "--admin", "me", "t:made.0", "true"]).trim().to_string();
    assert_eq!(ok(&["get", &t, "t:made.0"]).trim(), "true");
    ok(&["unhold", &t]);
    ok(&["hold", &t]);
    assert!(held.holds(held.node(), osis::Tid::parse(&t).unwrap()).unwrap());
    let read = ok(&["chat", "read", &c]);
    assert!(read.contains(&format!("{one} ")) && read.contains(": one"), "{read}");
    let cursor = read.lines().last().unwrap().strip_prefix("cursor ").unwrap().to_string();
    let two = ok(&["chat", "post", &c, "two"]).trim().to_string();
    let after = ok(&["chat", "read", &c, "--after", &cursor]);
    assert!(after.contains(&format!("{two} ")) && !after.contains(": one"), "{after}");
    let watched = ok(&["chat", "watch", &c, "--after", &cursor, "--count", "1", "--timeout", "60s"]);
    assert!(watched.contains(": two"), "{watched}");
    // a one-node account's chat: nothing of it is held by another node (spec/sync-status.md §3)
    ok(&["sync", "--thing", &c, "--timeout", "60s"]);
    // a contact link names this node as where to find the profile: it waits for no other node
    let link = ok(&["contact", "link"]).trim().to_string();
    let acc = osis_account::Account::of(&held).unwrap().unwrap().realm();
    assert!(link.starts_with("osis://link/"), "{link}");
    assert_eq!(ok(&["contact", "profile"]).trim(), acc.profile(&held).unwrap().unwrap().to_uri());
    assert_eq!(ok(&["contact", "add", &link, "--timeout", "60s"]).trim(), acc.thing().to_uri());
    ok(&["notifications"]);
    // sharing, to a holder no other node holds, so a grant waits for nothing: this node's thing
    let x = s.node();
    ok(&["grant", &t, &x, "read"]);
    ok(&["set-role", &t, &x, "write"]);
    assert!(ok(&["grants", &t]).contains(&format!("{x} write")));
    ok(&["chat", "add", &c, &x]);
    assert!(ok(&["grants", &c]).contains(&format!("{x} write")));
    // a kick of one who is no participant removes nothing; a client's thing has keys here
    let y = ok(&["clients", "add"]).split_whitespace().next().unwrap().to_string();
    assert!(ok(&["clients", "ls"]).contains(&y));
    ok(&["chat", "kick", &c, &y]);
    let link = ok(&["chat", "link", &c]).trim().to_string();
    let k = ok(&["link", "ls", &c]).split_whitespace().next().unwrap().to_string();
    waits(&["chat", "relay", &c, &x]);
    assert!(ok(&["grants", &k]).contains(&format!("{x} sync")), "relay grants sync on the link's K");
    assert_eq!(ok(&["chat", "join", &link]).trim(), c, "the chat its own link names");
    // pairing: the offer printed, the new node's request read back, the node printed once it came
    pair_through(&s, &held, &d);
    assert_eq!(ok(&["node", "ls"]).lines().count(), 2, "the paired node");
    // a removal's role change is set-role's, above: here a thing that is no node of the account
    ok(&["node", "rm", &y]);
    drop(held);
}

/// `pair offer` on `s`, run by `held`, answered by a fresh store's `osis_account::pair` in this
/// process: the offer read from its output, the request given on its stdin; the new node dials
/// `held` at a loopback address and finishes.
fn pair_through(s: &S, held: &osis::Osis, d: &std::path::Path) {
    // one call names every listener: the daemon's socket stays
    let sock = osis::socket_url(d).unwrap();
    let mut at = held.listen(&[sock.clone(), "peer://127.0.0.1:0".parse().unwrap()]).unwrap();
    at.retain(|a| a.url() != sock);
    let (mut out_r, out_w) = std::io::pipe().unwrap();
    let (in_r, mut in_w) = std::io::pipe().unwrap();
    std::thread::scope(|sc| {
        let run = sc.spawn(move || {
            let (mut out_w, mut e) = (out_w, Vec::new());
            let mut i = std::io::BufReader::new(in_r);
            let args = ["osis", "--no-lan", "--timeout", "60s", "pair", "offer"];
            (run(args, Some(s.sel.clone()), Io { stdin: &mut i, stdout: &mut out_w, stderr: &mut e, tty: false }), String::from_utf8(e).unwrap())
        });
        let mut offer = String::new();
        let mut r = std::io::BufReader::new(&mut out_r);
        std::io::BufRead::read_line(&mut r, &mut offer).unwrap();
        let mut joined = None;
        if let Ok(offer) = offer.trim().parse() {
            let joiner = Store::Dir(d.with_extension("joiner"));
            let mut cfg = osis::Config::default();
            cfg.app.internals.no_listen = true;
            cfg.lan = osis::Lan::Off;
            cfg.dial = at;
            cfg.runtime = osis::Runtime::Own;
            let join = osis_account::pair(joiner, &offer, cfg).unwrap();
            std::io::Write::write_all(&mut in_w, format!("{}\n", join.request()).as_bytes()).unwrap();
            joined = Some(block_on(join.finish()).unwrap().0);
        }
        drop(in_w);
        let mut rest = String::new();
        std::io::Read::read_to_string(&mut r, &mut rest).unwrap();
        let (code, err) = run.join().unwrap();
        assert_eq!(code, 0, "pair offer: {offer}{err}");
        let joined = joined.unwrap();
        assert_eq!(rest.trim(), joined.node().to_uri(), "the new node, once it came");
        assert!(matches!(joined.close().unwrap(), osis::Close::Closed));
    });
    let _ = std::fs::remove_dir_all(d.with_extension("joiner"));
}

/// Runs `f` to its end on this thread.
fn block_on<T>(f: impl std::future::Future<Output = T>) -> T {
    struct Unpark(std::thread::Thread);
    impl std::task::Wake for Unpark {
        fn wake(self: std::sync::Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = std::sync::Arc::new(Unpark(std::thread::current())).into();
    let mut f = std::pin::pin!(f);
    loop {
        if let std::task::Poll::Ready(r) = f.as_mut().poll(&mut std::task::Context::from_waker(&waker)) {
            return r;
        }
        std::thread::park();
    }
}

// notes/cli.md JSON mapping: --json output carries tids under their API names.
#[test]
fn json_output_plan_cli_5() {
    let s = S::mem();
    let o = s.ok(&["--json", "create", "a:b.0", "1.5"]);
    assert!(o.out.starts_with("{\"commit\":\"") && o.out.contains("\"tid\":\"osis://"), "{}", o.out);
    let t = o.out.split("\"tid\":\"").nth(1).unwrap().split('"').next().unwrap().to_string();
    assert_eq!(s.ok(&["--json", "get", &t, "a:b.0"]).line(), "1.5");
    let w = s.ok(&["--json", "whoami"]).out;
    assert!(w.contains("\"me\":\"osis://") && w.contains("\"node\":\"osis://"), "{w}");
    let e = s.call(&["--json", "get", &t, "a:b.0", ".x"], "");
    assert_eq!(e.code, 2);
    assert!(e.err.contains("\"kind\":\"Usage\""), "{}", e.err);
}

// CLI write: one Write, one commit; a failing line commits nothing.
#[test]
fn write_script_atomic_plan_cli_4() {
    let s = S::mem();
    let script = "# a note with a tag\ncreate --as n note:title.0 \"a b\"\nset $n note:tags.0 #{\"x\"}\nset $n note:m.0 [\"k\"] [weak($n), weak(me)]\n";
    let o = s.call(&["write"], script);
    assert_eq!(o.code, 0, "{}", o.err);
    let mut lines = o.out.lines();
    let commit = lines.next().unwrap();
    assert_eq!(commit.len(), 64);
    let n = lines.next().unwrap().strip_prefix("n\t").unwrap().to_string();
    assert_eq!(s.ok(&["get", &n, "note:title.0"]).line(), "\"a b\"");
    assert_eq!(s.ok(&["get", &n, "note:m.0", "[\"k\"]"]).line(), format!("[weak({n}), weak({})]", s.me()));
    // the third line fails: nothing of the script is committed
    let bad = format!("create --as x a:b.0 1\nset {n} a:c.0 2\nset osis://AAAAAAAAAAAAAAAAAAAA a:b.0 1\n");
    let o = s.call(&["write"], &bad);
    assert_eq!(o.code, 3, "{}", o.err);
    assert_eq!(s.code(&["get", &n, "a:c.0"]), 3);
    // a script parse error is usage, reported once
    let o = s.call(&["write"], "frobnicate x\n");
    assert_eq!(o.code, 2);
    assert!(o.err.starts_with("error: line 1: ") && o.err.matches("error:").count() == 1, "{}", o.err);
}

// notes/cli.md Paths: `[n]` on an untyped position. Reads index a saved list; writes never turn
// an index into a map key: a saved untyped list or an aspect written earlier in the same commit
// (whose pending state is invisible) is an error, and nothing is committed.
#[test]
fn untyped_index_paths_notes_cli() {
    let s = S::mem();
    let t = s.ok(&["create", "x:l.0", "[10, 20]", "x:m.0", "{1: \"a\"}"]).line().to_string();
    assert_eq!(s.ok(&["get", &t, "x:l.0", "[1]"]).line(), "20");
    let o = s.call(&["set", &t, "x:l.0", "[0]", "5"], "");
    assert_eq!(o.code, 2, "{}", o.err);
    assert!(o.err.contains("untyped list"), "{}", o.err);
    assert_eq!(s.code(&["rm", &t, "x:l.0", "[0]"]), 2);
    assert_eq!(s.ok(&["get", &t, "x:l.0"]).line(), "[10, 20]");
    // a map key on a saved untyped map is fine
    s.ok(&["set", &t, "x:m.0", "[1]", "\"b\""]);
    assert_eq!(s.ok(&["get", &t, "x:m.0"]).line(), "{1: \"b\"}");
    // in a script, an aspect written by an earlier line cannot be resolved against saved state
    let before = s.ok(&["writes", "--thing", &t]).out;
    let o = s.call(&["write"], &format!("set {t} x:m.0 {{1: \"c\"}}\nset {t} x:m.0 [1] \"d\"\n"));
    assert_eq!(o.code, 2, "{}", o.err);
    assert!(o.err.contains("line 2") && o.err.contains("earlier in this script"), "{}", o.err);
    let o = s.call(&["write"], "create --as a x:l.0 [1, 2]\nset $a x:l.0 [0] 5\n");
    assert_eq!(o.code, 2, "{}", o.err);
    assert_eq!(s.ok(&["writes", "--thing", &t]).out, before);
    // notes/api.md Large values: `[0]` needs the value to tell list from map: past the limit it
    // fails `TooLarge`, and never reads as absent
    let t = s.ok(&["create", "t:l.0", "[\"a long enough string\"]"]).line().to_string();
    assert_eq!(s.ok(&["get", &t, "t:l.0", "[0]"]).line(), "\"a long enough string\"");
    assert_eq!(s.code(&["--limit", "4", "get", &t, "t:l.0", "[0]"]), 5);
}

// notes/cli.md Design `--timeout` parses (`0` is no timeout: `deadline_never_overflows_plan_cli_2`); a wait past it exits 6.
#[test]
fn timeout_zero_plan_cli_2() {
    let s = S::mem();
    assert_eq!(s.code(&["--timeout", "5x", "wait"]), 2);
    // a wait past its `--timeout`: a thing never known here is never synced here
    let never = S::mem().thing();
    let o = s.call(&["--timeout", "1ms", "sync", "--thing", &never], "");
    assert_eq!(o.code, 6, "{}", o.err);
}

/// The commit id in a line `writes` or `fired` prints (its place `TS/ID` first).
fn id_of(line: &str) -> &str {
    line.split(' ').next().unwrap().split('/').nth(1).unwrap()
}

// CLI Commits and undo: a listing's filters, undo, redo, revert.
#[test]
fn commits_undo_redo_plan_cli_4() {
    // an undo writes back a replaced value only from kept history (spec/history.md §14): the
    // thing's setting keeps it
    let d = tmp("undo");
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("kept.osis");
    std::fs::write(&f, "revision 1;\naspect a:x.0: int;\n").unwrap();
    let mut s = S::mem();
    s.pre = vec!["--schema".into(), f.to_str().unwrap().into()];
    let t = s.kept_thing();
    s.ok(&["set", &t, "a:x.0", "1"]);
    s.ok(&["set", &t, "a:x.0", "2"]);
    let h = s.ok(&["writes", "--thing", &t]).out;
    // its creation and the two writes
    assert_eq!(h.lines().count(), 3, "{h}");
    assert_eq!(h.lines().filter(|l| l.contains(" content in-effect ")).count(), 3, "{h}");
    assert_eq!(s.ok(&["writes", "--thing", &t, "--next", "redo"]).out, "");
    let next = s.ok(&["writes", "--thing", &t, "--next", "undo"]).out;
    assert_eq!(next.lines().count(), 1, "{next}");
    s.ok(&["undo", "--thing", &t]);
    assert_eq!(s.ok(&["get", &t, "a:x.0"]).line(), "1");
    let undone = s.ok(&["writes", "--thing", &t, "--in-effect", "false"]).out;
    let undone = id_of(&undone);
    assert_eq!(id_of(&next), undone, "undo reverted what --next undo listed");
    assert_eq!(s.code(&["writes", "--next", "undo"]), 2, "--next needs a scope");
    assert_eq!(s.code(&["writes", "--thing", &t, "--next", "nope"]), 2);
    let rev = s.ok(&["writes", "--thing", &t, "--reverts", undone]).out;
    assert_eq!(rev.lines().count(), 1, "{rev}");
    assert!(rev.contains(" revert in-effect reverts="), "{rev}");
    s.ok(&["redo", "--aspect", &t, "a:x.0"]);
    assert_eq!(s.ok(&["get", &t, "a:x.0"]).line(), "2");
    assert_eq!(s.ok(&["writes", "--thing", &t, "--kind", "revert"]).out.lines().count(), 2);
    let newest = s.ok(&["writes", "--thing", &t, "--max", "1"]).out;
    let pos = newest.split(' ').next().unwrap();
    assert_eq!(s.ok(&["writes", "--thing", &t, "--before", pos]).out.lines().count(), 4);
    s.ok(&["revert", id_of(&newest)]);
    assert_eq!(s.ok(&["get", &t, "a:x.0"]).line(), "1");
    assert_eq!(s.code(&["writes", "--thing", &t, "--kind", "nope"]), 2);
    s.ok(&["set", &t, "a:x.0", "3"]);
    assert_eq!(s.code(&["redo", "--thing", &t]), 3, "nothing to redo after a new change");
    // without a setting no write is undone, a first set included
    let t = s.thing();
    s.ok(&["set", &t, "a:x.0", "1"]);
    assert_eq!(s.code(&["undo", "--aspect", &t, "a:x.0"]), 1, "NotUndoable");
    s.ok(&["set", &t, "a:x.0", "2"]);
    assert_eq!(s.code(&["undo", "--aspect", &t, "a:x.0"]), 1, "NotUndoable");
    assert_eq!(s.ok(&["get", &t, "a:x.0"]).line(), "2");
}

// CLI Sharing and roles, Sync, Identity and nodes: the local half of the
// sharing commands on one store (nobody to dial): links, contact links, nodes, grants by error
// category, status. A link names this node and waits for no other (notes/cli.md
// Delivering commands); a grant whose thing any node may hold runs to `--timeout` on a node alone,
// saying no such node is connected.
#[test]
fn sharing_commands_local_plan_cli_4() {
    let s = S::mem();
    // minted with the account as admin, its one holder
    let g = s.thing();
    let grants = s.ok(&["grants", &g]).out;
    let account = grants.strip_suffix(" admin -\n").expect("the account alone").to_string();
    assert_eq!(account, s.me(), "me: the account");
    assert_ne!(account, s.node(), "the account is not the node");
    assert_eq!(s.ok(&["node", "ls"]).line(), format!("{} admin", s.node()), "this node alone, an admin node");
    // spec/links.md §1 Link: `make_link` works on every node; the link names this node
    let l = s.thing();
    let o = s.call(&["--timeout", "10ms", "link", "make", &l, "write", "--single-use"], "");
    assert_eq!(o.code, 0, "{}", o.err);
    assert!(o.line().starts_with("osis://link/"), "{}", o.out);
    assert!(s.ok(&["--json", "link", "ls", &l]).line().contains("\"single_use\":true"));
    let o = s.call(&["--timeout", "10ms", "link", "make", &l, "read", "--until", "1900000000000"], "");
    assert_eq!(o.code, 0, "{}", o.err);
    assert!(s.ok(&["--raw", "link", "ls", &l]).out.lines().any(|x| x.contains(" read 1900000000000 - ")), "a link's expiry is listed");
    let o = s.call(&["--timeout", "10ms", "contact", "link"], "");
    assert!(o.code == 0 && o.line().starts_with("osis://link/"), "{}", o.err);
    // the public, granted, may hold L at any node: none is connected, and the grant says so
    let o = s.call(&["--timeout", "10ms", "grant", &l, "public", "read"], "");
    assert!(o.code == 6 && o.err.contains("no node that may hold it is connected"), "{}", o.err);
    let o = s.call(&["--timeout", "10ms", "link", "locator", &l], "");
    assert!(o.code == 0 && o.line().starts_with("osis://link/"), "{}", o.err);
    let stranger = S::mem().me();
    assert_eq!(s.code(&["grant", &g, &stranger, "read"]), 3, "keys unknown: add a contact first");
    // `chat relay` (notes/dogfood.md) grants as `grant` does
    let c = s.ok(&["chat", "create"]).line().to_string();
    assert_eq!(s.code(&["chat", "relay", &c, &stranger]), 3, "keys unknown: add a contact first");
    assert_eq!(s.code(&["node", "rm", &stranger]), 0, "no node of this account: nothing to do");
    assert_eq!(s.code(&["grant", &g, "me", "superuser"]), 2);
    // `--reads` (`osis::Reads`): from-now or all; all, or none given, keeps the grant reading everything
    assert_eq!(s.code(&["grant", &g, "me", "admin", "--reads", "sometimes"]), 2);
    assert_eq!(s.code(&["grant", &g, "me", "admin", "--reads", "all"]), 0);
    assert!(!s.ok(&["grants", &g]).out.contains("from-now"));
    let st = s.ok(&["--json", "status"]).line().to_string();
    assert!(st.starts_with("{\"things\":[") && st.ends_with("\"connected\":0}"), "{st}");
    assert_eq!(s.ok(&["status"]).out.lines().next(), Some("connected 0"));
    // CLI `source T`: shows where T's sync unit's calls go
    assert_eq!(s.ok(&["source", &g]).out, "local\n");
    assert_eq!(s.ok(&["--json", "source", &g]).line(), "{\"source\":\"local\"}");
    // notes/api.md (The last admin), notes/cli.md Exit codes: `leave` leaves as me,
    // the account, g's only admin
    let o = s.call(&["leave", &g], "");
    assert_eq!(o.code, 7, "{}", o.err);
    assert!(o.err.contains("no admin"), "{}", o.err);
    let o = s.call(&["leave", &g, "--leave-adminless"], "");
    assert_eq!(o.code, 0, "{}", o.err);
}

// CLI Watching: initial value first, printed but not counted by
// --count (no other node writes here, so --count 1 meets the timeout, which counts from once
// the initial values are printed, so 1ms is enough on any load); `grants --watch` alike.
#[test]
fn watch_initial_not_counted_plan_cli_4() {
    let s = S::mem();
    let t = s.ok(&["create", "a:b.0", "7"]).line().to_string();
    let o = s.call(&["--timeout", "1ms", "watch", &t, "a:b.0", "--count", "1"], "");
    assert_eq!((o.code, o.line(), o.err.trim()), (6, "initial - - a:b.0 7", "error: timed out after 0 change(s)"));
    let o = s.call(&["--json", "--timeout", "1ms", "watch", &t, "--count", "1"], "");
    assert_eq!(o.code, 6, "{}", o.err);
    // the whole thing: one initial line per present aspect (`a:b.0`, `created.0`: a thing
    // minted with the account as admin), none counted
    assert_eq!(o.out.lines().count(), 2, "{}", o.out);
    assert!(o.out.lines().all(|l| l.contains("\"origin\":\"initial\"")) && o.out.contains("\"value\":7}"), "{}", o.out);
    // a path inside the aspect, as `get` reads it
    s.ok(&["set", &t, "a:m.0", "{\"a\": 1, \"b\": 2}"]);
    let o = s.call(&["--timeout", "1ms", "watch", &t, "a:m.0", "[\"b\"]", "--count", "1"], "");
    assert_eq!((o.code, o.line()), (6, "initial - - a:m.0 2"), "{}", o.err);
    let o = s.call(&["--timeout", "1ms", "grants", "me", "--watch", "--count", "1"], "");
    assert_eq!((o.code, o.out.lines().count(), o.err.trim()), (6, 1, "error: timed out after 0 change(s)"), "{}", o.out);
    assert_eq!(s.ok(&["--json", "retained"]).line(), "[]");
}

const SCHEMA: &str = "revision 1;
type task = struct { title 0: string, done 1: bool, due 2: option<timestamp> };
aspect todo:task.0: task;
aspect todo:list.0: list<task>;
aspect todo:note.0: text;
aspect todo:count.0: counter<int>;
ephemeral signal todo:ping+~0: int;
";

// notes/cli.md Design Honest about names: named forms with a registered schema; --raw numbered.
#[test]
fn named_keys_with_schema_plan_cli_1() {
    let d = tmp("schema");
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("todo.osis");
    std::fs::write(&f, SCHEMA).unwrap();
    let s = S::dir(&d.join("store"));
    let call = |args: &[&str], stdin: &str| {
        let o = s.call(args, stdin);
        (o.code, o.out, o.err)
    };
    assert_eq!(call(&["init"], "").0, 0);
    assert_eq!(call(&["schema", "add", f.to_str().unwrap()], "").0, 0);
    assert!(call(&["schema", "ls"], "").1.contains("todo.osis"));
    let (c, t, e) = call(&["create", "todo:task.0", "{title: \"buy\", done: false, due: #some(2026-01-02T03:04:05Z)}"], "");
    assert_eq!(c, 0, "{e}");
    let t = t.trim();
    assert_eq!(call(&["get", t, "todo:task.0"], "").1, "{title: \"buy\", done: false, due: #some(2026-01-02T03:04:05Z)}\n");
    assert_eq!(call(&["--raw", "get", t, "todo:task.0"], "").1, "{0: \"buy\", 1: false, 2: #1(1767323045000)}\n");
    assert_eq!(call(&["get", t, "todo:task.0", ".due#some"], "").1, "2026-01-02T03:04:05Z\n");
    assert_eq!(call(&["--json", "get", t, "todo:task.0"], "").1, "{\"title\":\"buy\",\"done\":false,\"due\":{\"$case\":\"some\",\"$payload\":1767323045000}}\n");
    // a write is validated against the schema (exit 5) and paths use names
    assert_eq!(call(&["set", t, "todo:task.0", "{title: 1}"], "").0, 5);
    assert_eq!(call(&["set", t, "todo:task.0", ".done", "true"], "").0, 0);
    assert_eq!(call(&["set", t, "todo:task.0", ".due", "#none"], "").0, 0);
    // the thing's retain default is one field of its setting
    let (c, _, e) = call(&["set", t, "retention^.0", "{rules: {}, retain: true, default: #none, history_holds_targets: false}"], "");
    assert_eq!(c, 0, "{e}");
    assert_eq!(call(&["get", t, "retention^.0", ".retain"], "").1, "true\n");
    assert_eq!(call(&["get", t, "todo:task.0"], "").1, "{title: \"buy\", done: true, due: #none}\n");
    // edit: only what changed since --base
    let base = "{title: \"buy\", done: true, due: #none}";
    let (c, _, e) = call(&["edit", t, "todo:task.0", "--base", base], "{title: \"buy milk\", done: true, due: #none}");
    assert_eq!(c, 0, "{e}");
    assert!(call(&["get", t, "todo:task.0"], "").1.contains("\"buy milk\""));
    // typed list ops
    assert_eq!(call(&["set", t, "todo:list.0", "[]"], "").0, 0);
    let (c, _, e) = call(&["op", t, "todo:list.0", "", "splice", "0..0", "{title: \"a\", done: false, due: #none}", "{title: \"b\", done: false, due: #none}"], "");
    assert_eq!(c, 0, "{e}");
    assert_eq!(call(&["get", t, "todo:list.0", "[1].title"], "").1, "\"b\"\n");
    assert_eq!(call(&["op", t, "todo:list.0", "", "splice", "0..1"], "").0, 0);
    assert_eq!(call(&["get", t, "todo:list.0", "[0].title"], "").1, "\"b\"\n");
    // a text position: quoted or bare; no text deletes
    assert_eq!(call(&["set", t, "todo:note.0", "\"hello world\""], "").0, 0);
    assert_eq!(call(&["op", t, "todo:note.0", "", "splice", "0..5", "\"goodbye\""], "").0, 0);
    assert_eq!(call(&["get", t, "todo:note.0"], "").1, "\"goodbye world\"\n");
    assert_eq!(call(&["op", t, "todo:note.0", "", "splice", "0..0", "oh"], "").0, 0);
    assert_eq!(call(&["get", t, "todo:note.0"], "").1, "\"ohgoodbye world\"\n");
    assert_eq!(call(&["op", t, "todo:note.0", "", "splice", "0..2"], "").0, 0);
    assert_eq!(call(&["get", t, "todo:note.0"], "").1, "\"goodbye world\"\n");
    assert_eq!(call(&["op", t, "todo:note.0", "", "splice", "0..0", "a", "b"], "").0, 2, "one text");
    assert_eq!(call(&["op", t, "todo:count.0", "", "contribute", "5"], "").0, 0);
    assert_eq!(call(&["op", t, "todo:count.0", "", "contribute", "-2"], "").0, 0);
    assert_eq!(call(&["get", t, "todo:count.0"], "").1, "3\n");
    // a signal aspect fires and holds nothing; it is not set, nor a value aspect fired
    assert_eq!(call(&["fire", t, "todo:ping+~0", "1"], "").0, 0);
    assert!(call(&["set", t, "todo:ping+~0", "1"], "").2.contains("fire"));
    assert!(call(&["fire", t, "todo:count.0", "1"], "").2.contains("set"));
    assert_eq!(call(&["get", t, "todo:ping+~0"], "").0, 3, "absent");
    assert!(!call(&["aspects", t], "").1.contains("todo:ping+~0"));
    assert_eq!(call(&["schema", "check", f.to_str().unwrap()], "").1, "ok revision 1\n");
    // a schema that does not parse: exit 7
    let bad = d.join("bad.osis");
    std::fs::write(&bad, "schema nonsense").unwrap();
    assert_eq!(call(&["--schema", bad.to_str().unwrap(), "get", t, "todo:task.0"], "").0, 7);
    assert_eq!(call(&["schema", "add", bad.to_str().unwrap()], "").0, 7);
    // with a schema, typed index writes work (untyped ones are refused)
    assert_eq!(call(&["set", t, "todo:list.0", "[0].done", "true"], "").0, 0);
    assert_eq!(call(&["get", t, "todo:list.0", "[0].done"], "").1, "true\n");
    assert_eq!(call(&["schema", "rm", f.to_str().unwrap()], "").0, 0);
    assert_eq!(call(&["get", t, "todo:task.0"], "").1, "{0: \"buy milk\", 1: true, 2: #0}\n");
}

// CLI Inspection (format not stable): runs over the engine.
#[test]
fn inspect_and_diag_plan_cli_4() {
    let s = S::mem();
    let t = s.ok(&["create", "a:b.0", "1"]).line().to_string();
    let o = s.ok(&["inspect", "thing", &t]).out;
    assert!(o.contains("aspect a:b.0 commits=1"), "{o}");
    // notes/api.md Reads: `show` names the creating commit; `now` the clock
    let shown = s.ok(&["show", &t]).out;
    assert!(shown.contains("created\t"), "{shown}");
    assert!(!s.ok(&["now"]).out.trim().is_empty());
    assert!(s.ok(&["inspect", "thing", "me"]).out.contains("\nepochs Some("));
    let id = id_of(&s.ok(&["writes", "--thing", &t]).out).to_string();
    assert!(s.ok(&["inspect", "commit", &id]).out.contains("Header"));
    s.ok(&["notifications"]);
}

// CLI `chat`, notes/chat.md: a local chat through the commands: post and read, the JSON, a cursor, edit (the id stays; kept history in `earlier`), delete, editing off, bad arguments
#[test]
fn chat_commands_plan_cli() {
    let s = S::mem();
    let c = s.ok(&["chat", "create", "--name", "room"]).line().to_string();
    // spec/links.md §1 Link, notes/cli.md Delivering commands: with no peer to dial a chat link
    // is made, waiting for no other node
    let o = s.call(&["--timeout", "10ms", "chat", "link", &c], "");
    assert!(o.code == 0 && o.line().starts_with("osis://link/"), "{}", o.err);
    // an empty chat's cursor is null; given back empty, everything is after it
    assert!(s.ok(&["--json", "chat", "read", &c]).out.contains("\"cursor\":null"));
    let one = s.ok(&["chat", "post", &c, "--from", "ann", "--subject", "head", "body"]).line().to_string();
    assert!(s.ok(&["chat", "read", &c, "--after", ""]).out.contains(&format!("{one} ")));
    assert!(s.ok(&["chat", "watch", &c, "--after", "", "--count", "1", "--timeout", "60s"]).out.contains(&format!("{one} ")));
    let read = s.ok(&["--json", "chat", "read", &c]).out;
    assert!(read.contains(&format!("\"id\":\"{one}\"")) && read.contains("\"name\":\"ann\"") && read.contains("head\\n\\nbody") && read.contains("\"reply_to\":null") && read.contains("\"edited\":false"), "{read}");
    let last = read.lines().last().unwrap();
    let cursor = &last[last.find("\"cursor\":\"").unwrap() + 10..];
    let cursor = &cursor[..cursor.find('"').unwrap()];
    let two = s.ok(&["chat", "post", &c, "--reply-to", &one, "two"]).line().to_string();
    let after = s.ok(&["chat", "read", &c, "--after", cursor]).out;
    assert!(after.contains(&format!("(to {one}): two")) && !after.contains("body"), "{after}");
    assert_eq!(s.ok(&["chat", "read", &c, "--max", "1"]).out.lines().count(), 2, "a message and the cursor");
    assert!(s.ok(&["chat", "read", &c, "--before", &two]).out.contains(": head"));
    assert_eq!(s.ok(&["chat", "edit", &c, &two, "two!"]).line(), two, "the message keeps its id");
    let read = s.ok(&["chat", "read", &c]).out;
    assert!(read.contains(&format!("{two} ")) && read.contains(&format!("(to {one}) (edited): two!")), "{read}");
    assert!(s.ok(&["--json", "chat", "read", &c]).out.contains("\"earlier\":[]"), "edits purge the old text");
    // an edit arrives after the cursor as its message again
    let cursor2 = s.ok(&["chat", "read", &c]).out.lines().last().unwrap().strip_prefix("cursor ").unwrap().to_string();
    s.ok(&["chat", "edit", &c, &two, "two!!"]);
    let again = s.ok(&["chat", "read", &c, "--after", &cursor2]).out;
    assert!(again.contains(&format!("{two} ")) && again.contains("two!!") && again.lines().count() == 2, "{again}");
    s.ok(&["chat", "delete", &c, &one]);
    // the deleting node, as its commits are signed and authored
    let me = s.node();
    assert!(s.ok(&["chat", "read", &c]).out.contains(&format!("<deleted by {me}>")));
    assert!(s.ok(&["--json", "chat", "read", &c]).out.contains(&format!("\"deleted_by\":\"{me}\"")));
    assert_ne!(s.code(&["chat", "resend", &c, &two]), 0, "delivered: nothing to send again");
    assert!(s.ok(&["chat", "participants", &c]).out.contains("Admin"));
    assert_ne!(s.code(&["chat", "create", "--purge-by", "x"]), 0);
    assert_eq!(s.code(&["chat", "edit", &c, "not/an/id", "x"]), 2, "an unparsable id is a usage error");
    // keep: earlier versions in `earlier`, newest first; off: refused
    let k = s.ok(&["chat", "create", "--edit", "keep"]).line().to_string();
    let m = s.ok(&["chat", "post", &k, "one"]).line().to_string();
    s.ok(&["chat", "edit", &k, &m, "two"]);
    s.ok(&["chat", "edit", &k, &m, "three"]);
    let read = s.ok(&["--json", "chat", "read", &k]).out;
    assert!(read.contains("\"text\":\"three\"") && read.contains("\"earlier\":[\"two\",\"one\"]"), "{read}");
    let off = s.ok(&["chat", "create", "--edit", "off"]).line().to_string();
    let m = s.ok(&["chat", "post", &off, "fixed"]).line().to_string();
    assert_ne!(s.code(&["chat", "edit", &off, &m, "x"]), 0, "editing off");
    assert!(s.ok(&["chat", "read", &off]).out.contains(": fixed"));
}

// CLI `clients`, notes/client-port.md §3: `add` prints the thing and the secret once (only the hash stays), `ls` lists them, `rotate` prints a new secret, `rm` removes (again: exit 3); an until not in the future is refused; `--node` needs `--client-secret` and a readable secret file
#[test]
fn clients_commands_plan_cli() {
    let s = S::mem();
    let add = s.ok(&["clients", "add", "--until", "1900000000000"]);
    let (thing, secret) = add.line().split_once(' ').unwrap();
    assert_eq!(secret.len(), 64);
    assert_eq!(s.ok(&["clients", "ls"]).out, format!("{thing} 2030-03-17T17:46:40Z\n"));
    assert!(s.ok(&["--json", "clients", "ls"]).out.contains("1900000000000"));
    let rotated = s.ok(&["clients", "rotate", thing]).line().to_string();
    assert_eq!(rotated.len(), 64);
    assert_ne!(rotated, secret);
    assert_ne!(s.code(&["clients", "add", "--until", "1"]), 0);
    s.ok(&["clients", "rm", thing]);
    assert_eq!(s.ok(&["clients", "ls"]).out, "");
    assert_eq!(s.code(&["clients", "rm", thing]), 3);
    assert_eq!(s.code(&["clients", "rotate", thing]), 7);
    // thin arguments
    assert_eq!(s.code(&["--node", "quic://127.0.0.1:1#00", "whoami"]), 2);
    assert_eq!(s.code(&["--client-secret", "/nonexistent", "whoami"]), 2);
    let d = tmp("thin");
    std::fs::create_dir_all(&d).unwrap();
    let bad = d.join("bad");
    std::fs::write(&bad, "xyz").unwrap();
    let k = "00".repeat(32);
    let addr = format!("quic://127.0.0.1:1#{k}");
    assert_eq!(s.code(&["--node", &addr, "--client-secret", bad.to_str().unwrap(), "whoami"]), 2);
    assert_eq!(s.code(&["--node", &addr, "--client-secret", "/nonexistent", "whoami"]), 8);
    assert_eq!(s.code(&["--node", &addr, "--client-secret", bad.to_str().unwrap(), "inspect", "thing", "me"]), 2);
}

// notes/cli.md Design (daemon), notes/client-port.md §5: a socket directory another user made first (here: one of the wrong mode) does not stop `serve`: it warns and serves without the client socket; with a good one, its first line is the socket's URL (the one test here that runs the binary)
#[test]
fn serve_survives_a_bad_socket_dir() {
    use std::io::BufRead;
    use std::os::unix::fs::PermissionsExt;
    let d = tmp("badsockdir");
    let ds = d.to_str().unwrap();
    S::dir(&d).ok(&["init"]);
    let xdg = tmp("badsockdir-xdg");
    std::fs::create_dir_all(xdg.join("osis")).unwrap();
    std::fs::set_permissions(xdg.join("osis"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_osis")).env("XDG_RUNTIME_DIR", &*xdg).args(["--no-lan", "-s", ds, "serve"]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped()).spawn().unwrap();
    // read on a thread: a serve that never warns runs on and keeps stderr open
    let err = std::io::BufReader::new(c.stderr.take().unwrap());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(err.lines().map_while(Result::ok).any(|l| l.contains("serving without a client socket"))));
    let warned = rx.recv_timeout(std::time::Duration::from_secs(60)).unwrap_or(false);
    let running = c.try_wait().unwrap().is_none();
    let _ = c.kill();
    let _ = c.wait();
    assert!(warned && running);
    // a socket it may use: its line, once it takes clients, is the socket's URL
    std::fs::set_permissions(xdg.join("osis"), std::fs::Permissions::from_mode(0o700)).unwrap();
    let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_osis")).env("XDG_RUNTIME_DIR", &*xdg).args(["--no-lan", "-s", ds, "serve"]).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().unwrap();
    let out = std::io::BufReader::new(c.stdout.take().unwrap());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(out.lines().map_while(Result::ok).next()));
    let line = rx.recv_timeout(std::time::Duration::from_secs(60)).ok().flatten();
    let _ = c.kill();
    let _ = c.wait();
    let line = line.expect("a socket line");
    assert!(line.starts_with(&format!("unix://{}", xdg.join("osis").display())) && line.ends_with(".sock"), "{line}");
}

// notes/sync-test-harness.md Trace: debug builds, `OSIS_NODE_TRACE` on a daemon prints its node's steps on stderr from its start, a client's request on the socket decoded
#[cfg(debug_assertions)]
#[test]
fn node_trace_prints_a_daemons_frames() {
    use std::io::BufRead;
    use std::process::{Command, Stdio};
    let d = tmp("nodetrace");
    let ds = d.to_str().unwrap();
    S::dir(&d).ok(&["init"]);
    let xdg = tmp("nodetrace-xdg");
    std::fs::create_dir_all(&*xdg).unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_osis")).env("XDG_RUNTIME_DIR", &*xdg).env("OSIS_NODE_TRACE", "all").args(["--no-lan", "-s", ds, "serve"]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let out = std::io::BufReader::new(c.stdout.take().unwrap());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(out.lines().map_while(Result::ok).next()));
    let socket = rx.recv_timeout(std::time::Duration::from_secs(60)).ok().flatten();
    let err = std::io::BufReader::new(c.stderr.take().unwrap());
    let (tx, rx) = std::sync::mpsc::channel();
    // the reader stops at the first: a closed stderr ends no daemon
    std::thread::spawn(move || tx.send(err.lines().map_while(Result::ok).find(|l| l.contains(" <- ") && l.contains(": Call {"))));
    let client = Command::new(env!("CARGO_BIN_EXE_osis")).env("XDG_RUNTIME_DIR", &*xdg).args(["--no-lan", "-s", ds, "whoami"]).output().unwrap();
    let line = rx.recv_timeout(std::time::Duration::from_secs(60)).ok().flatten();
    let _ = c.kill();
    let _ = c.wait();
    assert!(socket.is_some() && client.status.success(), "{socket:?} {client:?}");
    let line = line.expect("a traced Call");
    assert!(line.starts_with('d') && line.contains("ms <- "), "{line}");
}

// CLI `writes`, `fired`, `purge`: pages by place, each part in its line, a purged part, purge by
// commit and by author; a signal's fires; `--follow`; a thing destroyed.
#[test]
fn writes_and_purge_commands_plan_cli() {
    let s = S::mem();
    let t = s.kept_thing();
    s.ok(&["set", &t, "note:m.0", "\"one\""]);
    s.ok(&["set", &t, "note:m.0", "\"two\""]);
    let lines = s.ok(&["writes", &t, "note:m.0"]).out;
    let rows: Vec<&str> = lines.lines().collect();
    assert_eq!(rows.len(), 2, "{lines}");
    assert!(rows[0].contains("two") && rows[1].contains("one"), "{lines}");
    let pos = rows[0].split(' ').next().unwrap();
    assert!(rows[0].contains(&format!("{t}note:m.0 valid")), "{lines}");
    let older = s.ok(&["writes", &t, "note:m.0", "--before", pos]).out;
    assert_eq!(older, format!("{}\n", rows[1]));
    assert!(s.ok(&["writes", &t, "note:m.0", "--oldest", "--max", "1"]).out.contains("one"));
    let j = s.ok(&["--json", "writes", &t, "note:m.0", "--max", "1"]).out;
    assert!(j.contains("\"more\":true") || j.contains("\"more\": true"), "{j}");
    let one = rows[1].split(' ').next().unwrap().split('/').nth(1).unwrap();
    s.ok(&["purge", &t, "note:m.0", "--commit", one]);
    let lines = s.ok(&["writes", &t, "note:m.0"]).out;
    assert!(lines.lines().any(|l| l.contains(one) && l.contains("purged=")), "{lines}");
    let me = rows[0].split(' ').nth(2).unwrap();
    s.ok(&["purge", &t, "note:m.0", "--author", me]);
    // what was written, every line purged (a writer may add a snapshot of the aspect)
    let lines = s.ok(&["writes", &t, "note:m.0", "--kind", "content"]).out;
    assert!(lines.lines().count() == 2 && lines.lines().all(|l| l.contains("purged=")), "{lines}");
    assert_eq!(s.code(&["writes", &t, "note:m.0", "--before", "nonsense"]), 2);
    // a signal: listed by `fired`, not by `writes`; `watch` points there
    s.ok(&["fire", &t, "note:ping~0", "1"]);
    let fired = s.ok(&["fired", &t, "note:ping~0"]).out;
    assert_eq!(fired.lines().count(), 1);
    assert_eq!(s.ok(&["writes", &t, "note:ping~0"]).out, "");
    // a fire replaced: listed in its place with its newest value, its versions on request
    let f = id_of(&fired).to_string();
    s.ok(&["fire", "--replaces", &f, &t, "note:ping~0", "2"]);
    let fired = s.ok(&["fired", &t, "note:ping~0"]).out;
    assert!(fired.lines().count() == 1 && id_of(&fired) == f && fired.contains("Int(2)") && fired.contains("edited="), "{fired}");
    let v = s.ok(&["fired", &t, "note:ping~0", "--versions-of", &f, "--oldest"]).out;
    let rows: Vec<&str> = v.lines().collect();
    assert!(rows.len() == 2 && id_of(rows[0]) == f && rows[0].contains("Int(1)") && rows[1].contains("Int(2)") && !v.contains("edited="), "{v}");
    assert_eq!(s.code(&["fire", "--replaces", id_of(rows[1]), &t, "note:ping~0", "3"]), 7, "a replacement is not replaced");
    let w = s.call(&["watch", &t, "note:ping~0"], "");
    assert!(w.code == 2 && w.err.contains("fired"), "{}", w.err);
    // --follow: what comes after it, until --count
    assert_eq!(s.code(&["--timeout", "1s", "writes", &t, "note:m.0", "--follow", "--count", "1"]), 6, "nothing new");
    // with no AK, T is destroyed: nothing of it reads
    assert_eq!(s.code(&["purge", &t, "--commit", one]), 2);
    s.ok(&["purge", &t]);
    assert_eq!(s.code(&["get", &t, "note:m.0"]), 3);
}

// CLI `write` expiry flags, `op`, `--admin` naming who stays
#[test]
fn expiry_admin_and_splice_commands() {
    let s = S::mem();
    let g = s.ok(&["create", "--actor", "t:made.0", "true"]).line().to_string();
    let t = s.thing();
    let two = s.call(&["write"], &format!("set --expires-in 1h {t} a:x.0 1\nset --expires-in 2h {t} a:y.0 1\n"));
    assert!(two.code == 2 && two.err.contains("one expiry"), "{}", two.err);
    assert_eq!(s.call(&["write"], &format!("set --expires-in 1h {t} a:x.0 1\nset {t} a:y.0 1\n")).code, 0, "the flag is the commit's, whichever line gives it");
    assert_eq!(s.call(&["write"], &format!("set {t} a:x.0 1\nset {t} a:cursor+.0 1\n")).code, 7, "durable beside ephemeral");
    // spec/permissions.md §1.3 Mint admin: `--admin G` makes G, an actor, the mint admin, which `grants` lists;
    // a thing that is no actor is refused
    assert_ne!(s.code(&["create", "--admin", &t, "t:x.0", "1"]), 0, "no actor");
    let made = s.ok(&["create", "--admin", &g, "t:x.0", "1"]).line().to_string();
    let gs = s.ok(&["grants", &made]).out;
    assert!(gs.lines().any(|l| l.starts_with(&format!("{g} admin "))), "{gs}");
    assert_ne!(s.code(&["create", "--admin", &g[..g.len() - 1], "t:x.0", "1"]), 0, "a malformed admin");
    let schema = s.ok(&["create", "t:made.0", "true"]).line().to_string();
    assert_eq!(s.code(&["op", &schema, "t:made.0", "", "splice"]), 2, "a range");
}


/// `args` on `s` in a thread: its exit code and stderr, or `None` if it has not returned within
/// a minute (a wait its `--timeout` does not bound hangs the test no longer than that).
fn bounded(s: &S, args: &[&str], stdin: &str) -> Option<(i32, String)> {
    let (sel, pre) = (s.sel.clone(), s.pre.clone());
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let stdin = stdin.to_string();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let o = S { sel, pre }.call(&args.iter().map(String::as_str).collect::<Vec<_>>(), &stdin);
        let _ = tx.send((o.code, o.err));
    });
    rx.recv_timeout(std::time::Duration::from_secs(60)).ok()
}

// notes/cli.md Futures: every command that waits on another node ends at its `--timeout` with
// exit 6 when no node it needs is reachable: here each link's sharer is a store no process
// serves.
#[test]
fn each_wait_on_an_unreachable_node_ends_at_its_timeout() {
    let them = S::mem();
    let t = them.thing();
    let link = them.ok(&["link", "make", &t, "read"]).line().to_string();
    let contact = them.ok(&["contact", "link"]).line().to_string();
    let c = them.ok(&["chat", "create", "--name", "room"]).line().to_string();
    let chat = them.ok(&["chat", "link", &c]).line().to_string();
    let me = S::mem();
    let mine = me.thing();
    for args in [&["link", "redeem", &link][..], &["contact", "add", &contact], &["chat", "join", &chat], &["grant", &mine, "public", "read"]] {
        let o = bounded(&me, &[&["--timeout", "1s"][..], args].concat(), "");
        assert!(matches!(o, Some((6, _))), "{args:?}: {o:?}");
    }
}

// notes/cli.md Futures: `pair join` ends at its `--timeout` when no node of the account is
// reachable, as every wait does; notes/accounts.md Pairing: a pairing that never finished leaves
// no node in the account's list. The offer is made and its request accepted in this process, by a
// node that never runs sync, so the new node never comes.
#[test]
fn a_pairing_never_finished_lists_no_node() {
    let first = S::mem();
    let db = osis::internals::open(osis::internals::Opening::at(first.sel.clone())).unwrap();
    let account = osis_account::Account::of(&db).unwrap().unwrap();
    let offering = account.offer_pairing(&db).unwrap();
    let d = tmp("pairjoin");
    let joiner = S::dir(&d);
    let (mut out_r, out_w) = std::io::pipe().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let (sel, offer) = (joiner.sel.clone(), offering.offer().to_string());
    std::thread::spawn(move || {
        let (mut out_w, mut e) = (out_w, Vec::new());
        let mut i = std::io::empty();
        let code = run(["osis", "--no-lan", "--timeout", "1s", "pair", "join", &offer], Some(sel), Io { stdin: &mut i, stdout: &mut out_w, stderr: &mut e, tty: false });
        let _ = tx.send(code);
    });
    let mut request = String::new();
    std::io::BufRead::read_line(&mut std::io::BufReader::new(&mut out_r), &mut request).unwrap();
    // accept waits for the new node's join, which never reaches a node running no sync
    let req = request.trim().parse().unwrap();
    let mut accept = std::pin::pin!(offering.accept(&req));
    let cx = &mut std::task::Context::from_waker(std::task::Waker::noop());
    assert!(accept.as_mut().poll(cx).is_pending(), "accept waits for the join");
    let code = rx.recv_timeout(std::time::Duration::from_secs(60)).ok();
    assert_eq!(code, Some(6), "pair join past its timeout");
    assert!(accept.as_mut().poll(cx).is_pending(), "still no join");
    assert_eq!(account.nodes(&db).unwrap().len(), 1, "no node that never came");
}

