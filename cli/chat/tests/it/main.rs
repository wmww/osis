//! osis-chat-cli integration tests: the `osis-chat` binary run in-process (notes/chat.md).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use clap::CommandFactory;
use osis::{MemStore, Store};
use osis_cli::Io;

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

/// One store, made by `osis init`; every call is one invocation.
struct S(Store);

impl S {
    fn new(sel: Store) -> S {
        let s = S(sel);
        assert_eq!(s.osis(&["init"]).code, 0);
        s
    }

    fn mem() -> S {
        S::new(Store::Memory(MemStore::new()))
    }

    fn with(&self, run: impl FnOnce(Vec<String>, Option<Store>, Io<'_>) -> i32, bin: &str, args: &[&str]) -> Out {
        let (mut o, mut e) = (Vec::new(), Vec::new());
        let args = [bin, "--no-lan"].iter().chain(args).map(|a| a.to_string()).collect();
        let code = run(args, Some(self.0.clone()), Io { stdin: &mut std::io::empty(), stdout: &mut o, stderr: &mut e, tty: false });
        Out { code, out: String::from_utf8(o).unwrap(), err: String::from_utf8(e).unwrap() }
    }

    fn osis(&self, args: &[&str]) -> Out {
        self.with(osis_cli::run, "osis", args)
    }

    fn call(&self, args: &[&str]) -> Out {
        self.with(osis_chat_cli::run, "osis-chat", args)
    }

    fn ok(&self, args: &[&str]) -> Out {
        let o = self.call(args);
        assert_eq!(o.code, 0, "{args:?}: {}", o.err);
        o
    }

    fn code(&self, args: &[&str]) -> i32 {
        self.call(args).code
    }

    /// `me` or `node`, as `osis whoami` prints it.
    fn who(&self, what: &str) -> String {
        self.osis(&["whoami"]).out.lines().find_map(|l| l.strip_prefix(what)?.strip_prefix('\t')).unwrap().to_string()
    }
}

// clap's debug_assert over every command.
#[test]
fn command_tree_is_consistent() {
    osis_chat_cli::Cli::command().debug_assert();
}

// notes/chat.md: a local chat through the commands: post and read, the JSON, a cursor, edit (the id stays; accessible history in `earlier`), delete, editing off, bad arguments
#[test]
fn a_local_chat() {
    let s = S::mem();
    let c = s.ok(&["create", "--name", "room"]).line().to_string();
    // spec/links.md §1 Link, notes/cli.md Delivering commands: with no peer to dial a chat link
    // is made, waiting for no other node
    let o = s.call(&["--timeout", "10ms", "link", &c]);
    assert!(o.code == 0 && o.line().starts_with("osis://link/"), "{}", o.err);
    // an empty chat's cursor is null; given back empty, everything is after it
    assert!(s.ok(&["--json", "read", &c]).out.contains("\"cursor\":null"));
    let one = s.ok(&["post", &c, "--from", "ann", "--subject", "head", "body"]).line().to_string();
    assert!(s.ok(&["read", &c, "--after", ""]).out.contains(&format!("{one} ")));
    assert!(s.ok(&["watch", &c, "--after", "", "--count", "1", "--timeout", "60s"]).out.contains(&format!("{one} ")));
    let read = s.ok(&["--json", "read", &c]).out;
    assert!(read.contains(&format!("\"id\":\"{one}\"")) && read.contains("\"name\":\"ann\"") && read.contains("head\\n\\nbody") && read.contains("\"reply_to\":null") && read.contains("\"edited\":false"), "{read}");
    let last = read.lines().last().unwrap();
    let cursor = &last[last.find("\"cursor\":\"").unwrap() + 10..];
    let cursor = &cursor[..cursor.find('"').unwrap()];
    let two = s.ok(&["post", &c, "--reply-to", &one, "two"]).line().to_string();
    let after = s.ok(&["read", &c, "--after", cursor]).out;
    assert!(after.contains(&format!("(to {one}): two")) && !after.contains("body"), "{after}");
    assert_eq!(s.ok(&["read", &c, "--max", "1"]).out.lines().count(), 2, "a message and the cursor");
    assert!(s.ok(&["read", &c, "--before", &two]).out.contains(": head"));
    assert_eq!(s.ok(&["edit", &c, &two, "two!"]).line(), two, "the message keeps its id");
    let read = s.ok(&["read", &c]).out;
    assert!(read.contains(&format!("{two} ")) && read.contains(&format!("(to {one}) (edited): two!")), "{read}");
    assert!(s.ok(&["--json", "read", &c]).out.contains("\"earlier\":[]"), "edits purge the old text");
    // an edit arrives after the cursor as its message again
    let cursor2 = s.ok(&["read", &c]).out.lines().last().unwrap().strip_prefix("cursor ").unwrap().to_string();
    s.ok(&["edit", &c, &two, "two!!"]);
    let again = s.ok(&["read", &c, "--after", &cursor2]).out;
    assert!(again.contains(&format!("{two} ")) && again.contains("two!!") && again.lines().count() == 2, "{again}");
    s.ok(&["delete", &c, &one]);
    // whom others see: the account, not the node
    let me = s.who("me");
    assert!(s.ok(&["read", &c]).out.contains(&format!("<deleted by {me}>")));
    assert!(s.ok(&["--json", "read", &c]).out.contains(&format!("\"deleted_by\":\"{me}\"")));
    assert_ne!(s.code(&["resend", &c, &two]), 0, "delivered: nothing to send again");
    assert!(s.ok(&["participants", &c]).out.contains("Admin"));
    assert_ne!(s.code(&["create", "--purge-by", "x"]), 0);
    assert_eq!(s.code(&["edit", &c, "not/an/id", "x"]), 2, "an unparsable id is a usage error");
    // keep: earlier versions in `earlier`, newest first; off: refused
    let k = s.ok(&["create", "--edit", "keep"]).line().to_string();
    let m = s.ok(&["post", &k, "one"]).line().to_string();
    s.ok(&["edit", &k, &m, "two"]);
    s.ok(&["edit", &k, &m, "three"]);
    let read = s.ok(&["--json", "read", &k]).out;
    assert!(read.contains("\"text\":\"three\"") && read.contains("\"earlier\":[\"two\",\"one\"]"), "{read}");
    let off = s.ok(&["create", "--edit", "off"]).line().to_string();
    let m = s.ok(&["post", &off, "fixed"]).line().to_string();
    assert_ne!(s.code(&["edit", &off, &m, "x"]), 0, "editing off");
    assert!(s.ok(&["read", &off]).out.contains(": fixed"));
}

// notes/cli.md Design (daemon), notes/dogfood.md: beside a node serving the store's socket, chat
// works there as on the store itself: post, read and watch (listings and a commit listener), add,
// kick, link and join; and `osis` reads a chat as any thing.
#[test]
fn chat_runs_through_the_daemon() {
    let d = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("osis-chat-daemon-{}", std::process::id()));
    let s = S::new(Store::Dir(d.clone()));
    let ok = |args: &[&str]| s.ok(args).line().to_string();
    let c = ok(&["create", "--name", "room"]);
    let one = ok(&["post", &c, "one"]);
    let mut o = osis::internals::Opening::dir(&d);
    o.runtime = osis::Runtime::Own;
    o.app.internals.no_listen = true;
    let held = osis::internals::open(o).unwrap();
    held.listen(&[osis::socket_url(&d).unwrap()]).unwrap();
    let read = ok(&["read", &c]);
    assert!(read.contains(&format!("{one} ")) && read.contains(": one"), "{read}");
    assert!(s.osis(&["fired", &c, "chat:msg~0"]).out.contains(&one));
    let cursor = read.lines().last().unwrap().strip_prefix("cursor ").unwrap().to_string();
    let two = ok(&["post", &c, "two"]);
    let after = ok(&["read", &c, "--after", &cursor]);
    assert!(after.contains(&format!("{two} ")) && !after.contains(": one"), "{after}");
    let watched = ok(&["watch", &c, "--after", &cursor, "--count", "1", "--timeout", "60s"]);
    assert!(watched.contains(": two"), "{watched}");
    // to an actor no other node holds, so a grant waits for nothing: this node's thing
    let x = s.who("node");
    ok(&["add", &c, &x]);
    assert!(s.osis(&["grants", &c]).out.contains(&format!("{x} write")));
    // a kick of one who is no participant removes nothing; a client's actor is known here
    let y = s.osis(&["clients", "add"]).out.split_whitespace().next().unwrap().to_string();
    ok(&["kick", &c, &y]);
    let link = ok(&["link", &c]);
    assert!(ok(&["participants", &c]).contains("link "));
    assert_eq!(ok(&["join", &link]), c, "the chat its own link names");
    drop(held);
    std::fs::remove_dir_all(&d).unwrap();
}

