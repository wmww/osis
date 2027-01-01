//! Command bodies (notes/cli.md One call): each one API call, plus printing.

use crate::args::*;
use crate::json::{self, J};
use crate::text::{self, Ty};
use crate::write::{self, Did};
use crate::{Ctx, Io, exit, open, opt_ts, parse_ak, usage};
use anyhow::{Context as _, anyhow};
use osis::internals::Internals as _;
use osis::{
    AnyKey, Aspect, CommitId, Error, Grant, LinkOpts, Osis, Reads, Role, RoleOpts, Scope, Start, SyncState, Tid, Value,
};
use osis::core::{CLIENTS, Client};
use std::future::Future;
use std::sync::mpsc;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::time::{Duration, Instant};

/// The value a table names `s`, else a usage error listing the names.
pub fn parse_in<T: Clone>(table: &[(&str, T)], what: &str, s: &str) -> anyhow::Result<T> {
    table.iter().find(|x| x.0 == s).map(|x| x.1.clone()).ok_or_else(|| usage(format!("{what}: one of {} (got {s:?})", table.iter().map(|x| x.0).collect::<Vec<_>>().join(", "))))
}

pub fn parse_role(s: &str) -> anyhow::Result<Role> {
    parse_in(&Role::ALL.map(|r| (r.name(), r)), "role", s)
}

/// `actor`'s grant on `t` with `role`, the rest as it is now: a new one reads everything and adds nobody.
pub fn with_role(db: &Osis, t: Tid, actor: osis::ActorId, role: Role) -> anyhow::Result<Grant> {
    let cur = db.at(t, osis::core::GRANTS).get()?.unwrap_or_default().remove(&actor);
    Ok(cur.map_or(Grant { role, may_grant: false, history: true }, |c| Grant { role, ..c }))
}

/// Prints a commit id (nothing when nothing changed).
fn emit_commit(ctx: &mut Ctx<'_>, c: Option<CommitId>) -> anyhow::Result<()> {
    let c = c.map(|c| c.to_string());
    ctx.emit(&c.iter().cloned().collect::<Vec<_>>(), J::obj([("commit", J::opt(c.map(J::str)))]))
}

pub fn parse_id(s: &str) -> anyhow::Result<CommitId> {
    s.parse().map_err(|_| usage(format!("not a commit id: {s}")))
}

/// When something ends, as text (`-`: never) and JSON.
fn until_text(raw: bool, u: Option<osis::Time>) -> String {
    u.map_or("-".into(), |u| ts_text(raw, u.0))
}
fn until_j(u: Option<osis::Time>) -> J {
    J::opt(u.map(|u| J::int(u.0)))
}

fn ts_text(raw: bool, ms: u64) -> String {
    if raw { ms.to_string() } else { i64::try_from(ms).ok().and_then(text::rfc3339).unwrap_or_else(|| ms.to_string()) }
}

// ---- futures without a runtime: the API's futures are runtime-agnostic (notes/api.md).

/// Wakes the thread `race_until` polls on. The wake is kept in `woken`, not in the thread's park
/// token alone: a poll that blocks (a call to another process, a channel read) may park and take
/// the token, and a wake that came during that poll must still bring the next one.
struct Unpark {
    thread: std::thread::Thread,
    woken: std::sync::atomic::AtomicBool,
}
impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.woken.store(true, std::sync::atomic::Ordering::Release);
        self.thread.unpark();
    }
}

/// `now + d`; `None` (no deadline) for no timeout or one too far to represent.
fn deadline(d: Option<Duration>) -> Option<Instant> {
    d.and_then(|d| Instant::now().checked_add(d))
}

/// Polls `f` on this thread until it is ready, or past `limit` drops it: `None`.
fn race<F: Future>(limit: Option<Duration>, f: F) -> Option<F::Output> {
    race_until(deadline(limit), f)
}

/// `race` to a deadline (`None`: none). `f` is polled once even past it: what is done already is done.
fn race_until<F: Future>(end: Option<Instant>, f: F) -> Option<F::Output> {
    let mut f = std::pin::pin!(f);
    let unpark = Arc::new(Unpark { thread: std::thread::current(), woken: std::sync::atomic::AtomicBool::new(false) });
    let waker = Waker::from(unpark.clone());
    let mut cx = Context::from_waker(&waker);
    loop {
        if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return Some(v);
        }
        // parked until woken since the poll began; a park may return unasked
        while !unpark.woken.swap(false, std::sync::atomic::Ordering::AcqRel) {
            match end {
                None => std::thread::park(),
                Some(e) => {
                    let left = e.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return None;
                    }
                    std::thread::park_timeout(left);
                }
            }
        }
    }
}

/// A call that waits, within `limit` (`None`: for as long as it takes): past it `Network`, exit 6.
pub(crate) fn within<T>(limit: Option<Duration>, f: impl Future<Output = osis::Result<T>>) -> osis::Result<T> {
    race(limit, f).unwrap_or_else(|| Err(Error::Network("timed out".into())))
}

/// `wait` of a call judging a link: nothing says it never will, so past `--timeout` it says
/// what is known, and that nothing was left half done.
pub(crate) fn confirm<T>(ctx: &Ctx<'_>, f: impl Future<Output = osis::Result<T>>) -> anyhow::Result<T> {
    race(ctx.timeout()?, f).unwrap_or_else(|| Err(Error::Network("nobody answered for this link in time: it may have ended, no node that has the thing may be reachable (--dial), or who joins may have no role there; trying again is safe".into()))).map_err(Into::into)
}

/// Waits within `--timeout` until `done` of what this node reads: whether it came.
pub fn until(ctx: &Ctx<'_>, done: impl Fn(&Reads) -> osis::Result<bool> + Send + 'static) -> anyhow::Result<bool> {
    let end = deadline(ctx.timeout()?);
    let (tx, rx) = mpsc::channel();
    let _watch = ctx.db.watch(move |w| {
        let _ = tx.send(w.read(&done));
    });
    loop {
        let got = match end {
            None => rx.recv().ok(),
            Some(e) => rx.recv_timeout(e.saturating_duration_since(Instant::now())).ok(),
        };
        match got {
            Some(Ok(false)) => {}
            Some(r) => return Ok(r?),
            None => return Ok(false),
        }
    }
}

/// Waits within `--timeout` until each of `things` is synced, or with the node root everything: whether they were in time.
/// The one wait on other nodes' copies, for `sync` and the delivering commands. A stranded one fails it: waiting would not
/// help.
fn synced(ctx: &Ctx<'_>, things: &[Tid]) -> anyhow::Result<bool> {
    let things = things.to_vec();
    let (stranded, told) = mpsc::channel();
    let done = until(ctx, move |r| {
        let states: Vec<Option<SyncState>> = things.iter().map(|t| match r.status(*t) {
            Ok(s) => Ok(Some(s.state)),
            // it may still come
            Err(Error::UnknownThing(_)) => Ok(None),
            Err(e) => Err(e),
        }).collect::<osis::Result<_>>()?;
        if states.iter().any(|s| matches!(s, Some(SyncState::Stranded(_)))) {
            let _ = stranded.send(());
            return Ok(true);
        }
        Ok(states.iter().all(|s| *s == Some(SyncState::Synced)))
    })?;
    if told.try_recv().is_ok() {
        return Err(exit(6, "stranded: this node was not given the means to read what others hold, and waiting does not help (osis notifications)"));
    }
    Ok(done)
}

/// The end of a grant (notes/cli.md Delivering commands): the things it granted a role on are
/// synced within `--timeout`, else `Network`, exit 6, after its output, saying whether a node
/// that may hold them was connected.
pub fn delivered(ctx: &Ctx<'_>, things: &[Tid]) -> anyhow::Result<()> {
    if synced(ctx, things)? {
        return Ok(());
    }
    let alone = things.iter().any(|t| ctx.db.status(*t).is_ok_and(|s| s.state == SyncState::NotConnected));
    let why = match alone {
        true => "done here; no node that may hold it is connected: it goes out as this node syncs",
        false => "done here, not yet held where it goes: it goes on as this node syncs",
    };
    Err(Error::Network(why.into()).into())
}

/// The role link `l` gives now.
fn link_role(db: &Osis, l: &osis::Link) -> &'static str {
    let grants = db.at(l.target(), osis::core::GRANTS).get().ok().flatten().unwrap_or_default();
    l.actor().and_then(|a| grants.get(&a).map(|g| g.role.name())).unwrap_or("none")
}

/// How link `l` is named: the actor it is.
fn link_id(l: &osis::Link) -> String {
    l.actor().map(|a| a.to_string()).unwrap_or_default()
}

fn links_j(db: &Osis, ls: &[osis::Link]) -> J {
    J::Arr(ls.iter().map(|l| {
        let o = l.opts();
        J::obj([("id", J::str(link_id(l))), ("target", J::tid(l.target())), ("role", J::str(link_role(db, l))), ("until", until_j(o.until)), ("single_use", J::Bool(o.single_use))])
    }).collect())
}

/// A value as text or JSON at a key's type (`--raw`: numbered).
fn show_value(ctx: &Ctx<'_>, v: &Value, ty: Ty<'_>) -> (String, J) {
    let ty = if ctx.g.raw { None } else { ty };
    (text::print(v, ty), json::value(v, ty))
}

fn truncate(s: String, width: usize) -> String {
    if width == 0 || s.chars().count() <= width { s } else { s.chars().take(width.saturating_sub(1)).collect::<String>() + "…" }
}

/// Every reference to `t`, on `on` alone where one is named.
fn backlinks(db: &osis::Reads, t: Tid, on: Option<&osis::Ak>) -> osis::Result<Vec<osis::Backlink>> {
    let mut all: Vec<osis::Backlink> = Vec::new();
    loop {
        let p = db.backlinks(t, on, all.last(), usize::MAX)?;
        all.extend(p.items);
        if !p.more {
            return Ok(all);
        }
    }
}

fn backlinks_out(b: &[osis::Backlink]) -> (Vec<String>, J) {
    (b.iter().map(|b| format!("{} {}", b.thing.to_uri(), b.aspect.as_str())).collect(), J::Arr(b.iter().map(|b| J::obj([("tid", J::tid(b.thing)), ("ak", J::str(b.aspect.as_str()))])).collect()))
}

