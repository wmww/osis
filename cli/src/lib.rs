//! osis-cli: the command-line tool `osis` over the `osis` API, for scripts, debugging and agents.
//! One invocation opens the store, acts, closes. Text forms that read back what they print,
//! `--json` for machines, exit codes by error category. Design: notes/cli.md.
//! Layer 9 (notes/architecture.md).
#![forbid(unsafe_code)]
// The binary's crate: panics on programmer errors are allowed (notes/architecture.md §3).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

pub mod args;
mod cmd;
pub mod json;
pub mod text;
mod write;

/// What another tool over osis shares with `osis`, beside `invoke`, `on_store` and `Ctx`: the
/// same words for ids and roles, and the same waits and streams (notes/cli.md).
pub mod tool {
    pub use crate::cmd::{delivered, make_link, parse_id, parse_in, parse_role, with_role, redeem, stream, until};
    pub use crate::write::purge_by;
}

use anyhow::anyhow;
use args::{Cli, Global};
use clap::Parser;
use json::J;
use osis::{ActorId, Ak, AnyKey, AppConfig, Aspect, Config, Error, Osis, Schema, Signal, Store, Tid, Value};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A failure with its exit code (notes/cli.md Exit codes) and what went wrong.
#[derive(Debug)]
pub struct Exit(pub i32, pub String);

impl std::fmt::Display for Exit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}
impl std::error::Error for Exit {}

/// A failure exiting with `code`.
pub fn exit(code: i32, m: impl Into<String>) -> anyhow::Error {
    anyhow::Error::new(Exit(code, m.into()))
}
/// A usage error: exit 2.
pub fn usage(m: impl Into<String>) -> anyhow::Error {
    exit(2, m)
}

/// Exit code and kind of an API error (notes/cli.md Exit codes).
pub fn category(e: &Error) -> (i32, &'static str) {
    match e {
        Error::UnknownThing { .. } => (3, "UnknownThing"),
        Error::Permission { .. } => (4, "Permission"),
        Error::Refused(_) => (4, "Refused"),
        Error::TooLarge { .. } => (5, "TooLarge"),
        Error::Type { .. } => (5, "Type"),
        Error::Network(_) => (6, "Network"),
        Error::OutcomeUnknown => (6, "OutcomeUnknown"),
        Error::Invalid(_) => (7, "Invalid"),
        Error::LeavesNoAdmin { .. } => (7, "LeavesNoAdmin"),
        Error::UnknownActor { .. } => (3, "UnknownActor"),
        Error::NotActing { .. } => (4, "NotActing"),
        Error::Pending { .. } => (4, "Pending"),
        Error::NotUndoable => (1, "NotUndoable"),
        Error::Storage(_) => (1, "Storage"),
        Error::NoStore => (8, "NoStore"),
        Error::InUse => (8, "InUse"),
        Error::Unsupported(_) => (1, "Unsupported"),
        Error::Closed => (1, "Closed"),
    }
}

/// Standard streams of one invocation.
pub struct Io<'a> {
    pub stdin: &'a mut dyn BufRead,
    pub stdout: &'a mut dyn Write,
    /// Sent to the thread that prints `-v` notifications.
    pub stderr: &'a mut (dyn Write + Send),
    /// stdin is a terminal (`edit` opens `$EDITOR`).
    pub tty: bool,
}

/// Runs one invocation (args include the binary name) on `store`, else the one the flags name;
/// returns the exit code.
pub fn run<I, T>(args: I, store: Option<Store>, io: Io<'_>) -> i32
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    invoke(args, io, |c: &Cli| c.g.json, |c, io| cmd::dispatch(c, store, io))
}

/// Parses `args` (the binary name first) as the command line `C`, runs `f` on it and reports how it
/// failed (as JSON where `json` says): the exit code.
pub fn invoke<C, I, T>(args: I, mut io: Io<'_>, json: impl FnOnce(&C) -> bool, f: impl FnOnce(C, &mut Io<'_>) -> anyhow::Result<()>) -> i32
where
    C: Parser,
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let c = match C::try_parse_from(args) {
        Ok(c) => c,
        Err(e) => {
            let code = if e.use_stderr() { 2 } else { 0 };
            let s = e.render().to_string();
            let _ = if code == 0 { io.stdout.write_all(s.as_bytes()) } else { io.stderr.write_all(s.as_bytes()) };
            return code;
        }
    };
    let json = json(&c);
    let r = f(c, &mut io);
    let _ = io.stdout.flush();
    match r {
        Ok(()) => 0,
        Err(e) => report(&e, json, io.stderr),
    }
}

