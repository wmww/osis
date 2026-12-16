//! osis-chat-cli: the command-line tool `osis-chat`, chats over plain osis calls on schema/chat.osis
//! with osis-chat's creation, edit and arrival rules (notes/chat.md). Its flags, store, output and
//! exit codes are `osis`'s (osis-cli, notes/cli.md).
//! Layer 11 (notes/architecture.md).
#![forbid(unsafe_code)]
// The binary's crate: panics on programmer errors are allowed (notes/architecture.md §3).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use clap::{Parser, Subcommand};
use osis::core::RETENTION;
use osis::{Body, Commit, CommitEvent, CommitFrom, CommitKind, CommitQuery, GrantOpts, ActorKind, LinkOpts, ReadOnly, Role, SetRoleOpts, Store, Tid};
use osis_chat::schema::{self, EditMode, MSG, SETTINGS};
use osis_chat::{Cursor, Options};
use osis_cli::args::{Global, PAGE};
use osis_cli::json::J;
use osis_cli::tool::{delivered, make_link, parse_id, parse_in, parse_role, redeem, stream};
use osis_cli::{Ctx, Io, Network, exit, parse_dur};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::sync::{Arc, Mutex, mpsc};

#[derive(Parser, Debug)]
#[command(name = "osis-chat", version, about = "Group chat over osis", disable_help_subcommand = true)]
pub struct Cli {
    #[command(flatten)]
    pub g: Global,
    #[command(subcommand)]
    pub cmd: Cmd,
}

#[derive(Subcommand, Debug)]
pub enum Cmd {
    /// A new chat, this account its admin: prints its tid
    Create {
        /// Its name (default: none)
        #[arg(long)]
        name: Option<String>,
        /// Who deletes besides admins: author_or_admin, admin (admins only), writer (anyone in it);
        /// default: a chat's (`Options`)
        #[arg(long, value_name = "BY")]
        purge_by: Option<String>,
        /// What an edit does to the old text: purge, keep, off; default: a chat's
        #[arg(long)]
        edit: Option<String>,
        /// Messages disappear after DUR
        #[arg(long, value_name = "DUR")]
        disappear: Option<String>,
        /// A kicked participant erases what it holds, unless the kick says otherwise
        #[arg(long)]
        no_retain_copy: bool,
    },
    /// Adds an account (a tid from `osis contact add`); waits as `osis grant` does
    Add {
        chat: String,
        account: String,
        #[arg(long, default_value = "write")]
        role: String,
    },
    /// A link to join by: prints it, as `osis link make`
    Link {
        chat: String,
        #[arg(long, default_value = "write")]
        role: String,
        #[arg(long)]
        single_use: bool,
    },
    /// Joins by link: prints the chat's tid
    Join { link: String },
    /// Lets ACCOUNT's nodes carry the chat without reading it: sync on it and on the thing of each of
    /// its links that works (joiners redeem a link at a node holding it). Prints what it granted. A link made later needs `relay` again. Waits as `osis grant` does
    Relay { chat: String, account: String },
    /// Removes a participant
    Kick {
        chat: String,
        account: String,
        /// They erase what they hold, whatever the chat's default
        #[arg(long)]
        erase: bool,
        /// They retain a read-only copy, whatever the chat's default
        #[arg(long, conflicts_with = "erase")]
        retain_copy: bool,
        /// Also erase everything they sent
        #[arg(long)]
        purge: bool,
    },
    /// Sends a message (TEXT, `@FILE`, or `-` for stdin): prints its id
    Post {
        chat: String,
        text: String,
        /// A first line before the text
        #[arg(long)]
        subject: Option<String>,
        /// The name to show
        #[arg(long = "from", env = "OSIS_CHAT_NAME")]
        from: Option<String>,
        /// The message it answers
        #[arg(long, value_name = "ID")]
        reply_to: Option<String>,
    },
    /// Messages, oldest first; the newest MAX, or those after a cursor
    Read {
        chat: String,
        #[arg(long, default_value_t = 50)]
        max: usize,
        /// Only older than this message
        #[arg(long, value_name = "ID", conflicts_with = "after")]
        before: Option<String>,
        /// Only what arrived here after this cursor (printed last, as `cursor CURSOR`; empty for
        /// a `null` one: everything)
        #[arg(long, value_name = "CURSOR")]
        after: Option<String>,
    },
    /// Changes as they come: first what lies after `--after`, then new ones
    Watch {
        chat: String,
        /// Stop after N
        #[arg(long)]
        count: Option<usize>,
        /// As `read --after`
        #[arg(long, value_name = "CURSOR")]
        after: Option<String>,
    },
    /// Replaces one's own message (its id stays)
    Edit { chat: String, id: String, text: String },
    /// Sends one's own undelivered message again
    Resend { chat: String, id: String },
    /// Deletes a message for everyone
    Delete { chat: String, id: String },
    Leave { chat: String },
    /// Who takes part in what role (a link joiner: via its link), the links that work, and the chat's settings
    Participants { chat: String },
    /// The disappearing timer: DUR, or `off`
    Disappear { chat: String, after: String },
}