/// Commands that wait for or talk to other nodes, the delivering ones (`delivered`) included: the
/// store opens with sync running. Others stay local (their writes go out with the next networked
/// command, `sync` or `serve`).
fn needs_net(c: &Cmd) -> bool {
    matches!(
        c,
        Cmd::Node(NodeCmd::Revoke { .. })
            | Cmd::SetRole { .. }
            | Cmd::Grant { .. }
            | Cmd::Link(LinkCmd::Make { .. })
            | Cmd::Link(LinkCmd::Locator { .. })
            | Cmd::Contact(ContactCmd::Link { .. })
            | Cmd::Link(LinkCmd::Redeem { .. } | LinkCmd::End { .. })
            | Cmd::Contact(ContactCmd::Add { .. })
            | Cmd::Status { .. }
            | Cmd::Sync { .. }
    ) || stays_up(c)
}

/// Commands that stay up until stopped.
fn stays_up(c: &Cmd) -> bool {
    matches!(
        c,
        Cmd::Serve { .. }
            | Cmd::Pair(_)
            | Cmd::Watch { .. }
            | Cmd::Status { watch: true, .. }
            | Cmd::History { list: ListArgs { follow: true, .. }, .. }
            | Cmd::Grants { watch: true, .. }
            | Cmd::Backlinks { watch: true, .. }
            | Cmd::Notifications { follow: true }
    )
}

/// What a command uses of the network.
fn network(c: &Cmd) -> crate::Network {
    if needs_net(c) { crate::Network::Node } else { crate::Network::None }
}

/// Runs one parsed command.
pub fn dispatch(cli: Cli, store: Option<osis::internals::Place>, io: &mut Io<'_>) -> anyhow::Result<()> {
    let g = cli.g.clone();
    let out = &mut *io.stdout;
    let sel = crate::store_sel(&g, store)?;
    // Commands that do not open a store.
    match &cli.cmd {
        Cmd::Schema(SchemaCmd::Check { file }) => return schema_check(&g, file, out),
        Cmd::Schema(SchemaCmd::Gen { file, o }) => return schema_gen(file, o, out),
        Cmd::Schema(SchemaCmd::Add { file }) => return schema_reg(&sel, file, true),
        Cmd::Schema(SchemaCmd::Rm { file }) => return schema_reg(&sel, file, false),
        Cmd::Schema(SchemaCmd::Ls) => {
            let list = crate::registered(schema_dir(&sel)?)?;
            let lines: Vec<String> = list.iter().map(|p| p.display().to_string()).collect();
            let text = if g.json { J::strs(&lines).text() + "\n" } else { lines.iter().map(|l| format!("{l}\n")).collect() };
            return Ok(out.write_all(text.as_bytes())?);
        }
        _ => {}
    }
    let db = match &cli.cmd {
        Cmd::Init => crate::create(&sel, &g)?,
        Cmd::Pair(PairCmd::Join { offer }) => {
            // print the request, then dial the offering node until it grants this node
            let offer: osis_account::PairOffer = offer.parse()?;
            let new = osis::internals::create(crate::opening(&sel, &g, crate::Network::Node, &[])?).map_err(crate::not_made)?;
            let join = osis_account::pair(new, &offer)?;
            writeln!(out, "{}", join.request())?;
            out.flush()?;
            within(crate::wait_bound(&g)?, join.finish())
                .map_err(|e| match e {
                    Error::Network(_) => exit(6, "pairing did not finish: no node of the account was reached in time. The store stays, acting for no account: pair again with a fresh one, or `osis init` gives this one an account of its own"),
                    e => e.into(),
                })?
                .0
        }
        c => {
            let listen = if let Cmd::Serve { listen } = c { listen.as_slice() } else { &[] };
            open(&sel, &g, network(c), listen, !matches!(c, Cmd::Inspect(_) | Cmd::Serve { .. }))?
        }
    };
    // -v on a command that syncs: notifications to stderr while it runs, best effort (not for
    // those that already print them on stdout)
    let streams = matches!(cli.cmd, Cmd::Serve { .. } | Cmd::Notifications { follow: true });
    let verbose = needs_net(&cli.cmd) && !streams;
    session(g, sel, db, verbose, io, |ctx| run(ctx, cli.cmd))
}

/// Runs `f` on the open store `db`, then closes it. `verbose`: `-v` copies the node's notifications
/// to stderr meanwhile.
pub fn session(g: Global, sel: osis::internals::Place, db: Osis, verbose: bool, io: &mut Io<'_>, f: impl FnOnce(&mut Ctx<'_>) -> anyhow::Result<()>) -> anyhow::Result<()> {
    let Io { stdin, stdout, stderr, tty } = io;
    let verbose = (g.verbose && verbose).then(|| Verbose::start(&db, g.json)).transpose()?;
    std::thread::scope(|s| {
        let verbose = verbose.map(|(v, rx)| {
            s.spawn(move || {
                for l in rx {
                    let _ = writeln!(stderr, "{l}").and_then(|()| stderr.flush());
                }
            });
            v
        });
        let mut ctx = Ctx::new(g, db, sel, *stdout, *stdin, *tty)?;
        let r = f(&mut ctx);
        // (a client whose node went has nothing more to hear)
        let _ = ctx.db.settle();
        drop(verbose);
        let db = ctx.db.clone();
        drop(ctx);
        db.close();
        r
    })
}

/// Runs one write command as its own commit; prints the commit id (and a created tid).
fn one_write(ctx: &mut Ctx<'_>, c: ScriptCmd) -> anyhow::Result<()> {
    let db = ctx.db.clone();
    let mut w = db.write();
    let mut did = Did::default();
    write::apply(ctx, &mut w, &c, &mut did)?;
    let done = w.commit()?;
    let commit = done;
    let created = did.created.first().map(|(_, t)| *t);
    let mut lines = Vec::new();
    if let Some(t) = created {
        lines.push(t.to_uri());
    } else if let Some(c) = &commit {
        lines.push(c.to_string());
    }
    let mut f = vec![("commit".to_string(), J::opt(commit.as_ref().map(|c| J::str(c.to_string()))))];
    if let Some(t) = created {
        f.push(("tid".into(), J::tid(t)));
    }
    ctx.emit(&lines, J::Obj(f))
}