/// Runs `f` on the store `g` names (`store` where given), or in the process holding it.
pub fn on_store(g: Global, store: Option<Store>, net: Network, io: &mut Io<'_>, f: impl FnOnce(&mut Ctx<'_>) -> anyhow::Result<()>) -> anyhow::Result<()> {
    let sel = store_sel(&g, store)?;
    let db = open(&sel, &g, net, true)?;
    cmd::session(g, sel, db, net != Network::None, io, f)
}

fn report(e: &anyhow::Error, json: bool, err: &mut dyn Write) -> i32 {
    let (code, kind, msg, tid, needs) = if let Some(x) = e.downcast_ref::<Exit>() {
        (x.0, if x.0 == 2 { "Usage" } else { "Cli" }, format!("{e:#}"), None, None)
    } else if let Some(a) = e.downcast_ref::<Error>() {
        let (c, k) = category(a);
        let (tid, needs) = match a {
            Error::UnknownThing { tid } | Error::LeavesNoAdmin { tid } => (Some(*tid), None),
            Error::Permission { tid, needs } => (Some(*tid), Some(needs.name())),
            _ => (None, None),
        };
        (c, k, format!("{e:#}"), tid, needs)
    } else {
        (1, "Other", format!("{e:#}"), None, None)
    };
    let line = if json {
        J::obj([("error", J::obj([("kind", J::str(kind)), ("message", J::str(msg)), ("tid", J::opt(tid.map(J::tid))), ("needs", J::opt(needs.map(J::str)))]))]).text()
    } else {
        format!("error: {msg}")
    };
    let _ = writeln!(err, "{line}");
    code
}

/// The default store: `$XDG_DATA_HOME/osis/default` (or `~/.local/share/osis/default`).
fn default_store() -> anyhow::Result<PathBuf> {
    let base = match std::env::var_os("XDG_DATA_HOME") {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => PathBuf::from(std::env::var_os("HOME").ok_or_else(|| usage("no --store and no $HOME"))?).join(".local/share"),
    };
    Ok(base.join("osis/default"))
}

fn store_sel(g: &Global, given: Option<Store>) -> anyhow::Result<Store> {
    match (given, &g.store) {
        (Some(s), _) => Ok(s),
        (None, Some(d)) => Ok(Store::Dir(d.clone())),
        (None, None) => Ok(Store::Dir(default_store()?)),
    }
}

/// How much of the network a command holding a store uses while it runs.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Network {
    /// Local: no runtime.
    None,
    /// Sync runs (`Runtime::Own` over QUIC), and the node is on its local network.
    Node,
}

/// The config of a command holding a store.
fn config(g: &Global, net: Network) -> anyhow::Result<Config> {
    let mut c = Config { app: app_config(g), ..Config::default() };
    if net != Network::None {
        c.runtime = osis::Runtime::Own;
        c.dial = g.dial.iter().map(|a| a.parse::<osis::Address>()).collect::<osis::Result<_>>()?;
    }
    if net != Network::Node || g.no_lan {
        c.lan = osis::Lan::Off;
    }
    // debug builds: `OSIS_NODE_TRACE=all|<only>` prints the node's trace on stderr from its start
    // (notes/sync-test-harness.md, Trace); the known-variables file is read only once it is set
    #[cfg(debug_assertions)]
    if net != Network::None
        && std::env::var_os("OSIS_NODE_TRACE").is_some()
        && let Some(v) = osis_schema::osis_base::testenv::str_var("OSIS_NODE_TRACE")
    {
        let only = osis::internals::sync_trace::Only::parse(if v == "all" { "" } else { &v });
        c.app.internals.trace = Some((only, std::sync::Arc::new(|l: &str| {
            // best effort: a closed stderr ends nothing
            let _ = writeln!(std::io::stderr(), "{l}");
        })));
    }
    Ok(c)
}