/// Runs one invocation (args include the binary name) on `store`, else the one the flags name;
/// returns the exit code.
pub fn run<I, T>(args: I, store: Option<Store>, io: Io<'_>) -> i32
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    osis_cli::invoke(args, io, |c: &Cli| c.g.json, |c, io| osis_cli::on_store(c.g, store, Network::Sync, io, |ctx| command(ctx, c.cmd)))
}

fn opt_str(s: Option<String>) -> J {
    J::opt(s.map(J::str))
}

/// A body's state word and its text.
fn state(b: &Body<schema::Message>) -> (&'static str, &str) {
    match b {
        Body::Held(Some(m)) => ("text", &m.text),
        Body::Held(None) | Body::TooLarge { .. } => ("odd", ""),
        Body::Purged { .. } => ("deleted", ""),
        Body::NotFetched => ("not-fetched", ""),
    }
}

fn who(sender: Tid, name: Option<&String>) -> String {
    name.map_or_else(|| sender.to_uri(), |n| format!("{n} ({})", sender.to_uri()))
}

fn shown(b: &Body<schema::Message>) -> String {
    match b {
        Body::Held(Some(m)) => m.text.clone(),
        Body::Purged { author: Some(w), .. } => format!("<deleted by {}>", w.to_uri()),
        b => format!("<{}>", state(b).0),
    }
}

fn deleted_by(b: &Body<schema::Message>) -> J {
    J::opt(match b {
        Body::Purged { author, .. } => author.map(J::tid),
        _ => None,
    })
}

/// The earlier versions of an edited message whose text is here, newest first: the chat keeps
/// edit history, or another node's edit has not purged it here yet.
fn earlier(db: &ReadOnly, c: Tid, k: &Commit, newest: osis::CommitPos) -> anyhow::Result<Vec<String>> {
    let (mut out, mut from) = (Vec::new(), CommitFrom::Newest);
    loop {
        let p = db.at(c, MSG).versions(k.stamp.id, &CommitQuery { from, kinds: vec![CommitKind::Content], ..Default::default() })?;
        out.extend(p.commits.iter().filter(|v| v.pos() != newest).filter_map(|v| match v.at(c, MSG)?.body {
            Body::Held(Some(m)) => Some(m.text),
            _ => None,
        }));
        match p.commits.last() {
            Some(l) if p.more => from = CommitFrom::Before(l.pos()),
            _ => return Ok(out),
        }
    }
}

/// One message as `fired` lists it (under its id, its newest text): a line of `read` and of
/// `watch` alike. `None`: no message there.
fn message_line(db: &ReadOnly, c: Tid, json: bool, k: &Commit) -> anyhow::Result<Option<String>> {
    let Some(part) = k.at(c, MSG).filter(|_| k.kind == CommitKind::Content) else { return Ok(None) };
    let (s, t) = state(&part.body);
    let (name, reply_to) = match &part.body {
        Body::Held(Some(m)) => (m.name.clone(), m.reply()),
        _ => (None, None),
    };
    let earlier = match part.edited {
        Some(newest) => earlier(db, c, k, newest)?,
        None => Vec::new(),
    };
    let (sender, time) = (k.stamp.author, k.stamp.shown().0);
    if json {
        return Ok(Some(
            J::obj([
                ("id", J::str(k.stamp.id.to_string())),
                ("sender", J::tid(sender)),
                ("name", opt_str(name)),
                ("time", J::int(time)),
                ("state", J::str(s)),
                ("text", J::str(t)),
                ("deleted_by", deleted_by(&part.body)),
                ("reply_to", opt_str(reply_to.map(|r| r.to_string()))),
                ("edited", J::Bool(part.edited.is_some())),
                ("earlier", J::strs(earlier)),
                ("valid", J::Bool(part.valid)),
            ])
            .text(),
        ));
    }
    let reply = reply_to.map_or_else(String::new, |r| format!(" (to {r})"));
    let edited = if part.edited.is_some() { " (edited)" } else { "" };
    let bad = if part.valid { "" } else { " (not delivered)" };
    Ok(Some(format!("{} {} {time}{reply}{edited}{bad}: {}", k.stamp.id, who(sender, name.as_ref()), shown(&part.body))))
}