fn run(ctx: &mut Ctx<'_>, cmd: Cmd) -> anyhow::Result<()> {
    let db = ctx.db.clone();
    match cmd {
        Cmd::Init | Cmd::Whoami => whoami(ctx),
        Cmd::Pair(PairCmd::Join { .. }) => {
            whoami(ctx)?;
            // paired. The offering node stays until it has this node's dial entry on the account: so
            // does this one, unless that node is gone
            let a = ctx.account()?.thing();
            until(ctx, move |r| Ok(r.status(a).is_ok_and(|s| s.state != SyncState::Syncing)))?;
            Ok(())
        }
        Cmd::Hold { ref t } | Cmd::Unhold { ref t } => {
            let (node, hold) = (db.node_root(), matches!(cmd, Cmd::Hold { .. }));
            let mut w = db.write();
            for x in t {
                let x = ctx.tid(x)?;
                if hold { w.at(node, osis::core::HOLDS).add(&osis::Strong(x))? } else { w.at(node, osis::core::HOLDS).path::<osis::Strong>(osis::Path::root().elem(&osis::Strong(x))).remove()? }
            }
            w.commit()?;
            Ok(())
        }
        Cmd::Pair(PairCmd::Offer) => {
            // print the offer, read the new node's request, print its node once it came, and stay
            // until its dial entry on the account, its last act of pairing, came back: it could get
            // the account from nobody else
            let account = ctx.account()?;
            // an entry says not whose it is: the new node's is one not here before
            let entries = |r: &Reads, a: Tid| -> osis::Result<std::collections::BTreeSet<Value>> {
                let dials = osis::Ak::new("dial.0").map(|k| r.at(a, untyped(&k)).get()).map_err(|_| Error::Invalid("dial.0".into()))?;
                Ok(match dials? {
                    Some(Value::Map(m)) => m.into_keys().collect(),
                    _ => Default::default(),
                })
            };
            let before = entries(&db, account.thing())?;
            let o = account.offer_pairing(&db)?;
            ctx.one("offer", o.offer())?;
            let mut line = String::new();
            ctx.stdin.read_line(&mut line)?;
            let node = within(ctx.timeout()?, o.accept(&line.parse()?)).map_err(|e| match e {
                Error::Network(_) => exit(6, "pairing did not finish: the new node did not come in time"),
                e => e.into(),
            })?;
            ctx.one("node", node)?;
            let a = account.thing();
            let came = until(ctx, move |r| Ok(entries(r, a)?.iter().any(|n| !before.contains(n))))?;
            if came { Ok(()) } else { Err(Error::Network("the node is added and has not got the account yet: it goes on as both nodes sync".into()).into()) }
        }
        Cmd::Node(NodeCmd::Ls) => {
            let ds = ctx.account()?.nodes(&db)?;
            ctx.emit(&ds.iter().map(|d| format!("{} {}", d.node, d.role.name())).collect::<Vec<_>>(), J::Arr(ds.iter().map(|d| J::obj([("node", J::id(d.node)), ("role", J::str(d.role.name()))])).collect()))
        }
        Cmd::Node(NodeCmd::Revoke { node, d, end_links }) => {
            let n = ctx.actor(&node)?;
            let o = RoleOpts { keep_copy: d.retain_copy, ..RoleOpts::default() };
            let account = ctx.account()?;
            let was = account.nodes(&db)?.iter().any(|x| x.node == n);
            let open = account.revoke_node(&db, n, o)?;
            // each on its own: one that cannot be ended here keeps none of the others
            let mut failed = None;
            let mut ended = std::collections::BTreeSet::new();
            for l in open.iter().filter(|_| end_links) {
                let Some(actor) = l.actor() else { continue };
                match db.set_role(l.target(), actor, None, RoleOpts::default()) {
                    Ok(()) => drop(ended.insert(actor.to_string())),
                    Err(e) => drop(failed.get_or_insert(e)),
                }
            }
            let say = |l: &osis::Link| {
                let (id, to) = (link_id(l), l.target().to_uri());
                if ended.contains(&id) { format!("ended link {id} to {to}") } else { format!("link {id} to {to} still works for whoever holds that node: osis link end {id}") }
            };
            ctx.emit(&open.iter().map(say).collect::<Vec<_>>(), J::obj([("links", links_j(&db, &open)), ("ended", J::strs(&ended))]))?;
            match failed {
                Some(e) => Err(e.into()),
                None if !was => Err(exit(3, format!("{n} is no node of this account"))),
                None => Ok(()),
            }
        }
        Cmd::Clients(c) => clients(ctx, &c),
        Cmd::Serve { .. } => serve(ctx),
        Cmd::Schema(_) => unreachable!("handled before opening"),
        Cmd::Create(a) => one_write(ctx, ScriptCmd::Create(a)),
        Cmd::Set(a) => one_write(ctx, ScriptCmd::Set(a)),
        Cmd::Fire(a) => one_write(ctx, ScriptCmd::Fire(a)),
        Cmd::Rm(a) => one_write(ctx, ScriptCmd::Rm(a)),
        Cmd::Op(a) => one_write(ctx, ScriptCmd::Op(a)),
        Cmd::Get { t, ak, path, stream, len } => get(ctx, &t, &ak, path.as_deref(), stream, len),
        Cmd::Edit { t, ak, base } => edit(ctx, &t, &ak, base),
        Cmd::Write => write_script(ctx),
        Cmd::Show { t, width } => show(ctx, &t, width),
        Cmd::Backlinks { t, watch: false, .. } => {
            let t = ctx.tid(&t)?;
            let (l, j) = backlinks_out(&backlinks(&db, t, None)?);
            ctx.emit(&l, j)
        }
        Cmd::Backlinks { t, watch: true, count } => {
            let t = ctx.tid(&t)?;
            watch_read(ctx, count, |p: &osis::Page<osis::Backlink>| backlinks_out(&p.items), move |r| r.backlinks(t, None, None, usize::MAX))
        }
        Cmd::Watch { t, ak, path, count } => watch(ctx, &t, ak.as_deref(), path.as_deref(), count),
        Cmd::History { t, ak, aspect, commit, list } => {
            let of = match commit {
                Some(c) => Scope::Commit(parse_id(&c)?),
                None => scope(ctx, t.as_deref(), ak.as_deref(), &aspect)?,
            };
            history(ctx, of, &list)
        }
        Cmd::Purge { t, ak, commit } => {
            let tid = ctx.tid(&t)?;
            let commit = commit.as_deref().map(parse_id).transpose()?;
            let mut w = db.write();
            let what = commit.map_or(osis::Purge::All, osis::Purge::Commit);
            match ctx.key(&parse_ak(&ak, "AK")?) {
                AnyKey::Aspect(k) => w.at(tid, k).purge(what)?,
                AnyKey::Signal(k) => w.at(tid, k).purge(what)?,
            }
            let done = w.commit()?;
            emit_commit(ctx, done)
        }
        Cmd::Destroy { t } => Ok(db.destroy(ctx.tid(&t)?)?),
        Cmd::Undo { on } => undo(ctx, &on, false),
        Cmd::Redo { on } => undo(ctx, &on, true),
        Cmd::Revert { id } => {
            let mut w = db.write();
            w.revert(parse_id(&id)?)?;
            let done = w.commit()?;
            emit_commit(ctx, done)
        }
        Cmd::Grants { t, watch: false, .. } => {
            let r = db.at(ctx.tid(&t)?, osis::core::GRANTS).get()?.unwrap_or_default();
            let (l, j) = grants_out(&r);
            ctx.emit(&l, j)
        }
        Cmd::Grants { t, watch: true, count } => {
            let t = ctx.tid(&t)?;
            watch_read(ctx, count, grants_out, move |r| Ok(r.at(t, osis::core::GRANTS).get()?.unwrap_or_default()))
        }
        Cmd::Actors { t } => {
            let of: Vec<String> = db.actors(ctx.tid(&t)?)?.iter().map(ToString::to_string).collect();
            ctx.list(&of)
        }
        Cmd::MakeActor { t, another } => {
            let t = ctx.tid(&t)?;
            let has: Vec<String> = db.actors(t)?.iter().map(ToString::to_string).collect();
            if !another && !has.is_empty() {
                return Err(exit(7, format!("{} has an actor already: {} (--another makes one more)", t.to_uri(), has.join(", "))));
            }
            let a = db.make_actor(t)?;
            ctx.one("actor", a)
        }
        Cmd::Grant { t, actor, role, may_grant, reads } => {
            let (t, m) = (ctx.tid(&t)?, ctx.actor(&actor)?);
            let cur = db.at(t, osis::core::GRANTS).get()?.unwrap_or_default().remove(&m);
            let role = match role {
                Some(r) => parse_role(&r)?,
                None => cur.map(|e| e.role).ok_or_else(|| exit(3, "no such grant"))?,
            };
            if cur.is_some_and(|c| role < c.role) {
                return Err(usage("a lower role takes set-role"));
            }
            let history = match reads {
                Some(s) => parse_in(&[("from-now", false), ("all", true)], "reads", &s)?,
                None => cur.is_none_or(|c| c.history),
            };
            db.set_role(t, m, Some(Grant { role, may_grant, history }), RoleOpts::default())?;
            delivered(ctx, &[t])
        }
        Cmd::SetRole { t, actor, role, d, leave_adminless } => {
            let role = if role == "none" { None } else { Some(parse_role(&role)?) };
            let (t, m, o) = (ctx.tid(&t)?, ctx.actor(&actor)?, RoleOpts { keep_copy: d.retain_copy, leave_adminless });
            let grant = role.map(|r| with_role(&db, t, m, r)).transpose()?;
            db.set_role(t, m, grant, o)?;
            // a role given is a grant; a revoke gives nobody anything and waits for nothing
            match role {
                Some(_) => delivered(ctx, &[t]),
                None => Ok(()),
            }
        }
        Cmd::Leave { t, actor, leave_adminless } => {
            let actor = actor.map_or_else(|| ctx.me(), |h| ctx.actor(&h))?;
            Ok(db.set_role(ctx.tid(&t)?, actor, None, RoleOpts { leave_adminless, ..RoleOpts::default() })?)
        }
        Cmd::Retained { drop: Some(a) } => {
            // it goes with the last that holds it, as any thing
            let t = ctx.tid(&a)?;
            let holds = osis::core::HOLDS;
            for b in backlinks(&db, t, Some(&holds.name()))?.iter().filter(|b| b.strong) {
                let mut w = db.write();
                w.at(b.thing, holds.clone()).path::<osis::Strong>(osis::Path::root().elem(&osis::Strong(t))).remove()?;
                w.commit()?;
            }
            Ok(())
        }
        Cmd::Retained { drop: None } => {
            // what is read here with no role there
            let mut out = Vec::new();
            for t in held(&db, db.node_root())? {
                if db.role(t)?.is_none() && !db.aspects(t)?.is_empty() {
                    out.push(t.to_uri());
                }
            }
            ctx.list(&out)
        }
        Cmd::Link(LinkCmd::Make { t, role, until, single_use }) => make_link(ctx, &t, &role, LinkOpts { until: opt_ts(&until)?, single_use }),
        Cmd::Link(LinkCmd::Locator { t }) => {
            let t = ctx.tid(&t)?;
            ctx.one("link", db.locator(t)?)
        }
        Cmd::Link(LinkCmd::Redeem { link, in_ }) => redeem(ctx, &link, in_.as_deref()).map(drop),
        Cmd::Link(LinkCmd::Ls { t }) => {
            let mut ls = db.links()?;
            if let Some(t) = t {
                let t = ctx.tid(&t)?;
                ls.retain(|l| l.target() == t);
            }
            let raw = ctx.g.raw;
            let line = |l: &osis::Link| {
                let o = l.opts();
                format!("{} {} {} {} {}", link_id(l), link_role(&db, l), until_text(raw, o.until), if o.single_use { "single-use" } else { "-" }, l.target().to_uri())
            };
            let lines: Vec<String> = ls.iter().map(line).collect();
            ctx.emit(&lines, links_j(&db, &ls))
        }
        Cmd::Link(LinkCmd::End { id }) => {
            let id = ctx.actor(&id)?;
            let Some(l) = db.links()?.into_iter().find(|l| l.actor() == Some(id)) else { return Err(exit(3, format!("no link {id} is listed here"))) };
            Ok(db.set_role(l.target(), id, None, RoleOpts::default())?)
        }
        Cmd::Contact(ContactCmd::Link { until }) => {
            let a = ctx.account()?.realm();
            let l = a.contact_link(&db, opt_ts(&until)?)?;
            ctx.one("link", l)
        }
        Cmd::Contact(ContactCmd::Rm { actor }) => {
            let (a, who) = (ctx.account()?.realm(), ctx.actor(&actor)?);
            if a.profile_of(&db, who)?.is_none() {
                return Err(exit(3, "no such contact"));
            }
            Ok(a.remove_contact(&db, who)?)
        }
        Cmd::Contact(ContactCmd::Profile { actor }) => {
            let a = ctx.account()?.realm();
            let p = match actor {
                Some(x) => a.profile_of(&db, ctx.actor(&x)?)?,
                None => a.profile(&db)?,
            };
            match p {
                Some(p) => ctx.one("profile", p.to_uri()),
                None => Err(exit(3, "no profile known for that actor")),
            }
        }
        Cmd::Contact(ContactCmd::Add { link }) => {
            let c: osis::Link = ctx.arg_text(&link)?.parse()?;
            let account = ctx.account()?;
            let a = confirm(ctx, account.realm().add_contact(&db, &c))?;
            ctx.one("actor", a)
        }
        Cmd::Forks(ForkCmd::Ls) => {
            let (forks, left) = db.forks()?;
            let (mut lines, mut js) = (Vec::new(), Vec::new());
            for (n, f) in forks.iter().enumerate() {
                let mut of = Vec::new();
                for t in f {
                    let actor = t.from.map_or("keys".into(), |a| a.to_string());
                    lines.push(format!("{} {} {} {} {actor}{}", n + 1, t.commit, t.thing.map_or("-".into(), |t| t.to_uri()), t.author, if t.stands { " stands" } else { "" }));
                    let roles = t.roles.iter().map(|(a, r)| J::obj([("actor", J::id(a)), ("role", J::str(r.name()))])).collect();
                    of.push(J::obj([("commit", J::str(t.commit.to_string())), ("thing", J::opt(t.thing.map(J::tid))), ("author", J::id(t.author)), ("took", J::str(actor)), ("stands", J::Bool(t.stands)), ("roles", J::Arr(roles))]));
                }
                js.push(J::Arr(of));
            }
            if left > 0 {
                lines.push(format!("{left} left out"));
            }
            ctx.emit(&lines, J::obj([("forks", J::Arr(js)), ("left_out", J::int(left as i64))]))
        }
        Cmd::Forks(ForkCmd::Choose { commit, took }) => {
            let from = if took == "keys" { None } else { Some(ctx.actor(&took)?) };
            let id = parse_id(&commit)?;
            let t = db.forks()?.0.into_iter().flatten().find(|t| t.commit == id && t.from == from).ok_or_else(|| exit(7, "no fork here has that party"))?;
            Ok(db.choose_side(&t)?)
        }
        Cmd::Status { t, watch } => {
            let t = t.map(|t| ctx.tid(&t)).transpose()?;
            if watch {
                return watch_read(ctx, None, status_out, move |r| stands(r, t));
            }
            let (l, j) = status_out(&stands(&db, t)?);
            ctx.emit(&l, j)
        }
        Cmd::Sync { thing } => {
            let t = thing.map_or(Ok(db.node_root()), |t| ctx.tid(&t))?;
            match synced(ctx, &[t])? {
                true => Ok(()),
                false => Err(Error::Network("timed out".into()).into()),
            }
        }
        Cmd::Inspect(i) => inspect(ctx, i),
        Cmd::Notifications { follow } => notifications(ctx, follow, false),
    }
}