/// The config of a command using a node out of process.
fn app_config(g: &Global) -> AppConfig {
    let mut c = AppConfig::default();
    if let Some(l) = g.limit {
        c.read_limit = l;
    }
    c
}

/// The `--timeout` bound of a call that waits on other nodes (default 30 s; `0`: none).
pub(crate) fn wait_bound(g: &Global) -> anyhow::Result<Option<Duration>> {
    timeout_of(g, Some(DEFAULT_WAIT))
}

/// A client's secret file: 64 hex digits.
fn read_secret(file: &Path) -> anyhow::Result<osis::ClientSecret> {
    let text = std::fs::read_to_string(file).map_err(|e| exit(8, format!("{}: {e}", file.display())))?;
    let bytes = osis_schema::osis_base::hex::decode(text.trim()).and_then(|b| <[u8; 32]>::try_from(b).ok()).ok_or_else(|| usage(format!("{}: not 64 hex digits", file.display())))?;
    Ok(osis::ClientSecret::from_bytes(bytes))
}

/// Beside the store: the schema files `schema add` registered.
const SCHEMAS_FILE: &str = "cli-schemas";

/// Exit 8 unless a store is at `d`.
fn existing(d: &Path) -> anyhow::Result<()> {
    if d.join("root").exists() { Ok(()) } else { Err(exit(8, format!("no store at {} (run osis init)", d.display()))) }
}