/// Message `i` of chat `c`, as listed here.
fn find(ctx: &Ctx<'_>, c: Tid, i: &str) -> anyhow::Result<Commit> {
    ctx.db.at(c, MSG).commit(parse_id(i)?)?.ok_or_else(|| exit(3, format!("no message {i}")))
}

/// An `--after` cursor: what a read printed last, empty for the `null` cursor of a chat nothing
/// had arrived in (every message is after it).
fn cursor_arg(a: &str) -> anyhow::Result<Option<Cursor>> {
    Ok(if a.is_empty() { None } else { Some(a.parse()?) })
}

/// Prints `messages`, then the cursor line: the first line out of the way of a reader of it.
fn print_since(ctx: &mut Ctx<'_>, t: Tid, s: &osis_chat::Since, from: Option<&Cursor>) -> anyhow::Result<()> {
    let json = ctx.g.json;
    for k in &s.messages {
        if let Some(l) = message_line(&ctx.db, t, json, k)? {
            ctx.line(&l)?;
        }
    }
    let cursor = s.cursor.as_ref().or(from);
    if json {
        ctx.line(&J::obj([("cursor", opt_str(cursor.map(Cursor::to_string))), ("more", J::Bool(s.more))]).text())
    } else if let Some(c) = cursor {
        ctx.line(&format!("cursor {c}"))
    } else {
        Ok(())
    }
}