/// `link make`: prints the link; it waits for nobody (notes/cli.md Delivering
/// commands).
pub fn make_link(ctx: &mut Ctx<'_>, t: &str, role: &str, o: LinkOpts) -> anyhow::Result<()> {
    let t = ctx.tid(t)?;
    let l = ctx.db.make_link(t, parse_role(role)?, ctx.home()?, o)?;
    ctx.one("link", l)
}

/// `link redeem`: prints the thing joined.
pub fn redeem(ctx: &mut Ctx<'_>, link: &str, held_from: Option<&str>) -> anyhow::Result<Tid> {
    let l: osis::Link = ctx.arg_text(link)?.parse()?;
    let held_from = held_from.map_or_else(|| ctx.home(), |h| ctx.tid(h))?;
    let t = confirm(ctx, ctx.db.redeem(&l, held_from))?;
    if held_from != ctx.db.node_root() && ctx.db.role(t)? == Some(Role::Sync) {
        eprintln!("note: kept in a blind store as this account: who knows this node by its address alone will not find it here. On a server, grant its node instead and redeem with --in root");
    }
    ctx.one("tid", t.to_uri())?;
    Ok(t)
}

fn whoami(ctx: &mut Ctx<'_>) -> anyhow::Result<()> {
    let db = ctx.db.clone();
    let store = match &ctx.sel {
        osis::internals::Place::Dir(d) => d.display().to_string(),
        osis::internals::Place::Memory(_) => "(memory)".into(),
    };
    let sw = format!("osis {}", env!("CARGO_PKG_VERSION"));
    let (me, home) = (ctx.me()?, ctx.home().ok());
    let mut lines = vec![format!("me\t{me}")];
    lines.extend(home.map(|h| format!("home\t{}", h.to_uri())));
    lines.extend([format!("node\t{}", db.node_actor()), format!("root\t{}", db.node_root().to_uri()), format!("store\t{store}"),  format!("software\t{sw}")]);
    ctx.emit(&lines, J::obj([("me", J::id(me)), ("home", J::opt(home.map(J::tid))), ("node", J::id(db.node_actor())), ("root", J::tid(db.node_root())), ("store", J::str(store)), ("software", J::str(sw))]))
}

fn get(ctx: &mut Ctx<'_>, t: &str, ak: &str, path: Option<&str>, stream: bool, len: bool) -> anyhow::Result<()> {
    let t = ctx.tid(t)?;
    let key = ctx.aspect_key(ak)?;
    let db = ctx.db.clone();
    if stream || len {
        let p = write::path(ctx, t, &key, path.unwrap_or(""), false)?;
        let s = db.at(t, key.clone()).path::<Value>(p).stream()?;
        let Some(mut s) = s else { return Err(absent(t, ak)) };
        if len {
            let n = std::io::Seek::seek(&mut s, std::io::SeekFrom::End(0))?;
            return ctx.emit(&[n.to_string()], J::obj([("len", J::int(n))]));
        }
        std::io::copy(&mut s, &mut *ctx.out)?;
        return Ok(());
    }
    let (v, pty) = match path {
        None | Some("") => (db.at(t, key.clone()).get()?, write::type_of(&AnyKey::Aspect(key))),
        Some(p) => {
            let p = write::path(ctx, t, &key, p, false)?;
            let pty = write::type_at(&AnyKey::Aspect(key.clone()), &p);
            (db.at(t, key).path::<Value>(p).get()?, pty)
        }
    };
    let Some(v) = v else { return Err(absent(t, ak)) };
    let (s, j) = show_value(ctx, &v, pty.as_ref());
    ctx.emit(&[s], j)
}

/// `get` of what reads as absent here: exit 3, saying so.
fn absent(t: Tid, ak: &str) -> anyhow::Error {
    exit(3, format!("absent: {ak} of {}", t.to_uri()))
}

fn edit(ctx: &mut Ctx<'_>, t: &str, ak: &str, base: Option<String>) -> anyhow::Result<()> {
    let t = ctx.tid(t)?;
    let key = ctx.aspect_key(ak)?;
    let db = ctx.db.clone();
    let ty = write::type_of(&AnyKey::Aspect(key.clone()));
    let ty = ty.as_ref();
    let (base, new) = match base {
        Some(b) => {
            let base = ctx.value(&b, ty)?;
            let new = ctx.value("-", ty)?;
            (base, new)
        }
        None if ctx.tty => {
            let cur = db.at(t, key.clone()).get()?.ok_or_else(|| exit(3, "absent: nothing to edit (use set)"))?;
            let shown = text::print(&cur, if ctx.g.raw { None } else { ty });
            let editor = std::env::var("EDITOR").unwrap_or_else(|_| "vi".into());
            let edited = edit_in(&edit_dir(), &editor, &format!("{shown}\n"))?;
            let al = |w: &str| ctx.alias(w);
            let new = text::parse(edited.trim(), ty, &al).map_err(|e| usage(format!("bad value: {e}")))?;
            (cur, new)
        }
        None => return Err(usage("off a terminal, edit needs --base VALUE and the new value on stdin")),
    };
    let mut w = db.write();
    w.at(t, key.clone()).edit(&base, &new)?;
    let done = w.commit()?;
    emit_commit(ctx, done)
}

/// Where `edit`'s temp file goes: the per-user runtime directory (owner-only, usually in
/// memory) when there is one, else the temp directory.
fn edit_dir() -> std::path::PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty()).map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

/// Runs `editor` on a temp file holding `text`; returns what it saved. The file (plaintext of
/// the value) is removed whatever happens.
fn edit_in(dir: &std::path::Path, editor: &str, text: &str) -> anyhow::Result<String> {
    let f = edit_file(dir, text)?;
    let st = std::process::Command::new(editor).arg(&f).status();
    let edited = std::fs::read_to_string(&f);
    let _ = std::fs::remove_file(&f);
    if !st.map_err(|e| anyhow!("{editor}: {e}"))?.success() {
        return Err(anyhow!("{editor} failed"));
    }
    Ok(edited?)
}