/// The name a schema registers under: its file name.
fn file_name(p: &Path) -> String {
    p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Opens an existing store (exit 8 when missing or locked). Locked by a daemon (`osis serve`)
/// whose socket answers, the invocation is that daemon's client instead (`use_daemon`, unless the
/// command must hold the store itself: `inspect`).
fn open(sel: &Store, g: &Global, net: Network, use_daemon: bool) -> anyhow::Result<Osis> {
    if g.node.is_some() {
        return if use_daemon { client_of_node(g) } else { Err(usage("this command holds a store: not with --node")) };
    }
    match sel {
        Store::Dir(d) => {
            match Osis::open(sel.clone(), config(g, net)?) {
                Err(Error::NoStore) => Err(exit(8, format!("no store at {} (run osis init)", d.display()))),
                Err(Error::InUse) if use_daemon => daemon(d, g),
                r => Ok(r?),
            }
        }
        Store::Memory(_) => Osis::open(sel.clone(), config(g, net)?).map_err(|e| match e {
            Error::NoStore => exit(8, "no store (run osis init)"),
            e => e.into(),
        }),
    }
}

/// The daemon serving the store at `d`, as its main session (the node itself,
/// notes/client-port.md §5). Nothing answering on its socket is `InUse`, saying why (the store's
/// one holding it may serve no socket: the app, or a command); any other failure is itself. The daemon
/// is this node, not another: reaching it is bounded by sync's dial and stall bounds, never
/// `--timeout`, which bounds waits on other nodes alone.
fn daemon(d: &Path, g: &Global) -> anyhow::Result<Osis> {
    let url = osis::socket_url(d).map_err(|e| anyhow::Error::new(e).context("store in use; reaching its daemon"))?;
    crate::cmd::within(None, Osis::connect(&osis::NodeLogin::Socket(url), app_config(g))).map_err(|e| match e {
        Error::Network(_) => anyhow::Error::new(e).context(Error::InUse),
        e => anyhow::Error::new(e).context("store in use; reaching its daemon"),
    })
}

/// The node named by `--node`, as the client `--client-secret` stands for (notes/client-port.md
/// §3). No store is opened.
fn client_of_node(g: &Global) -> anyhow::Result<Osis> {
    let (Some(addr), Some(file)) = (&g.node, &g.client_secret) else { return Err(usage("--node needs --client-secret")) };
    let secret = read_secret(file)?;
    let login = osis::NodeLogin::Client { addr: addr.parse()?, secret };
    Ok(crate::cmd::within(wait_bound(g)?, Osis::connect(&login, app_config(g)))?)
}

/// Where `serve` serves the client port: the store's socket. A memory store has none.
pub(crate) fn socket(sel: &Store) -> anyhow::Result<Option<osis::Url>> {
    let Store::Dir(d) = sel else { return Ok(None) };
    match osis::socket_url(d) {
        // a socket directory another user made first (no XDG_RUNTIME_DIR, `/tmp/osis-<uid>`) costs
        // the clients, never the daemon
        Err(Error::Storage(e)) => {
            eprintln!("warning: serving without a client socket: {e}");
            Ok(None)
        }
        r => Ok(Some(r?)),
    }
}

/// A failed making of a store: a directory that holds one, or a part of one, is exit 8.
pub(crate) fn not_made(e: Error) -> anyhow::Error {
    match e {
        Error::Storage(m) => exit(8, m),
        e => e.into(),
    }
}

/// Creates a store, its node and the account it acts for, or the account alone where a store is there whose node acts for none;
/// refuses a directory holding anything else than a store's files, of which `Osis::create` says what they are.
fn create(sel: &Store, g: &Global) -> anyhow::Result<Osis> {
    if let Store::Dir(d) = sel
        && d.read_dir().is_ok_and(|r| r.flatten().any(|f| !["db.redb", "root", SCHEMAS_FILE].iter().any(|n| f.file_name() == *n)))
    {
        return Err(exit(8, format!("{} is not empty", d.display())));
    }
    // `init` runs sync only to reach the nodes it is told to dial
    let net = if g.dial.is_empty() { Network::None } else { Network::Node };
    let db = match Osis::create(sel.clone(), config(g, net)?) {
        Err(Error::Storage(m)) => match Osis::open(sel.clone(), config(g, net)?) {
            Ok(db) if osis_account::Account::of(&db)?.is_none() => db,
            Err(Error::InUse) => return Err(Error::InUse.into()),
            _ => return Err(exit(8, m)),
        },
        r => r?,
    };
    osis_account::Account::make(&db)?;
    Ok(db)
}

/// Schema paths registered with the store in `dir`, one per line.
fn registered(dir: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let file = dir.join(SCHEMAS_FILE);
    match std::fs::read_to_string(&file) {
        Ok(t) => Ok(t.lines().map(PathBuf::from).collect()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(anyhow!("{}: {e}", file.display())),
    }
}

fn save_registered(dir: &Path, paths: &[PathBuf]) -> anyhow::Result<()> {
    let file = dir.join(SCHEMAS_FILE);
    let text: String = paths.iter().map(|p| format!("{}\n", p.display())).collect();
    std::fs::write(&file, text).map_err(|e| anyhow!("{}: {e}", file.display()))
}

/// The key of `ak` where osis itself declares it.
pub fn core_key(ak: &Ak) -> Option<AnyKey> {
    Schema::parse("", "revision 1;").ok()?.key(ak)
}

/// One invocation's state: the open store, flags, output, script variables.
pub struct Ctx<'a> {
    pub g: Global,
    pub db: Osis,
    pub out: &'a mut dyn Write,
    pub stdin: &'a mut dyn BufRead,
    pub tty: bool,
    pub sel: Store,
    /// Those given and those registered, the last first.
    pub schemas: Vec<Schema>,
    pub vars: BTreeMap<String, Tid>,
    /// (tid, AK) this script wrote; AK "" for the whole thing (created or deleted).
    pub pending: std::collections::BTreeSet<(Tid, String)>,
}

impl Ctx<'_> {
    fn new<'a>(g: Global, db: Osis, sel: Store, out: &'a mut dyn Write, stdin: &'a mut dyn BufRead, tty: bool) -> anyhow::Result<Ctx<'a>> {
        let mut paths = match &sel {
            // a thin client has no store, so no registered schemas
            Store::Dir(d) if g.node.is_none() => registered(d)?,
            _ => Vec::new(),
        };
        paths.extend(g.schemas.iter().cloned());
        let mut schemas = Vec::new();
        for p in paths.into_iter().rev() {
            let fail = |e: &dyn std::fmt::Display| exit(7, format!("schema {}: {e}", p.display()));
            let src = std::fs::read_to_string(&p).map_err(|e| fail(&e))?;
            schemas.push(Schema::parse(&file_name(&p), &src).map_err(|e| fail(&e))?);
        }
        Ok(Ctx { g, db, out, stdin, tty, sel, schemas, vars: BTreeMap::new(), pending: Default::default() })
    }

    pub fn line(&mut self, s: &str) -> anyhow::Result<()> {
        writeln!(self.out, "{s}")?;
        Ok(())
    }

    /// Emits `text` lines or the JSON document.
    pub fn emit(&mut self, text: &[String], j: J) -> anyhow::Result<()> {
        if self.g.json {
            self.line(&j.text())
        } else {
            for l in text {
                self.line(l)?;
            }
            Ok(())
        }
    }

    /// Emits one text line, or the JSON object `{key: text}`.
    pub fn one(&mut self, key: &str, text: impl ToString) -> anyhow::Result<()> {
        let t = text.to_string();
        self.emit(std::slice::from_ref(&t), J::obj([(key, J::Str(t.clone()))]))
    }

    /// Emits text lines, or the JSON array of them.
    pub fn list(&mut self, lines: &[String]) -> anyhow::Result<()> {
        self.emit(lines, J::strs(lines))
    }

    pub fn timeout(&self) -> anyhow::Result<Option<Duration>> {
        wait_bound(&self.g)
    }

    /// Who `me` is: the actor of the person's account (osis-account); on a client with an
    /// actor of its own, that one; on a node acting for no account, the node's.
    pub fn me(&self) -> anyhow::Result<ActorId> {
        if self.db.author() != self.db.node_actor() {
            return Ok(self.db.author());
        }
        Ok(osis_account::Account::of(&self.db)?.map_or(self.db.node_actor(), |a| a.actor()))
    }

    /// What holds what `me` makes: the account's home; on a node acting for no account, its node root.
    pub fn home(&self) -> anyhow::Result<Tid> {
        if self.db.author() != self.db.node_actor() {
            return Err(usage("this client has no home: name a thing it writes"));
        }
        Ok(osis_account::Account::of(&self.db)?.map_or(self.db.node_root(), |a| a.home()))
    }

    /// The account this node acts for (osis-account): exit 3 on a node acting for none.
    pub fn account(&self) -> anyhow::Result<osis_account::Account> {
        osis_account::Account::of(&self.db)?.ok_or_else(|| exit(3, "this node acts for no account"))
    }

    /// Resolves a thing: `osis://…`, bare, `home`, `root` (the node root), `$var`.
    pub fn tid(&self, s: &str) -> anyhow::Result<Tid> {
        self.alias(s).or_else(|| Tid::parse(s).ok()).ok_or_else(|| {
            usage(match s {
                "me" => "me is an actor, not a thing: `home` holds what it makes".into(),
                "node" => "node is an actor, not a thing: its node root is `root`".into(),
                _ if self.actor(s).is_ok() => format!("{s} is an actor, not a thing (a tid is osis://...)"),
                _ => format!("not a tid: {s}"),
            })
        })
    }

    /// Resolves an actor: its ID, `me`, `node` (the node's), `public`.
    pub fn actor(&self, s: &str) -> anyhow::Result<ActorId> {
        match s {
            "me" => self.me(),
            "node" => Ok(self.db.node_actor()),
            "public" => Ok(ActorId::PUBLIC),
            _ => s.parse().map_err(|_| {
                usage(match self.alias(s).or_else(|| Tid::parse(s).ok()) {
                    Some(_) => format!("{s} is a thing, not an actor: `osis actors {s}` lists its own, `osis make-actor {s}` gives it one"),
                    None => format!("not an actor: {s}"),
                })
            }),
        }
    }

    pub fn alias(&self, s: &str) -> Option<Tid> {
        match s {
            "home" => self.home().ok(),
            "root" => Some(self.db.node_root()),
            _ => s.strip_prefix('$').and_then(|v| self.vars.get(v).copied()),
        }
    }

    /// The key for an AK: typed by a schema that declares it unless `--raw`.
    pub fn key(&self, ak: &Ak) -> AnyKey {
        let typed = if self.g.raw { None } else { self.schemas.iter().find_map(|s| s.key(ak)).or_else(|| core_key(ak)) };
        typed.unwrap_or_else(|| AnyKey::untyped(ak))
    }

    /// `key` of an aspect with a value.
    pub fn aspect_key(&self, ak: &str) -> anyhow::Result<Aspect<Value>> {
        match self.key(&parse_ak(ak, "AK")?) {
            AnyKey::Aspect(k) => Ok(k),
            AnyKey::Signal(_) => Err(usage(format!("{ak} is a signal: it has no value (`fire`, `history`)"))),
        }
    }

    /// `key` of a signal.
    pub fn signal_key(&self, ak: &str) -> anyhow::Result<Signal<Value>> {
        match self.key(&parse_ak(ak, "AK")?) {
            AnyKey::Signal(k) => Ok(k),
            AnyKey::Aspect(_) => Err(usage(format!("{ak} has a value: it is set, not fired"))),
        }
    }

    /// Reads an argument: a literal, `@FILE`, or `-` (stdin): a secret (a link, a pairing offer)
    /// need not appear in the process list or shell history.
    pub fn arg_text(&mut self, s: &str) -> anyhow::Result<String> {
        if s == "-" {
            let mut b = String::new();
            self.stdin.read_to_string(&mut b)?;
            Ok(b.trim_end_matches('\n').to_string())
        } else if let Some(f) = s.strip_prefix('@') {
            Ok(std::fs::read_to_string(f).map_err(|e| usage(format!("{f}: {e}")))?.trim_end_matches('\n').to_string())
        } else {
            Ok(s.to_string())
        }
    }

    /// Parses a value argument at a type.
    pub fn value(&mut self, s: &str, ty: text::Ty<'_>) -> anyhow::Result<osis::Value> {
        let src = self.arg_text(s)?;
        let al = |w: &str| self.alias(w);
        text::parse(&src, ty, &al).map_err(|e| usage(format!("bad value {src:?}: {e}")))
    }
}