fn command(ctx: &mut Ctx<'_>, c: Cmd) -> anyhow::Result<()> {
    let db = ctx.db.clone();
    match c {
        Cmd::Create { name, purge_by, edit, disappear, no_retain_copy } => {
            let mut o = Options::default();
            o.name = name.unwrap_or(o.name);
            if let Some(by) = purge_by {
                o.purge_by = osis_cli::tool::purge_by(&by)?;
            }
            if let Some(e) = edit {
                o.edit = parse_in(&[("purge", Some(EditMode::Purge)), ("keep", Some(EditMode::Keep)), ("off", None)], "--edit", &e)?;
            }
            o.disappear = disappear.as_deref().map(parse_dur).transpose()?;
            o.retain_copies &= !no_retain_copy;
            let t = osis_chat::create(&db, &o, ctx.me()?)?;
            ctx.one("tid", t.to_uri())
        }
        Cmd::Add { chat, account, role } => {
            let (t, a) = (ctx.tid(&chat)?, ctx.tid(&account)?);
            db.grant(t, a, parse_role(&role)?, GrantOpts::default())?;
            delivered(ctx, &[t])
        }
        Cmd::Link { chat, role, single_use } => make_link(ctx, &chat, &role, LinkOpts { until: None, single_use }),
        Cmd::Join { link } => redeem(ctx, &link),
        Cmd::Relay { chat, account } => {
            let a = ctx.tid(&account)?;
            let granted = osis_chat::relay(&db, ctx.tid(&chat)?, a)?;
            ctx.list(&granted.iter().map(Tid::to_uri).collect::<Vec<_>>())?;
            delivered(ctx, &granted)
        }
        Cmd::Kick { chat, account, erase, retain_copy, purge } => {
            let (t, p) = (ctx.tid(&chat)?, ctx.tid(&account)?);
            // clap keeps --erase and --retain-copy apart: at most one is given
            let retain_copy = (erase || retain_copy).then_some(retain_copy);
            db.set_role(t, p, None, SetRoleOpts { retain_copy, ..SetRoleOpts::default() })?;
            if purge {
                osis_chat::purge_sent(&db, t, p)?;
            }
            Ok(())
        }
        Cmd::Post { chat, text, subject, from, reply_to } => {
            let t = ctx.tid(&chat)?;
            let body = ctx.arg_text(&text)?;
            let text = subject.map_or_else(|| body.clone(), |s| format!("{s}\n\n{body}"));
            let reply_to = reply_to.as_deref().map(parse_id).transpose()?.map(|r| r.to_string());
            let m = osis_chat::send(&db, t, &schema::Message { text, name: from, reply_to })?;
            ctx.one("id", m)
        }
        Cmd::Read { chat, max, before, after } => {
            let t = ctx.tid(&chat)?;
            if let Some(a) = after {
                let a = cursor_arg(&a)?;
                let s = osis_chat::since(&db, t, a.as_ref(), max)?;
                return print_since(ctx, t, &s, a.as_ref());
            }
            let mut from = match before {
                Some(b) => CommitFrom::Before(find(ctx, t, &b)?.pos()),
                None => CommitFrom::Newest,
            };
            let (mut got, mut more) = (Vec::new(), true);
            while got.len() < max && more {
                let p = db.at(t, MSG).fired(&CommitQuery { from, limit: Some(max - got.len()), kinds: vec![CommitKind::Content], ..Default::default() })?;
                more = p.more;
                let Some(last) = p.commits.last().map(Commit::pos) else { break };
                from = CommitFrom::Before(last);
                got.extend(p.commits);
            }
            // the cursor to go on from is the last arrived entry, whatever the page shows
            let cursor = osis_chat::cursor(&db, t)?;
            got.reverse();
            print_since(ctx, t, &osis_chat::Since { messages: got, cursor, more }, None)
        }
        Cmd::Watch { chat, count, after } => {
            let t = ctx.tid(&chat)?;
            let json = ctx.g.json;
            let (tx, rx) = mpsc::channel::<String>();
            let wake = tx.clone();
            // over for good: the stream ends, and the command says so
            let ended = Arc::new(Mutex::new(None));
            let (mut tx, why) = (Some(tx), ended.clone());
            let sub = db.at(t, MSG).on_fire(move |db, e| {
                let line = match e {
                    CommitEvent::Commit { commit: Some(k), .. } => match message_line(db, t, json, &k) {
                        Ok(Some(l)) => l,
                        Ok(None) => return,
                        Err(e) => if json { J::obj([("error", J::str(e.to_string()))]).text() } else { format!("error {e}") },
                    },
                    CommitEvent::Commit { id: c, commit: None } => if json { J::obj([("left", J::str(c.to_string()))]).text() } else { format!("left {c}") },
                    CommitEvent::Reread => if json { J::obj([("reread", J::Bool(true))]).text() } else { "reread".to_string() },
                    CommitEvent::Ended(m) => {
                        *why.lock().unwrap_or_else(|e| e.into_inner()) = Some(m.to_string());
                        tx = None;
                        return;
                    }
                };
                if let Some(tx) = &tx {
                    let _ = tx.send(line);
                }
            })?;
            // subscribed first: nothing between the page and the stream is missed; a repeat is harmless
            if let Some(a) = after {
                let mut at = cursor_arg(&a)?;
                loop {
                    let s = osis_chat::since(&db, t, at.as_ref(), PAGE)?;
                    for k in &s.messages {
                        if let Some(l) = message_line(&db, t, json, k)? {
                            let _ = wake.send(l);
                        }
                    }
                    match s.cursor {
                        Some(c) if s.more => at = Some(c),
                        _ => break,
                    }
                }
            }
            drop(wake);
            let r = stream(ctx, rx, count, "line", false, |_, l| (l, true));
            drop(sub);
            let why = ended.lock().unwrap_or_else(|e| e.into_inner()).take();
            match why {
                Some(m) if r.is_ok() => Err(exit(1, format!("watch ended: {m}"))),
                _ => r,
            }
        }
        Cmd::Edit { chat, id: i, text } => {
            let t = ctx.tid(&chat)?;
            let m = parse_id(&i)?;
            osis_chat::edit(&db, t, m, &text)?;
            ctx.one("id", m)
        }
        Cmd::Resend { chat, id: i } => {
            // one's own message turned invalid (`OwnWriteInvalid`), its text, name and reply as a
            // new message; the old one stays, to this account alone
            let t = ctx.tid(&chat)?;
            let k = find(ctx, t, &i)?;
            let Some(part) = k.at(t, MSG) else { return Err(exit(3, format!("no message {i}"))) };
            let Body::Held(Some(body)) = part.body else { return Err(exit(1, "its text is not here")) };
            if part.valid || k.stamp.author != db.author() {
                return Err(exit(1, "only one's own undelivered message is sent again"));
            }
            let new = osis_chat::send(&db, t, &body)?;
            ctx.one("id", new)
        }
        Cmd::Delete { chat, id: i } => {
            // the message and every version of it here
            let t = ctx.tid(&chat)?;
            let k = find(ctx, t, &i)?;
            let mut w = db.write();
            w.at(t, MSG).purge(osis::Purge::Commit(k.stamp.id))?;
            w.commit()?;
            Ok(())
        }
        Cmd::Leave { chat } => {
            db.leave(ctx.me()?, ctx.tid(&chat)?, SetRoleOpts::default())?;
            Ok(())
        }
        Cmd::Participants { chat } => {
            let t = ctx.tid(&chat)?;
            let ways = db.actors(t)?;
            let (m, links) = people_and_links(&ways);
            let name = db.at(t, SETTINGS).get()?.map(|s| s.name).unwrap_or_default();
            // through a thing, or none: a joiner's `via` is its link's thing
            let via = |p: Tid| ways.iter().find(|h| h.actor == p).and_then(|h| match h.through.as_slice() {
                [k] => Some(*k),
                _ => None,
            });
            let mut text: Vec<String> = m.iter().map(|(p, r)| format!("{} {r:?}{}", p.to_uri(), via(*p).map_or_else(String::new, |k| format!(" via {}", k.to_uri())))).collect();
            text.extend(links.iter().map(|(k, r)| format!("link {} {r:?}", k.to_uri())));
            let j = J::obj([
                ("name", J::str(name)),
                ("participants", J::Arr(m.iter().map(|(p, r)| J::obj([("account", J::tid(*p)), ("role", J::str(format!("{r:?}"))), ("via", J::opt(via(*p).map(J::tid)))])).collect())),
                ("links", J::Arr(links.iter().map(|(k, r)| J::obj([("link", J::tid(*k)), ("role", J::str(format!("{r:?}")))])).collect())),
            ]);
            ctx.emit(&text, j)
        }
        Cmd::Disappear { chat, after } => {
            // later messages take it, earlier ones keep what they have
            let t = ctx.tid(&chat)?;
            let d = if after == "off" { None } else { Some(parse_dur(&after)?) };
            let mut rules = db.at(t, RETENTION).get()?.unwrap_or_default();
            rules.rules.get_mut(&MSG.name()).ok_or_else(|| exit(3, format!("{chat} has no message rule: not a chat")))?.expires = d;
            let mut w = db.write();
            w.at(t, RETENTION).set(&rules)?;
            w.commit()?;
            Ok(())
        }
    }
}

/// A chat's share view from who holds a role on it: the things with one directly and those who joined by a
/// link (each at its best role), and the links that work (the link itself is still an actor of its thing).
fn people_and_links(ways: &[osis::ActorRole]) -> (BTreeMap<Tid, Role>, BTreeMap<Tid, Role>) {
    let is_link = |k: &Tid| ways.iter().any(|h| h.actor == *k && h.kind == ActorKind::Link && h.through.is_empty());
    let mut people = BTreeMap::new();
    let mut links = BTreeMap::new();
    for (h, t) in ways.iter().filter_map(|h| Some((h, h.actor.thing()?))) {
        match (h.kind, h.through.as_slice()) {
            (ActorKind::Link, []) if ways.iter().any(|x| x.kind == ActorKind::Key && x.through == [t]) => {
                links.insert(t, h.role);
            }
            (ActorKind::Thing | ActorKind::Unknown, through) if through.is_empty() || matches!(through, [k] if is_link(k)) => {
                let r = people.entry(t).or_insert(h.role);
                *r = h.role.max(*r);
            }
            _ => {}
        }
    }
    (people, links)
}