/// A new temp file (`create_new`, random name, owner-only) holding `text`.
fn edit_file(dir: &std::path::Path, text: &str) -> anyhow::Result<std::path::PathBuf> {
    use std::hash::{BuildHasher, Hasher};
    for _ in 0..16 {
        let r = std::collections::hash_map::RandomState::new().build_hasher().finish();
        let f = dir.join(format!("osis-edit-{r:016x}.txt"));
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        match o.open(&f) {
            Ok(mut h) => {
                if let Err(e) = std::io::Write::write_all(&mut h, text.as_bytes()) {
                    let _ = std::fs::remove_file(&f);
                    return Err(e.into());
                }
                return Ok(f);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(anyhow!("{}: {e}", f.display())),
        }
    }
    Err(anyhow!("cannot create a temp file"))
}

fn write_script(ctx: &mut Ctx<'_>) -> anyhow::Result<()> {
    let mut src = String::new();
    ctx.stdin.read_to_string(&mut src)?;
    let lines = write::script(&src)?;
    let db = ctx.db.clone();
    let mut w = db.write();
    let mut did = Did::default();
    for (n, c) in &lines {
        write::apply(ctx, &mut w, c, &mut did).with_context(|| format!("line {n}"))?;
    }
    let done = w.commit()?;
    let commit = done.map(|c| c.to_string());
    let mut text = vec![commit.clone().unwrap_or_else(|| "-".into())];
    let mut vars = Vec::new();
    for (name, t) in &did.created {
        if !name.is_empty() {
            text.push(format!("{name}\t{}", t.to_uri()));
            vars.push((name.clone(), J::tid(*t)));
        }
    }
    ctx.emit(&text, J::obj([("commit", J::opt(commit.map(J::str))), ("tids", J::Obj(vars))]))
}

fn show(ctx: &mut Ctx<'_>, t: &str, width: usize) -> anyhow::Result<()> {
    let db = ctx.db.clone();
    let t = ctx.tid(t)?;
    let aks = db.aspects(t)?;
    if aks.is_empty() {
        return Err(Error::UnknownThing(t).into());
    }
    let mut lines = vec![format!("tid\t{}", t.to_uri())];
    let mut fields = Vec::new();
    for ak in &aks {
        if ak.signal() {
            lines.push(format!("{ak}\t(fired: osis history {} {ak})", t.to_uri()));
            fields.push((ak.to_string(), J::Null));
            continue;
        }
        let key = ctx.aspect_key(ak.as_str())?;
        let (s, j) = match db.at(t, key.clone()).get() {
            Ok(Some(v)) => show_value(ctx, &v, write::type_of(&AnyKey::Aspect(key)).as_ref()),
            // a value its schema does not read (a `mismatch` notification): shown untyped
            Ok(None) => match db.at(t, untyped(ak)).get() {
                Ok(Some(v)) => show_value(ctx, &v, None),
                _ => ("(absent)".to_string(), J::Null),
            },
            Err(e) => (format!("(error: {e})"), J::obj([("error", J::str(e.to_string()))])),
        };
        lines.push(format!("{}\t{}", ak.as_str(), truncate(s, width)));
        fields.push((ak.as_str().to_string(), j));
    }
    let role = db.role(t)?;
    lines.push(format!("role\t{}", role.map_or("none", Role::name)));
    let j = J::obj([
        ("tid", J::tid(t)),
        ("aspects", J::Obj(fields)),
        ("role", J::opt(role.map(|r| J::str(r.name())))),
    ]);
    ctx.emit(&lines, j)
}

/// A line of `watch`: what `ak` of `t` reads, its value printed by type `ty`, else by its aspect's.
fn change_line(ctx: &Ctx<'_>, t: Tid, ak: &osis::Ak, v: &osis::Result<Option<Value>>, initial: bool, ty: Ty<'_>) -> String {
    let own = write::type_of(&ctx.key(ak));
    let ty = ty.or(own.as_ref());
    let (vt, vj) = match v {
        Ok(Some(v)) => show_value(ctx, v, ty),
        Ok(None) => ("(absent)".into(), J::Null),
        Err(e) => (format!("(error: {e})"), J::obj([("error", J::str(e.to_string()))])),
    };
    if ctx.g.json {
        J::obj([("tid", J::tid(t)), ("ak", J::str(ak.as_str())), ("initial", J::Bool(initial)), ("value", vj)]).text()
    } else {
        format!("{} {} {vt}", if initial { "initial" } else { "changed" }, ak.as_str())
    }
}

/// Prints what `read` reads, one line each time (`show`'s lines joined, or its JSON), until
/// `count` changes or `--timeout`: the first, what it is now, printed but not counted.
fn watch_read<T>(
    ctx: &mut Ctx<'_>,
    count: Option<usize>,
    show: impl Fn(&T) -> (Vec<String>, J) + Send + 'static,
    read: impl Fn(&Reads) -> osis::Result<T> + Send + 'static,
) -> anyhow::Result<()> {
    let (tx, rx) = mpsc::channel();
    let (json, mut initial) = (ctx.g.json, true);
    let _watch = ctx.db.watch(move |w| {
        let (l, j) = w.read(&read).map_or_else(|e| (vec![format!("(error: {e})")], J::obj([("error", J::str(e.to_string()))])), |p| show(&p));
        let _ = tx.send((if json { j.text() } else { l.join(", ") }, !std::mem::take(&mut initial)));
    });
    stream(ctx, rx, count, "change", false, |_, l| Ok(l))
}

/// What a stream waits on: an item, its source gone, or SIGINT/SIGTERM.
enum Ev<T> {
    Item(T),
    End,
    Stop,
}

/// What the next SIGINT/SIGTERM does: stop the stream running. With none (none running, or the
/// one running already told), the process ends at once, as a kill.
static STOP: std::sync::Mutex<Option<Box<dyn FnOnce() + Send>>> = std::sync::Mutex::new(None);

/// While it lives, SIGINT/SIGTERM calls `stop`. The handler, once installed, stays.
struct OnStop;

impl OnStop {
    fn new(stop: impl FnOnce() + Send + 'static) -> anyhow::Result<OnStop> {
        use signal_hook::consts::{SIGINT, SIGTERM};
        static INSTALLED: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
        INSTALLED
            .get_or_init(|| {
                let mut s = signal_hook::iterator::Signals::new([SIGINT, SIGTERM]).map_err(|e| e.to_string())?;
                std::thread::spawn(move || {
                    for sig in s.forever() {
                        match STOP.lock().unwrap_or_else(|e| e.into_inner()).take() {
                            Some(stop) => stop(),
                            None => std::process::exit(128 + sig),
                        }
                    }
                });
                Ok(())
            })
            .clone()
            .map_err(|e| anyhow!("signal handler: {e}"))?;
        *STOP.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(stop));
        Ok(OnStop)
    }
}

impl Drop for OnStop {
    fn drop(&mut self) {
        STOP.lock().unwrap_or_else(|e| e.into_inner()).take();
    }
}

/// Prints items from `rx` until `count` of them, `--timeout` (none by default), SIGINT/SIGTERM,
/// or the senders are gone. `line` prints an item and says whether it counts toward `count` (an
/// initial value does not), or ends the stream with why. `--timeout` counts from once the callbacks due at the call (the
/// initial values) have run, so it bounds only the wait for changes. `best_effort`: write errors
/// are ignored (the lines are notifications, not what the command is run for). A signal ends it
/// as its timeout would without `--count`: the command closes its store and exits 0.
pub fn stream<T: Send + 'static>(ctx: &mut Ctx<'_>, rx: mpsc::Receiver<T>, count: Option<usize>, what: &str, best_effort: bool, line: impl Fn(&Ctx<'_>, T) -> anyhow::Result<(String, bool)>) -> anyhow::Result<()> {
    let limit = crate::timeout_of(&ctx.g, None)?;
    // items and a signal on one channel: the items forwarded, their source's end told as `End`;
    // those sent by the time it settled (the initial values) moved first, so a deadline cannot
    // pass them by
    let (tx, evs) = mpsc::channel::<Ev<T>>();
    let _on_stop = OnStop::new({
        let tx = tx.clone();
        move || drop(tx.send(Ev::Stop))
    })?;
    let _ = ctx.db.settle();
    while let Ok(x) = rx.try_recv() {
        let _ = tx.send(Ev::Item(x));
    }
    std::thread::spawn(move || {
        for x in rx {
            if tx.send(Ev::Item(x)).is_err() {
                return;
            }
        }
        let _ = tx.send(Ev::End);
    });
    let end = deadline(limit);
    let mut n = 0;
    while count.is_none_or(|c| n < c) {
        let r = match end {
            None => evs.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected),
            Some(e) => evs.recv_timeout(e.saturating_duration_since(Instant::now())),
        };
        match r {
            Ok(Ev::Item(x)) => {
                let (l, counts) = line(ctx, x)?;
                let w = ctx.line(&l).and_then(|()| Ok(ctx.out.flush()?));
                if !best_effort {
                    w?;
                }
                n += usize::from(counts);
            }
            Err(mpsc::RecvTimeoutError::Timeout) if count.is_some() => return Err(exit(6, format!("timed out after {n} {what}(s)"))),
            Ok(Ev::End | Ev::Stop) | Err(_) => return Ok(()),
        }
    }
    Ok(())
}

/// The key of value aspect `ak`, by no schema.
fn untyped(ak: &osis::Ak) -> Aspect<Value> {
    Aspect::read(ak.clone(), None)
}

/// What each aspect asked for reads now.
type Read = std::collections::BTreeMap<osis::Ak, osis::Result<Option<Value>>>;
type ReadFn = Box<dyn Fn(&Reads) -> osis::Result<Read> + Send>;

fn watch(ctx: &mut Ctx<'_>, t: &str, ak: Option<&str>, path: Option<&str>, count: Option<usize>) -> anyhow::Result<()> {
    let t = ctx.tid(t)?;
    // the type the values print by: the aspect's, or the one at the path
    let mut pty = None;
    let read: ReadFn = match ak {
        Some(ak) => {
            let a = parse_ak(ak, "AK")?;
            if a.signal() {
                return Err(usage(format!("{ak} is a signal: it has no value to watch; `history T AK --follow` prints its fires")));
            }
            let key = ctx.aspect_key(ak)?;
            match path {
                None | Some("") => {
                    pty = write::type_of(&AnyKey::Aspect(key));
                    Box::new(move |r| Ok([(a.clone(), r.at(t, untyped(&a)).get())].into()))
                }
                Some(p) => {
                    let p = write::path(ctx, t, &key, p, false)?;
                    pty = write::type_at(&AnyKey::Aspect(key.clone()), &p);
                    // (a path the schema does not have)
                    ctx.db.at(t, key.clone()).path::<Value>(p.clone()).get()?;
                    Box::new(move |r| Ok([(a.clone(), r.at(t, key.clone()).path::<Value>(p.clone()).get())].into()))
                }
            }
        }
        None => Box::new(move |r| Ok(r.aspects(t)?.into_iter().filter(|a| !a.signal()).map(|a| (a.clone(), r.at(t, untyped(&a)).get())).collect())),
    };
    let (tx, rx) = mpsc::channel();
    let mut last: Option<Read> = None;
    let _watch = ctx.db.watch(move |w| {
        // (one that fails whole, as a lost node does, is each aspect's)
        let now = w.read(&read).unwrap_or_else(|e| last.iter().flatten().map(|(a, _)| (a.clone(), Err(e.clone()))).collect());
        let before = last.take().unwrap_or_default();
        let gone = before.keys().filter(|a| !now.contains_key(a)).map(|a| (a.clone(), Ok(None)));
        let initial = before.is_empty();
        for (a, v) in now.iter().filter(|(a, v)| before.get(a) != Some(v)).map(|(a, v)| (a.clone(), v.clone())).chain(gone) {
            let _ = tx.send((a, v, initial));
        }
        last = Some(now);
    });
    stream(ctx, rx, count, "change", false, |ctx, (a, v, initial)| Ok((change_line(ctx, t, &a, &v, initial, pty.as_ref()), !initial)))
}

/// A place printed by `history`.
fn parse_place(s: &str) -> anyhow::Result<osis::Place> {
    s.parse().map_err(|_| usage(format!("not a place printed by history: {s:?}")))
}

