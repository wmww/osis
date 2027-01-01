//! osis-chat-cli: the command-line tool `osis-chat`, chats over plain osis calls on schema/chat.osis
//! with osis-chat's creation and edit rules (notes/chat.md). Its flags, store, output and
//! exit codes are `osis`'s (osis-cli, notes/cli.md).
//! Layer 11 (notes/architecture.md).
#![forbid(unsafe_code)]
// The binary's crate: panics on programmer errors are allowed (notes/architecture.md §3).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use clap::{Parser, Subcommand};
use osis::core::RETENTION;
use osis::{ActorId, Body, Commit, LinkOpts, Reads, Role, RoleOpts, Scope, Start, Tid};
use osis_chat::schema::{self, EditMode, MSG, SETTINGS};
use osis_chat::Options;
use osis_cli::args::{Global, PAGE};
use osis_cli::json::J;
use osis_cli::tool::{delivered, make_link, parse_id, parse_in, parse_role, with_role, redeem, stream, until};
use osis_cli::{Ctx, Io, Network, exit, parse_dur};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::sync::mpsc;

#[derive(Parser, Debug)]
#[command(name = "osis-chat", version, about = "Chats over osis", disable_help_subcommand = true)]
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
    /// Adds an account (its actor, from `osis contact add`); waits as `osis grant` does. For a server
    /// that carries the chat unread: its `node` (`osis whoami` there) and `--role sync`; it then redeems the chat's locator
    /// with `osis link redeem --in root`
    Add {
        chat: String,
        #[arg(allow_hyphen_values = true)]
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
    /// Removes a participant
    Kick {
        chat: String,
        #[arg(allow_hyphen_values = true)]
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
    /// Messages, oldest first: the newest MAX
    Read {
        chat: String,
        #[arg(long, default_value_t = 50)]
        max: usize,
        /// Only older than this message
        #[arg(long, value_name = "ID", conflicts_with = "new")]
        before: Option<String>,
        /// The oldest MAX that no `--new` printed here yet, late ones and edited ones too; printed, they are new no more
        #[arg(long)]
        new: bool,
    },
    /// Changes as they come
    Watch {
        chat: String,
        /// Stop after N
        #[arg(long)]
        count: Option<usize>,
        /// Each message that no `--new` printed here yet, as `read --new`, and then each that comes
        #[arg(long)]
        new: bool,
    },
    /// Replaces one's own message (its id stays)
    Edit { chat: String, id: String, text: String },
    /// Deletes a message for everyone
    Delete { chat: String, id: String },
    Leave { chat: String },
    /// Who takes part in what role, and this account's links that work
    Participants { chat: String },
    /// The disappearing timer: DUR, or `off`
    Disappear { chat: String, after: String },
}

/// Runs one invocation (args include the binary name) on `store`, else the one the flags name;
/// returns the exit code.
pub fn run<I, T>(args: I, store: Option<osis::internals::Place>, io: Io<'_>) -> i32
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    osis_cli::invoke(args, io, |c: &Cli| c.g.json, |c, io| osis_cli::on_store(c.g, store, Network::Node, io, |ctx| command(ctx, c.cmd)))
}

fn opt_str(s: Option<String>) -> J {
    J::opt(s.map(J::str))
}

/// A body's state word and its text.
fn state(b: &Body<schema::Message>) -> (&'static str, &str) {
    match b {
        Body::Value(Some(m)) => ("text", &m.text),
        Body::Value(None) | Body::TooLarge => ("odd", ""),
        Body::Purged(_) => ("deleted", ""),
        Body::NotHere => ("not-fetched", ""),
    }
}

fn who(sender: ActorId, name: Option<&String>) -> String {
    name.map_or_else(|| sender.to_string(), |n| format!("{n} ({sender})"))
}

fn shown(b: &Body<schema::Message>) -> String {
    match b {
        Body::Value(Some(m)) => m.text.clone(),
        Body::Purged(Some(w)) => format!("<deleted by {w}>"),
        b => format!("<{}>", state(b).0),
    }
}

fn deleted_by(b: &Body<schema::Message>) -> J {
    J::opt(match b {
        Body::Purged(by) => by.map(J::id),
        _ => None,
    })
}

/// Every page of `of`, newest first.
fn all(db: &Reads, of: &Scope) -> anyhow::Result<Vec<Commit>> {
    let (mut out, mut from) = (Vec::new(), Start::Newest);
    loop {
        let p = db.history(of, from, usize::MAX)?;
        out.extend(p.items);
        match out.last() {
            Some(l) if p.more => from = Start::Before(l.place),
            _ => return Ok(out),
        }
    }
}

/// The earlier versions of an edited message whose text is here, newest first: the chat keeps
/// edit history, or another node's edit has not purged it here yet.
fn earlier(db: &Reads, c: Tid, k: &Commit, newest: osis::Place) -> anyhow::Result<Vec<String>> {
    Ok(all(db, &Scope::Commit(k.id))?.iter().filter(|v| v.place != newest).filter_map(|v| match v.at(c, MSG)?.body {
        Body::Value(Some(m)) => Some(m.text),
        _ => None,
    }).collect())
}

/// One message as the chat's history has it (under its id, its newest text): a line of `read` and of
/// `watch` alike. `None`: no message there.
fn message_line(db: &Reads, c: Tid, json: bool, k: &Commit) -> anyhow::Result<Option<String>> {
    let Some(part) = k.at(c, MSG) else { return Ok(None) };
    let (s, t) = state(&part.body);
    let (name, reply_to) = match &part.body {
        Body::Value(Some(m)) => (m.name.clone(), m.reply()),
        _ => (None, None),
    };
    let earlier = match part.edited {
        Some(newest) => earlier(db, c, k, newest)?,
        None => Vec::new(),
    };
    let (sender, time) = (k.author, k.time.0);
    if json {
        return Ok(Some(
            J::obj([
                ("id", J::str(k.id.to_string())),
                ("sender", J::id(sender)),
                ("behind", J::strs(&k.behind)),
                ("name", opt_str(name)),
                ("time", J::int(time)),
                ("state", J::str(s)),
                ("text", J::str(t)),
                ("deleted_by", deleted_by(&part.body)),
                ("reply_to", opt_str(reply_to.map(|r| r.to_string()))),
                ("edited", J::Bool(part.edited.is_some())),
                ("earlier", J::strs(earlier)),
            ])
            .text(),
        ));
    }
    let reply = reply_to.map_or_else(String::new, |r| format!(" (to {r})"));
    let edited = if part.edited.is_some() { " (edited)" } else { "" };
    Ok(Some(format!("{} {} {time}{reply}{edited}: {}", k.id, who(sender, name.as_ref()), shown(&part.body))))
}

/// Message `i` of chat `c` as it was sent.
fn find(ctx: &Ctx<'_>, c: Tid, i: &str) -> anyhow::Result<Commit> {
    let k = ctx.db.history(&Scope::Commit(parse_id(i)?), Start::Oldest, 1)?.items.pop();
    k.filter(|k| k.at(c, MSG).is_some()).ok_or_else(|| exit(3, format!("no message {i}")))
}

/// Prints `page`; `--json`: then whether there is more.
fn print_page(ctx: &mut Ctx<'_>, t: Tid, page: &osis::Page<Commit>) -> anyhow::Result<()> {
    let json = ctx.g.json;
    for k in &page.items {
        if let Some(l) = message_line(&ctx.db, t, json, k)? {
            ctx.line(&l)?;
        }
    }
    if json { ctx.line(&J::obj([("more", J::Bool(page.more))]).text()) } else { Ok(()) }
}

/// `watch --new`: each message not shown yet, and then each that comes. One is remembered as shown once its line is out, so
/// a run cut short shows its last one again, and loses none.
fn watch_new(ctx: &mut Ctx<'_>, t: Tid, count: Option<usize>) -> anyhow::Result<()> {
    let (json, db) = (ctx.g.json, ctx.db.clone());
    let (tx, rx) = mpsc::channel();
    let mut sent = std::collections::BTreeMap::new();
    let _watch = db.watch(move |w| match w.read(|r| osis_chat::unseen(r, t, PAGE)) {
        Ok(page) => {
            for k in page.items {
                let edited = k.at(t, MSG).and_then(|p| p.edited);
                if sent.insert(k.id, edited) != Some(edited) {
                    let _ = tx.send(Ok(k));
                }
            }
        }
        Err(e) => drop(tx.send(Err(e))),
    });
    let out = std::cell::RefCell::new(None);
    let r = stream(ctx, rx, count, "message", false, |ctx, k| {
        if let Some(k) = out.take() {
            osis_chat::seen(&ctx.db, t, &[k])?;
        }
        let k = k?;
        let l = message_line(&ctx.db, t, json, &k)?.unwrap_or_default();
        out.replace(Some(k));
        Ok((l, true))
    });
    if let (Some(k), Ok(())) = (out.take(), &r) {
        osis_chat::seen(&ctx.db, t, &[k])?;
    }
    r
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
            let t = osis_chat::create(&db, &o, ctx.me()?, ctx.home()?)?;
            ctx.one("tid", t.to_uri())
        }
        Cmd::Add { chat, account, role } => {
            let (t, a) = (ctx.tid(&chat)?, ctx.actor(&account)?);
            db.set_role(t, a, Some(with_role(&db, t, a, parse_role(&role)?)?), Default::default())?;
            delivered(ctx, &[t])
        }
        Cmd::Link { chat, role, single_use } => make_link(ctx, &chat, &role, LinkOpts { until: None, single_use }),
        Cmd::Join { link } => {
            // the role comes before the chat: it can be read and posted on once its settings are here
            let t = redeem(ctx, &link, None)?;
            if db.role(t)? < Some(osis::Role::Read) {
                return Ok(());
            }
            let here = until(ctx, move |r| Ok(r.at(t, SETTINGS).get()?.is_some()))?;
            if here { Ok(()) } else { Err(osis::Error::Network("joined, but the chat has not come yet: it comes as this node syncs".into()).into()) }
        }
        Cmd::Kick { chat, account, erase, retain_copy, purge } => {
            let (t, p) = (ctx.tid(&chat)?, ctx.actor(&account)?);
            // clap keeps --erase and --retain-copy apart: at most one is given
            let retain_copy = (erase || retain_copy).then_some(retain_copy);
            db.set_role(t, p, None, RoleOpts { keep_copy: retain_copy, ..RoleOpts::default() })?;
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
        Cmd::Read { chat, max, new: true, .. } => {
            let t = ctx.tid(&chat)?;
            let page = osis_chat::unseen(&db, t, max)?;
            print_page(ctx, t, &page)?;
            ctx.out.flush()?;
            Ok(osis_chat::seen(&db, t, &page.items)?)
        }
        Cmd::Read { chat, max, before, .. } => {
            let t = ctx.tid(&chat)?;
            let mut from = match before {
                Some(b) => Start::Before(find(ctx, t, &b)?.place),
                None => Start::Newest,
            };
            let mut got = osis::Page { items: Vec::new(), more: true };
            while got.items.len() < max && got.more {
                let p = db.history(&osis_chat::messages(t), from, max - got.items.len())?;
                got.more = p.more;
                got.items.extend(p.items);
                let Some(last) = got.items.last() else { break };
                from = Start::Before(last.place);
            }
            got.items.reverse();
            print_page(ctx, t, &got)
        }
        Cmd::Watch { chat, count, new: true } => {
            let t = ctx.tid(&chat)?;
            watch_new(ctx, t, count)
        }
        Cmd::Watch { chat, count, .. } => {
            let t = ctx.tid(&chat)?;
            let json = ctx.g.json;
            let (tx, rx) = mpsc::channel::<String>();
            let on = db.clone();
            let _hearing = db.on_fire(t, MSG, move |c| {
                let line = match c {
                    Ok(k) => match message_line(&on, t, json, &k) {
                        Ok(Some(l)) => l,
                        Ok(None) => return,
                        Err(e) => if json { J::obj([("error", J::str(e.to_string()))]).text() } else { format!("error {e}") },
                    },
                    Err(e) => if json { J::obj([("missed", J::str(e.to_string()))]).text() } else { format!("missed {e}") },
                };
                let _ = tx.send(line);
            });
            stream(ctx, rx, count, "line", false, |_, l| Ok((l, true)))
        }
        Cmd::Edit { chat, id: i, text } => {
            let t = ctx.tid(&chat)?;
            let m = parse_id(&i)?;
            osis_chat::edit(&db, t, m, &text)?;
            ctx.one("id", m)
        }
        Cmd::Delete { chat, id: i } => {
            // the message and every version of it here
            let t = ctx.tid(&chat)?;
            let k = find(ctx, t, &i)?;
            let mut w = db.write();
            w.at(t, MSG).purge(osis::Purge::Commit(k.id))?;
            w.commit()?;
            Ok(())
        }
        Cmd::Leave { chat } => {
            Ok(osis_chat::leave(&db, ctx.tid(&chat)?, ctx.me()?)?)
        }
        Cmd::Participants { chat } => {
            let t = ctx.tid(&chat)?;
            // a link of this account's shows as one; another's is an actor like any
            let linked: Vec<ActorId> = db.links()?.iter().filter(|l| l.target() == t).filter_map(|l| l.actor()).collect();
            let all = db.at(t, osis::core::GRANTS).get()?.unwrap_or_default().into_iter().map(|(a, g)| (a, g.role));
            let (links, m): (BTreeMap<ActorId, Role>, BTreeMap<ActorId, Role>) = all.partition(|(a, _)| linked.contains(a));
            let name = db.at(t, SETTINGS).get()?.map(|s| s.name).unwrap_or_default();
            let mut text: Vec<String> = m.iter().map(|(p, r)| format!("{p} {r:?}")).collect();
            text.extend(links.iter().map(|(k, r)| format!("link {k} {r:?}")));
            let j = J::obj([
                ("name", J::str(name)),
                ("participants", J::Arr(m.iter().map(|(p, r)| J::obj([("account", J::id(p)), ("role", J::str(format!("{r:?}")))])).collect())),
                ("links", J::Arr(links.iter().map(|(k, r)| J::obj([("link", J::id(k)), ("role", J::str(format!("{r:?}")))])).collect())),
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