// notes/cli.md Futures: a join ends at its `--timeout` with exit 6 when the sharer is unreachable;
// adding an account not met is exit 3.
#[test]
fn a_chat_with_strangers_says_why_not() {
    let (them, me) = (S::mem(), S::mem());
    let link = them.ok(&["link", them.ok(&["create"]).line()]).line().to_string();
    assert_eq!(me.code(&["--timeout", "1s", "join", &link]), 6);
    let c = me.ok(&["create"]).line().to_string();
    assert_eq!(me.code(&["add", &c, &them.who("me")]), 3, "add a contact first");
}

// notes/chat.md: once a join printed the chat it is here, its settings with it: the next command posts on it.
#[test]
fn a_joined_chat_is_here_as_the_join_ends() {
    let d = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("osis-chat-join-{}", std::process::id()));
    let (them, me) = (S::new(Store::Dir(d.clone())), S::mem());
    let c = them.ok(&["create", "--name", "room"]).line().to_string();
    for n in 0..20 {
        them.ok(&["post", &c, &format!("{n}")]);
    }
    let link = them.ok(&["link", &c]).line().to_string();
    let mut o = osis::internals::Opening::dir(&d);
    o.runtime = osis::Runtime::Own;
    o.app.internals.no_listen = true;
    let serves = osis::internals::open(o).unwrap();
    let at = serves.listen(&["quic://127.0.0.1:0".parse().unwrap()]).unwrap().remove(0).to_string();
    assert_eq!(me.ok(&["--dial", &at, "join", &link]).line(), c);
    me.ok(&["post", &c, "hello"]);
    // one kept for others, which this node does not read, ends with the role: no more of it is to come here
    let mut w = serves.write();
    let kept = w.create(serves.author(), None).unwrap();
    w.at(serves.node_root(), osis::core::HOLDS).add(&osis::Strong(kept)).unwrap();
    w.commit().unwrap();
    // (who it is goes with a sync of all it holds)
    assert_eq!(me.osis(&["--dial", &at, "--timeout", "30s", "sync"]).code, 0);
    let reader = me.who("me").parse().unwrap();
    serves.set_role(kept, reader, Some(osis::Grant { role: osis::Role::Sync, may_grant: false, history: true }), Default::default()).unwrap();
    assert_eq!(me.ok(&["--dial", &at, "join", &serves.locator(kept).unwrap().to_string()]).line(), kept.to_uri());
    drop(serves);
    std::fs::remove_dir_all(&d).unwrap();
}