/// A page of the commits in `of`, or with `--follow` each from now on: of one signal each fire that reads otherwise, else
/// each that the newest page shows anew or otherwise.
fn history(ctx: &mut Ctx<'_>, of: Scope, l: &ListArgs) -> anyhow::Result<()> {
    let db = ctx.db.clone();
    if l.follow {
        let (tx, rx) = mpsc::channel::<osis::Result<osis::Commit>>();
        let signal = match &of {
            Scope::Aspects(v) => match v.as_slice() {
                [(t, ak)] => match AnyKey::untyped(ak) {
                    AnyKey::Signal(k) => Some((*t, k)),
                    AnyKey::Aspect(_) => None,
                },
                _ => None,
            },
            _ => None,
        };
        // one of the two
        let (_watch, _hearing) = match signal {
            Some((t, k)) => (None, Some(db.on_fire(t, k, move |c| drop(tx.send(c))))),
            None => {
                let max = l.max;
                let mut seen: Option<std::collections::HashMap<CommitId, osis::Commit>> = None;
                (Some(db.watch(move |w| {
                    let page = match w.read(|r| r.history(&of, Start::Newest, max)) {
                        Ok(p) => p,
                        Err(e) => return drop(tx.send(Err(e))),
                    };
                    let (first, before) = (seen.is_none(), seen.take().unwrap_or_default());
                    for c in page.items.iter().rev().filter(|c| !first && before.get(&c.id) != Some(c)) {
                        let _ = tx.send(Ok(c.clone()));
                    }
                    seen = Some(page.items.into_iter().map(|c| (c.id, c)).collect());
                })), None)
            }
        };
        return stream(ctx, rx, l.count, "commit", false, |ctx, c| {
            let (text, j, counts) = match c {
                Ok(c) => (commit_line(ctx, &c), commit_j(&c), true),
                Err(e) => (format!("missed: {e}"), J::obj([("missed", J::str(e.to_string()))]), false),
            };
            Ok((if ctx.g.json { j.text() } else { text }, counts))
        });
    }
    let from = match (&l.before, &l.after) {
        (Some(p), _) => Start::Before(parse_place(p)?),
        (_, Some(p)) => Start::After(parse_place(p)?),
        _ if l.oldest => Start::Oldest,
        _ => Start::Newest,
    };
    let authors: Vec<osis::ActorId> = l.author.iter().map(|a| ctx.actor(a)).collect::<anyhow::Result<_>>()?;
    let kinds: Vec<&str> = l.kind.iter().map(|k| parse_in(&KINDS.map(|k| (k, k)), "kind", k)).collect::<anyhow::Result<_>>()?;
    let wanted = |c: &osis::Commit| (authors.is_empty() || authors.contains(&c.author)) && (kinds.is_empty() || kinds.contains(&kind(c))) && l.in_effect.is_none_or(|e| e == c.in_effect);
    // one past what was asked for says whether there is more
    let (older, mut from, mut found) = (matches!(from, Start::Newest | Start::Before(_)), from, Vec::new());
    while found.len() <= l.max {
        let page = db.history(&of, from, l.max.saturating_add(1))?;
        let Some(last) = page.items.last() else { break };
        from = if older { Start::Before(last.place) } else { Start::After(last.place) };
        found.extend(page.items.into_iter().filter(wanted));
        if !page.more {
            break;
        }
    }
    let more = found.len() > l.max;
    found.truncate(l.max);
    let lines: Vec<String> = found.iter().map(|c| commit_line(ctx, c)).collect();
    let commits = J::Arr(found.iter().map(commit_j).collect());
    ctx.emit(&lines, J::obj([("commits", commits), ("more", J::Bool(more))]))
}

/// What `history --kind` tells apart.
const KINDS: [&str; 3] = ["content", "revert", "role"];

fn kind(c: &osis::Commit) -> &'static str {
    if c.reverts.is_some() {
        "revert"
    } else if c.parts().all(|(_, ak, _)| *ak == osis::core::GRANTS.name()) {
        "role"
    } else {
        "content"
    }
}

/// A thing, one aspect of it, or several.
fn scope(ctx: &Ctx<'_>, t: Option<&str>, ak: Option<&str>, aspect: &[String]) -> anyhow::Result<Scope> {
    Ok(match (t, ak) {
        (Some(t), None) => Scope::Thing(ctx.tid(t)?),
        (Some(t), Some(ak)) => Scope::Aspects(vec![(ctx.tid(t)?, parse_ak(ak, "AK")?)]),
        _ => Scope::Aspects(aspect.chunks(2).map(|p| Ok((ctx.tid(&p[0])?, parse_ak(&p[1], "AK")?))).collect::<anyhow::Result<_>>()?),
    })
}

fn body_text(b: &osis::Body<Value>) -> String {
    match b {
        osis::Body::Value(Some(v)) => format!("{v:?}"),
        osis::Body::Value(None) => "no-whole-value".to_string(),
        osis::Body::TooLarge => "too-large".to_string(),
        osis::Body::Purged(by) => format!("purged by={}", by.map_or_else(|| "?".to_string(), |a| a.to_string())),
        osis::Body::NotHere => "not-here".to_string(),
    }
}

/// One line per commit: place, time, author, in effect or reverted, what it reverts, who wrote as the author, then
/// each part `T/AK body`.
fn commit_line(ctx: &Ctx<'_>, c: &osis::Commit) -> String {
    let mut l = format!("{} {} {} {}", c.place, ts_text(ctx.g.raw, c.time.0), c.author, if c.in_effect { "in-effect" } else { "reverted" });
    if let Some(r) = &c.reverts {
        l += &format!(" reverts={r}");
    }
    if !c.behind.is_empty() {
        l += &format!(" behind={}", c.behind.iter().map(ToString::to_string).collect::<Vec<_>>().join(","));
    }
    for (t, ak, p) in c.parts() {
        l += &format!(" | {}{} {}", t.to_uri(), ak.as_str(), body_text(&p.body));
        if let Some(e) = &p.edited {
            l += &format!(" edited={e}");
        }
    }
    l
}

fn commit_j(c: &osis::Commit) -> J {
    let parts = c.parts().map(|(t, ak, p)| J::obj([("thing", J::tid(t)), ("ak", J::str(ak.as_str())), ("body", J::str(body_text(&p.body))), ("edited", p.edited.map_or(J::Null, |e| J::str(e.to_string())))])).collect();
    J::obj([
        ("place", J::str(c.place.to_string())),
        ("commit", J::str(c.id.to_string())),
        ("time", J::int(c.time.0)),
        ("author", J::id(c.author)),
        ("behind", J::strs(&c.behind)),
        ("in_effect", J::Bool(c.in_effect)),
        ("reverts", J::opt(c.reverts.as_ref().map(|r| J::str(r.to_string())))),
        ("parts", J::Arr(parts)),
    ])
}

fn undo(ctx: &mut Ctx<'_>, on: &crate::args::UndoOn, redo: bool) -> anyhow::Result<()> {
    let of = scope(ctx, on.t.as_deref(), on.ak.as_deref(), &on.aspect)?;
    // (of a process that only now began, nothing is remembered)
    let u = osis_undo::Undo::default();
    if on.next {
        let c = match u.next(&ctx.db, &ctx.db, &of, redo)? {
            Some(c) => ctx.db.history(&Scope::Commit(c), Start::Oldest, 1)?.items,
            None => Vec::new(),
        };
        let lines: Vec<String> = c.iter().map(|c| commit_line(ctx, c)).collect();
        return ctx.emit(&lines, J::Arr(c.iter().map(commit_j).collect()));
    }
    match if redo { u.redo(&ctx.db, &of)? } else { u.undo(&ctx.db, &of)? } {
        Some(c) => emit_commit(ctx, Some(c)),
        None => Err(exit(3, if redo { "nothing to redo" } else { "nothing to undo" })),
    }
}

fn grants_out(r: &std::collections::BTreeMap<osis::ActorId, Grant>) -> (Vec<String>, J) {
    let lines = r.iter().map(|(m, e)| {
        format!("{} {}{}{}", m, e.role.name(), if e.may_grant { " may-grant" } else { "" }, if e.history { "" } else { " from-now" })
    });
    let j = r.iter().map(|(m, e)| J::obj([("actor", J::id(m)), ("role", J::str(e.role.name())), ("may_grant", J::Bool(e.may_grant)), ("from_now", J::Bool(!e.history))]));
    (lines.collect(), J::Arr(j.collect()))
}

/// How `t` syncs, or everything here and each thing of it.
struct Stands {
    whole: osis::Status,
    /// None: not here yet.
    each: Vec<(Tid, Option<osis::Status>)>,
}

fn stands(r: &Reads, t: Option<Tid>) -> osis::Result<Stands> {
    let root = r.node_root();
    let each = match t {
        Some(_) => Vec::new(),
        None => held(r, root)?.into_iter().map(|t| match r.status(t) {
            Ok(s) => Ok((t, Some(s))),
            Err(Error::UnknownThing(_)) => Ok((t, None)),
            Err(e) => Err(e),
        }).collect::<osis::Result<_>>()?,
    };
    Ok(Stands { whole: r.status(t.unwrap_or(root))?, each })
}

/// What `root` reaches by strong references, `root` first: what a node holds. What lies behind a thing it keeps and may not
/// read is not found.
fn held(r: &Reads, root: Tid) -> osis::Result<Vec<Tid>> {
    let (mut out, mut seen) = (vec![root], std::collections::HashSet::from([root]));
    let mut at = 0;
    while let Some(t) = out.get(at).copied() {
        at += 1;
        let mut note = |v: &Value| if let Value::Strong(x) = v && seen.insert(*x) {
            out.push(*x);
        };
        for ak in r.aspects(t)?.into_iter().filter(|a| !a.ephemeral()) {
            if !ak.signal() {
                r.at(t, untyped(&ak)).get()?.iter().for_each(|v| v.each_reference_or_link(&mut note));
                continue;
            }
            let (of, mut from) = (Scope::Aspects(vec![(t, ak)]), Start::Newest);
            loop {
                let page = r.history(&of, from, usize::MAX)?;
                for (_, _, p) in page.items.iter().flat_map(|c| c.parts()) {
                    if let osis::Body::Value(Some(v)) = &p.body {
                        v.each_reference_or_link(&mut note);
                    }
                }
                match page.items.last().filter(|_| page.more) {
                    Some(c) => from = Start::Before(c.place),
                    None => break,
                }
            }
        }
    }
    Ok(out)
}

/// Whose writes left the node stranded.
fn stranded_by(s: &osis::Status) -> Vec<osis::ActorId> {
    if let SyncState::Stranded(by) = &s.state { by.iter().copied().collect() } else { Vec::new() }
}

fn status_out(s: &Stands) -> (Vec<String>, J) {
    let of = |s: &osis::Status| {
        let state = match &s.state {
            SyncState::Synced => "synced",
            SyncState::Syncing => "syncing",
            SyncState::NotConnected => "waiting for a node",
            SyncState::Stranded(_) => "stranded",
        };
        let full = if s.full { ", a connected node takes no more for now" } else { "" };
        let by = stranded_by(s).iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
        format!("{state}{full}{}", if by.is_empty() { by } else { format!(", by {by}") })
    };
    let fields = |s: &osis::Status| [("connected", J::Bool(s.connected)), ("state", J::str(format!("{:?}", s.state).split('(').next().unwrap_or_default())), ("full", J::Bool(s.full)), ("stranded_by", J::strs(stranded_by(s)))];
    let mut l = vec![if s.whole.connected { "connected" } else { "not connected" }.to_string(), of(&s.whole)];
    l.extend(s.each.iter().map(|(t, s)| format!("{} {}", t.to_uri(), s.as_ref().map_or("not here yet".into(), of))));
    let obj = |f: Vec<(&str, J)>| J::Obj(f.into_iter().map(|(k, v)| (k.to_string(), v)).collect());
    let things = s.each.iter().map(|(t, s)| obj(std::iter::once(("thing", J::tid(*t))).chain(s.iter().flat_map(fields)).collect()));
    (l, obj(fields(&s.whole).into_iter().chain([("things", J::Arr(things.collect()))]).collect()))
}