/// Waits for other nodes without `--timeout`.
pub(crate) const DEFAULT_WAIT: Duration = Duration::from_secs(30);

/// The `--timeout` bound (`0`: none), else `default`.
pub(crate) fn timeout_of(g: &Global, default: Option<Duration>) -> anyhow::Result<Option<Duration>> {
    match &g.timeout {
        None => Ok(default),
        Some(s) => Ok(Some(parse_dur(s)?).filter(|d| !d.is_zero())),
    }
}

/// An AK argument.
pub(crate) fn parse_ak(s: &str, what: &str) -> anyhow::Result<osis::Ak> {
    osis::Ak::new(s).map_err(|_| usage(format!("bad {what} {s:?}")))
}

/// An optional timestamp flag.
pub(crate) fn opt_ts(s: &Option<String>) -> anyhow::Result<Option<osis::Time>> {
    Ok(s.as_deref().map(parse_ts).transpose()?.map(osis::Time))
}

/// A duration flag: `30s`, `5m`, `1h30m`, or `0`.
/// The time `d` from now.
pub fn in_time(d: Duration) -> osis::Time {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    osis::Time(u64::try_from((now + d).as_millis()).unwrap_or(u64::MAX))
}

pub fn parse_dur(s: &str) -> anyhow::Result<Duration> {
    if s == "0" {
        return Ok(Duration::ZERO);
    }
    match text::parse_duration(s) {
        Some(ms) if ms >= 0 => Ok(Duration::from_millis(ms as u64)),
        _ => Err(usage(format!("bad duration {s:?} (e.g. 30s, 5m, 1h30m)"))),
    }
}

/// A timestamp flag: RFC 3339 or ms since the Unix epoch.
pub(crate) fn parse_ts(s: &str) -> anyhow::Result<u64> {
    s.parse::<u64>().ok().or_else(|| text::parse_rfc3339(s).and_then(|m| u64::try_from(m).ok())).ok_or_else(|| usage(format!("bad timestamp {s:?} (RFC 3339 or ms)")))
}