/// A notification kind's name, as `notifications` prints it.
fn kind_name(k: Option<osis::core::NotificationKind>) -> &'static str {
    use osis::core::NotificationKind as K;
    match k {
        Some(K::Fork) => "fork",
        Some(K::Stranded) => "stranded",
        Some(K::Refused) => "refused",
        Some(K::StoreReadable) => "store_readable",
        Some(K::LostAccess) => "lost_access",
        Some(K::OwnWriteInvalid) => "own_write_invalid",
        Some(K::Uncommitted) => "uncommitted",
        Some(K::NotHeld) => "not_held",
        Some(K::Mismatch) => "mismatch",
        Some(K::Unreadable) => "unreadable",
        Some(K::Parked) => "parked",
        Some(K::ClockSkew) => "clock_skew",
        Some(K::Callback) => "callback",
        Some(K::Fault) => "fault",
        Some(K::Unclosed) => "unclosed",
        None => "unknown",
    }
}

/// One notification as `notifications` prints it (text or a JSON line): its kind, count, message, details
/// and the things, actors and commit it names.
fn notification_line(n: &osis::core::Notification, json: bool) -> String {
    let kind = kind_name(n.kind);
    if json {
        J::obj([
            ("kind", J::str(kind)),
            ("count", J::int(n.count)),
            ("first", J::int(n.first.0)),
            ("last", J::int(n.last.0)),
            ("message", J::str(&n.message)),
            ("details", J::str(&n.details)),
            ("things", J::Arr(n.things.iter().map(|t| J::tid(t.0)).collect())),
            ("actors", J::strs(&n.actors)),
            ("commit", J::opt(n.commit.map(|c| J::str(c.to_string())))),
        ])
        .text()
    } else {
        // details may quote what a peer wrote: its control characters printed escaped, so it
        // cannot fake a line or drive the terminal
        let plain = |s: &str| -> String { s.chars().flat_map(|c| if c.is_control() { c.escape_default().collect::<Vec<_>>() } else { vec![c] }).collect() };
        let count = if n.count > 1 { format!(" (x{})", n.count) } else { String::new() };
        let details = if n.details.is_empty() { String::new() } else { format!(" [{}]", plain(&n.details)) };
        let named = |what: &str, v: Vec<String>| if v.is_empty() { String::new() } else { format!(" {what}={}", v.join(",")) };
        let things = named("things", n.things.iter().map(|t| t.0.to_uri()).collect());
        let actors = named("actors", n.actors.iter().map(ToString::to_string).collect());
        let commit = named("commit", n.commit.iter().map(ToString::to_string).collect());
        format!("{kind}{count}: {}{details}{things}{actors}{commit}", plain(&n.message))
    }
}

/// The notification a fire on the node root carries, as it reads now.
fn notification_of(node: Tid, c: &osis::Commit) -> Option<osis::core::Notification> {
    match c.at(node, osis::core::NOTIFICATION)?.body {
        osis::Body::Value(n) => n,
        _ => None,
    }
}

/// Prints the node's notifications kept so far, oldest first, or with `follow` then each one
/// fired or edited until `--timeout`. `best_effort` (`serve`): a failed write (a closed stdout)
/// is ignored, the command goes on.
fn notifications(ctx: &mut Ctx<'_>, follow: bool, best_effort: bool) -> anyhow::Result<()> {
    let db = ctx.db.clone();
    let json_out = ctx.g.json;
    let node = db.node_root();
    let (tx, rx) = mpsc::channel::<String>();
    // first, so nothing fired meanwhile is missed (one may show twice)
    let _sub = if follow {
        Some(db.on_fire(node, osis::core::NOTIFICATION, move |c| {
            if let Some(n) = c.ok().and_then(|c| notification_of(node, &c)) {
                let _ = tx.send(notification_line(&n, json_out));
            }
        }))
    } else {
        None
    };
    let (of, mut from) = (Scope::Aspects(vec![(node, osis::core::NOTIFICATION.name())]), Start::Oldest);
    loop {
        let page = db.history(&of, from, usize::MAX)?;
        for c in &page.items {
            if let Some(osis::Body::Value(Some(n))) = c.at(node, osis::core::NOTIFICATION).map(|p| p.body) {
                let l = notification_line(&n, json_out);
                match ctx.line(&l) {
                    Err(_) if best_effort => {}
                    r => r?,
                }
            }
        }
        match page.items.last() {
            Some(c) if page.more => from = Start::After(c.place),
            _ => break,
        }
    }
    if !follow {
        return Ok(());
    }
    stream(ctx, rx, None, "line", best_effort, |_, l| Ok((l, true)))
}

/// Copies notifications to `err` while it lives (`-v` on a command that syncs): best effort. What listens ends with it,
/// and the receiver's stream with that.
struct Verbose {
    _hearing: osis::Hearing,
}

impl Verbose {
    /// Listens; the lines go to the receiver, drained by the caller's thread.
    fn start(db: &Osis, json: bool) -> anyhow::Result<(Verbose, mpsc::Receiver<String>)> {
        let (tx, rx) = mpsc::channel();
        let node = db.node_root();
        let hearing = db.on_fire(node, osis::core::NOTIFICATION, move |c| {
            if let Some(n) = c.ok().and_then(|c| notification_of(node, &c)) {
                let _ = tx.send(notification_line(&n, json));
            }
        });
        Ok((Verbose { _hearing: hearing }, rx))
    }
}

fn inspect(ctx: &mut Ctx<'_>, i: InspectCmd) -> anyhow::Result<()> {
    let db = ctx.db.clone();
    let mut lines = Vec::new();
    match i {
        InspectCmd::Thing { t } => {
            let t = ctx.tid(&t)?;
            lines.push(format!("tid {} role={}", t.to_uri(), db.role(t)?.map_or("none", Role::name)));
            let aks = db.aspects(t)?;
            for ak in aks {
                let (changes, size, frag) = db.engine(|e| {
                    let ch = e.held_commits(&[(t, ak.clone())]);
                    let size = e.get(&t, &ak).ok().flatten().map(|v| osis_schema::osis_base::encode(&v).len());
                    let frag = e.state(&t, &ak).ok().flatten().map(|f| format!("{f:?}"));
                    (ch, size, frag)
                });
                lines.push(format!("aspect {} commits={} stored_size={}", ak.as_str(), changes.len(), size.map_or("-".into(), |s| s.to_string())));
                for c in changes {
                    let h = &c.header;
                    lines.push(format!("  commit {} kind={:?} ts={} author={}{}", CommitId::from(c.id), h.kind, h.ts.wall_ms().0, h.author(), h.undoes.map_or(String::new(), |u| format!(" undoes={}", CommitId::from(u)))));
                }
                if let Some(f) = frag {
                    lines.push(format!("  state {f}"));
                }
            }
            let (current, opens, due, missing) = db.engine(|e| e.keys_stand(&t));
            lines.push(format!("keys: opens {opens} of {current} current, rotation due: {due}, seals to add: {missing}"));
            for (m, e) in db.at(t, osis::core::GRANTS).get()?.unwrap_or_default() {
                lines.push(format!("actor {m} {e:?}"));
            }
        }
        InspectCmd::Commit { id } => {
            let id = osis::internals::CommitRaw::raw(&parse_id(&id)?);
            let h = db.engine(|e| e.header(&id)).ok_or_else(|| exit(3, "commit not held"))?;
            lines.push(format!("{h:#?}"));
            for (p, reason) in db.engine(|e| e.pending()) {
                if p == id {
                    lines.push(format!("pending {reason:?}"));
                }
            }
        }
    }
    ctx.list(&lines)
}

fn serve(ctx: &mut Ctx<'_>) -> anyhow::Result<()> {
    for a in ctx.db.addresses()? {
        ctx.one("address", a)?;
    }
    // that other commands on this store go through this one (notes/cli.md Design): a command run before would open the store
    // itself
    match crate::socket(&ctx.db) {
        Some(u) => ctx.one("socket", u)?,
        // (a socket directory another user made first costs the clients, never the daemon)
        None => if let osis::internals::Place::Dir(d) = &ctx.sel {
            let why = osis::internals::socket_url(d).err().map_or(String::new(), |e| format!(": {e}"));
            eprintln!("warning: serving without a client socket{why}");
        },
    }
    ctx.out.flush()?;
    // the address lines above are a hard failure; the notifications after them are best effort (a
    // caller that read only the addresses and closed the pipe does not end it)
    notifications(ctx, true, true)
}

/// `clients add|ls|rm|rotate` (notes/cli.md): `clients^.0` of this node.
fn clients(ctx: &mut Ctx<'_>, c: &ClientsCmd) -> anyhow::Result<()> {
    let db = ctx.db.clone();
    let root = db.node_root();
    let all = db.at(root, CLIENTS).get()?.unwrap_or_default();
    let known = |ctx: &Ctx<'_>, a: &str| -> anyhow::Result<(osis::ActorId, Client)> {
        let a = ctx.actor(a)?;
        Ok((a, all.get(&a).cloned().ok_or_else(|| exit(3, "no such client"))?))
    };
    match c {
        ClientsCmd::Add { kept_on, until } => {
            let kept_on = kept_on.as_ref().map_or_else(|| ctx.home(), |k| ctx.tid(k))?;
            let until = opt_ts(until)?;
            if until.is_some_and(|u| u <= crate::in_time(Duration::ZERO)) {
                return Err(usage("its end is not in the future"));
            }
            // its thing is made as whoever the one that keeps it is, so that a node which loses that serves it no more
            let admin = if kept_on == root { ctx.node()? } else { ctx.me()? };
            let mut w = db.write();
            let thing = w.create(admin, None)?;
            w.at(kept_on, osis::core::HOLDS).add(&osis::Strong(thing))?;
            w.commit()?;
            let actor = db.make_actor(thing)?;
            let secret = osis::Secret::random();
            let mut w = db.write();
            w.at(root, CLIENTS).path(osis::p![actor]).set(&Client { secret_hash: secret.hash(), until, thing: osis::Weak(thing) })?;
            w.commit()?;
            ctx.emit(&[format!("{actor} {secret}")], J::obj([("actor", J::id(actor)), ("secret", J::str(secret.to_string()))]))
        }
        ClientsCmd::Ls => {
            let lines = all.iter().map(|(a, c)| format!("{a} {}", until_text(ctx.g.raw, c.until))).collect::<Vec<_>>();
            let j = J::Arr(all.iter().map(|(a, c)| J::obj([("actor", J::id(a)), ("until", until_j(c.until))])).collect());
            ctx.emit(&lines, j)
        }
        ClientsCmd::Rm { actor } => {
            let (a, c) = known(ctx, actor)?;
            // this ends it, at once and whole; its entry then says nothing, and is taken out to be listed no more
            match db.destroy(c.thing.0) {
                Ok(()) | Err(Error::UnknownThing(_)) => {}
                Err(e) => return Err(e.into()),
            }
            let mut w = db.write();
            w.at(root, CLIENTS).path::<Client>(osis::p![a]).remove()?;
            w.commit()?;
            Ok(())
        }
        ClientsCmd::Rotate { actor } => {
            let (a, c) = known(ctx, actor)?;
            let secret = osis::Secret::random();
            let mut w = db.write();
            w.at(root, CLIENTS).path(osis::p![a]).set(&Client { secret_hash: secret.hash(), ..c })?;
            w.commit()?;
            ctx.one("secret", secret)
        }
    }
}

/// Reads and parses a schema file (exit 7 when it does not parse).
fn read_schema(file: &std::path::Path) -> anyhow::Result<osis_schema::Schema> {
    let src = std::fs::read_to_string(file).map_err(|e| usage(format!("{}: {e}", file.display())))?;
    osis_schema::parse(&crate::file_name(file), &src).map_err(|e| exit(7, e.to_string()))
}

fn schema_check(g: &crate::args::Global, file: &std::path::Path, out: &mut dyn std::io::Write) -> anyhow::Result<()> {
    let s = read_schema(file)?;
    if g.json {
        writeln!(out, "{}", J::obj([("revision", J::int(s.revision))]).text())?;
    } else {
        writeln!(out, "ok revision {}", s.revision)?;
    }
    Ok(())
}

fn schema_gen(file: &std::path::Path, dir: &std::path::Path, out: &mut dyn std::io::Write) -> anyhow::Result<()> {
    let g = osis_schema::generate_file(file).map_err(|e| exit(7, e.to_string()))?;
    let stem = file.file_stem().map(|f| f.to_string_lossy().into_owned()).unwrap_or_else(|| "schema".into());
    std::fs::create_dir_all(dir)?;
    let path = dir.join(format!("{stem}.rs"));
    std::fs::write(&path, &g.code).map_err(|e| anyhow!("{}: {e}", path.display()))?;
    for w in &g.warnings {
        eprintln!("warning: {w}");
    }
    writeln!(out, "{}", path.display())?;
    Ok(())
}

/// The store directory schemas register in.
fn schema_dir(sel: &osis::internals::Place) -> anyhow::Result<&std::path::Path> {
    let osis::internals::Place::Dir(d) = sel else { return Err(usage("schemas register with a store directory")) };
    Ok(d)
}

fn schema_reg(sel: &osis::internals::Place, file: &std::path::Path, add: bool) -> anyhow::Result<()> {
    let d = schema_dir(sel)?;
    crate::existing(d)?;
    let abs = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    let mut list = crate::registered(d)?;
    if add {
        read_schema(&abs)?;
        if !list.contains(&abs) {
            list.push(abs);
        }
    } else {
        let n = list.len();
        list.retain(|p| *p != abs && p != file);
        if list.len() == n {
            return Err(exit(3, format!("{} is not registered", file.display())));
        }
    }
    crate::save_registered(d, &list)
}

#[cfg(test)]
mod tests {
    // A wake that comes while the future is being polled brings another poll, though that poll
    // parked meanwhile and took the thread's park token (a blocking channel read does: `pair
    // offer` waited out its whole timeout on a grant that had come). The clock only tells the
    // wake's poll from one made as the limit passes.
    #[test]
    fn a_wake_during_a_poll_that_parks_polls_again() {
        let limit = std::time::Duration::from_secs(20);
        let (start, mut polls) = (std::time::Instant::now(), 0);
        let f = std::future::poll_fn(|cx| {
            polls += 1;
            if polls > 1 {
                return std::task::Poll::Ready(start.elapsed() < limit / 2);
            }
            cx.waker().wake_by_ref();
            std::thread::park();
            std::task::Poll::Pending
        });
        assert_eq!(super::race(Some(limit), f), Some(true), "polled again at the wake, not left to its limit");
    }

    // A notification's details may quote peer-written text: printed as text it is one line with
    // no control character (no faked line, no terminal escape).
    #[test]
    fn a_notification_prints_peer_text_as_one_plain_line() {
        let n = osis::core::Notification { kind: None, message: "m".into(), details: "x: \x1b[2J\nFAKE line".into(), count: 1, first: osis::Time(0), last: osis::Time(0), things: Vec::new(), actors: Vec::new(), commit: None };
        let line = super::notification_line(&n, false);
        assert!(!line.chars().any(char::is_control), "{line:?}");
        assert!(line.contains("FAKE line"), "{line:?}");
    }

    // `notifications` prints what a notification's kind names, by its field names, as text and JSON
    #[test]
    fn a_notification_prints_what_its_kind_names() {
        use osis::core::NotificationKind as K;
        let db = osis::Osis::in_memory(None).unwrap();
        let (a, b) = (db.node_root(), osis::Tid::from_bytes([7; 24]));
        let n = osis::core::Notification { kind: Some(K::NotHeld), message: "m".into(), details: String::new(), count: 1, first: osis::Time(0), last: osis::Time(0), things: vec![osis::Weak(a), osis::Weak(b)], actors: Vec::new(), commit: None };
        let line = super::notification_line(&n, false);
        assert_eq!(line, format!("not_held: m things={},{}", a.to_uri(), b.to_uri()));
        let line = super::notification_line(&n, true);
        assert!(line.contains("\"things\":[") && line.contains(&b.to_uri()), "{line}");
    }

    // notes/cli.md Network: a command that syncs is on the LAN, where whoever it waits for may be; any other
    // stays local. The delivering commands sync (notes/cli.md Delivering commands): with no runtime
    // their wait would fail at once.
    #[test]
    fn only_commands_that_sync_announce_notes_cli() {
        use crate::Network::{Node, None};
        use clap::Parser;
        for (args, want) in [
            (&["osis", "serve"][..], Node),
            (&["osis", "pair", "join", "x"], Node),
            (&["osis", "notifications", "--follow"], Node),
            (&["osis", "status", "--watch"], Node),
            (&["osis", "status"], Node),
            (&["osis", "notifications"], None),
            (&["osis", "link", "make", "t", "read"], Node),
            (&["osis", "grant", "t", "h", "read"], Node),
            (&["osis", "set-role", "t", "h", "none"], Node),
            (&["osis", "contact", "link"], Node),
            (&["osis", "leave", "t"], None),
            (&["osis", "sync"], Node),
            (&["osis", "get", "t", "a:b.0"], None),
        ] {
            let cli = crate::args::Cli::try_parse_from(args).unwrap();
            assert!(super::network(&cli.cmd) == want, "{args:?}");
        }
    }

    // notes/cli.md Network: `--no-lan`, on any command that syncs, keeps it off the LAN.
    #[test]
    fn no_lan_keeps_a_node_off_the_lan_notes_cli() {
        use clap::Parser;
        let lan = |c: &crate::args::Cli| crate::opening(&osis::internals::Place::Dir("x".into()), &c.g, super::network(&c.cmd), &[]).unwrap().net.unwrap().lan;
        for args in [&["osis", "--no-lan", "watch", "t", "a:b.0"][..], &["osis", "serve", "--no-lan"], &["osis", "--no-lan", "pair", "join", "x"]] {
            let cli = crate::args::Cli::try_parse_from(args).unwrap();
            assert!(!lan(&cli), "{args:?}");
        }
        let cli = crate::args::Cli::try_parse_from(["osis", "serve"]).unwrap();
        assert!(lan(&cli));
    }

    // notes/api.md Reading: `status` says that a node takes no more, in both forms.
    #[test]
    fn status_shows_a_full_node_notes_api() {
        let s = |state, full| osis::Status { connected: true, state, full };
        let t = osis::Tid::from_bytes([7; 24]);
        let (l, j) = super::status_out(&super::Stands { whole: s(osis::SyncState::Syncing, true), each: vec![(t, Some(s(osis::SyncState::Synced, false)))] });
        assert_eq!(l, ["connected", "syncing, a connected node takes no more for now", &format!("{} synced", t.to_uri())]);
        assert!(j.text().contains("\"full\":true"));
    }

    // notes/cli.md Design: `edit`'s temp file is new (`create_new`), randomly named, owner-only.
    #[test]
    fn edit_file_is_new_and_private_notes_cli() {
        let a = super::edit_file(&std::env::temp_dir(), "x").unwrap();
        let b = super::edit_file(&std::env::temp_dir(), "y").unwrap();
        assert_ne!(a, b);
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "x");
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&a).unwrap().permissions()) & 0o077, 0);
        let _ = std::fs::remove_file(a);
        let _ = std::fs::remove_file(b);
    }

    // notes/cli.md Design: `edit`'s temp file holds the value's plaintext; it is removed
    // whether the editor succeeds, fails or cannot start.
    #[cfg(unix)]
    #[test]
    fn edit_file_removed_notes_cli() {
        let d = std::env::temp_dir().join(format!("osis-cli-edit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(super::edit_in(&d, "true", "v").unwrap(), "v");
        assert!(super::edit_in(&d, "false", "v").is_err());
        assert!(super::edit_in(&d, "/nonexistent/editor", "v").is_err());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0, "temp file left behind");
        let _ = std::fs::remove_dir_all(&d);
    }

    // notes/cli.md Design: `--timeout 0` (no deadline) and huge timeouts do not overflow.
    #[test]
    fn deadline_never_overflows_plan_cli_2() {
        assert_eq!(super::deadline(None), None);
        assert_eq!(super::deadline(Some(std::time::Duration::MAX)), None);
    }
}
