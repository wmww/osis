//! `chat:msg~0`: a signal of messages kept forever; entries, a composer, replies. The only file that names
//! osis_chat (its keys and rules). The sender's name is the profile's `name.0`, else `OSIS_CHAT_NAME`.

use osis_kit::view::arrange::{split_sort_key, stream};
use osis_kit::view::paged::At;
use osis_kit::view::{Act, Action, Block, Chip, Composer, ComposerField, Cx, Do, Entry, Facet, Icon, Input, Mark, Section, Summary};
use osis_kit::store::{Data, Reader};
use crate::schema::{DRAFT, REPLY_TO};
use osis::core::NAME;
use osis::{Body, Commit, CommitId, Path, Place, Reads, Result, Start, Tid, Time};
use osis_chat::schema::{MSG, SETTINGS};

pub struct LogFacet;
pub static FACET: LogFacet = LogFacet;

const ID: &str = "log";

/// One message as a stream shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// The message's (an edited one's original's).
    pub id: CommitId,
    /// Its place: where it sorts.
    pub pos: Place,
    /// The name it was sent under, else the start of the sender's ID.
    pub who: String,
    /// UTC ms, as shown.
    pub time: u64,
    /// The newest text (`<deleted>` and the like for what has none here).
    pub text: String,
    /// The answered message: its sender and first line, or its id when not here.
    pub reply_to: Option<(CommitId, String)>,
    pub mine: bool,
    pub edited: bool,
}

/// Adds `n` messages to the chat `c`, for the harness (`ViewType::grow`), each answering the
/// oldest message: a quote reaches back the whole history and costs one read of it.
#[allow(clippy::expect_used)]
pub fn grow(d: &osis_kit::store::Data, c: Tid, n: usize) {
    let page = d.db.history(&osis_chat::messages(c), Start::Oldest, 1).expect("grow: the oldest");
    let first = page.items.first().map(|k| k.id);
    for i in 0..n {
        send(d, c, "", &format!("grown {i}"), first).expect("grow: a message");
    }
}

/// A chat with one message, for a view's `sample`.
#[allow(clippy::expect_used)]
pub fn sample(d: &osis_kit::store::Data) -> Tid {
    let c = osis_chat::create(osis_kit::testing::osis(d), &osis_chat::Options::default(), d.me().expect("sample: me"), d.home().expect("sample: home")).expect("sample: a chat");
    send(d, c, "", "hello", None).expect("sample: a message");
    c
}

/// The log's name: its settings' name, `"Chat"` when unnamed.
pub fn name(db: &osis::Reads, c: Tid) -> Result<String> {
    let n = db.at(c, SETTINGS).get()?.map(|s| s.name).unwrap_or_default();
    Ok(if n.trim().is_empty() { "Chat".into() } else { n })
}

/// The name messages go out under: the profile's `name.0`, else `OSIS_CHAT_NAME`.
pub fn my_name(db: &Reads) -> Result<Option<String>> {
    // a node paired a moment ago may not hold the profile yet: no name then
    let profile = match osis_account::Account::of(db)? {
        Some(a) => a.realm().profile(db)?,
        None => None,
    };
    let own = match profile {
        Some(p) => db.at(p, NAME).get()?.filter(|n| !n.trim().is_empty()),
        None => None,
    };
    Ok(own.or_else(|| std::env::var("OSIS_CHAT_NAME").ok().filter(|n| !n.trim().is_empty())))
}

/// Sends `text` (a `subject` first, as the CLI's `--subject`), answering `reply_to`: its id.
pub fn send(d: &Data, c: Tid, subject: &str, text: &str, reply_to: Option<CommitId>) -> Result<CommitId> {
    let (s, t) = (subject.trim(), text.trim());
    let text = match (s.is_empty(), t.is_empty()) {
        (_, true) if s.is_empty() => return Err(osis::Error::Invalid("nothing to send".into())),
        (true, _) => t.to_string(),
        (false, true) => s.to_string(),
        (false, false) => format!("{s}\n\n{t}"),
    };
    let by = osis_chat::purge_by(&d.db, c)?;
    let mut w = d.write();
    w.at(c, MSG).purge_by(by).fire(&osis_chat::schema::Message { text, name: my_name(&d.db)?, reply_to: reply_to.map(|r| r.to_string()) })?;
    w.commit()?.ok_or_else(|| osis::Error::Invalid("nothing written".into()))
}

fn text_of(b: &Body<osis_chat::schema::Message>) -> String {
    match b {
        Body::Value(Some(m)) => m.text.clone(),
        Body::Purged(_) => "<deleted>".into(),
        Body::NotHere => "<not here yet>".into(),
        Body::Value(None) | Body::TooLarge => "<unreadable>".into(),
    }
}

fn who(k: &Commit, b: &Body<osis_chat::schema::Message>) -> String {
    let name = match b {
        Body::Value(Some(x)) => x.name.clone(),
        _ => None,
    };
    name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| k.author.to_string().chars().take(8).collect())
}

/// Message `id` as a reply names it, its sender and first line: `None` when it is not listed here.
/// One commit read, however far back it is.
fn quote(db: &Reads, c: Tid, id: CommitId) -> Result<Option<String>> {
    let Some(k) = osis_chat::message(db, c, id)? else { return Ok(None) };
    Ok(k.at(c, MSG).map(|p| format!("{}: {}", who(&k, &p.body), text_of(&p.body).lines().next().unwrap_or(""))))
}

/// A quote in a view: its own node, so it moves with the quoted message alone.
fn quote_memo(r: &Reader, c: Tid, id: CommitId) -> Result<std::rc::Rc<Option<String>>> {
    r.memo(("quote", c, id), |r, &(_, c, id)| quote(&r.db, c, id))
}

/// The next `n` messages from `from`, in that order, all there are where fewer. It costs what it returns, however long the
/// chat.
fn page(db: &Reads, c: Tid, mut from: Start, n: usize) -> Result<Vec<Commit>> {
    let mut out = Vec::new();
    loop {
        let page = db.history(&osis_chat::messages(c), from, n - out.len())?;
        let last = page.items.last().map(|k| k.place);
        out.extend(page.items);
        let Some(last) = last.filter(|_| page.more && out.len() < n) else { return Ok(out) };
        from = if matches!(from, Start::Oldest | Start::After(_)) { Start::After(last) } else { Start::Before(last) };
    }
}

/// `messages` as they show, `me` the reader's own actor; `quote` names an answered message.
fn lines(messages: &[Commit], me: osis::ActorId, c: Tid, mut quote: impl FnMut(CommitId) -> Result<Option<String>>) -> Result<Vec<Line>> {
    let mut out = Vec::with_capacity(messages.len());
    for k in messages {
        let Some(p) = k.at(c, MSG) else { continue };
        let reply_to = match &p.body {
            Body::Value(Some(m)) => m.reply(),
            _ => None,
        };
        let reply_to = match reply_to {
            Some(r) => Some((r, quote(r)?.unwrap_or_else(|| r.to_string()))),
            None => None,
        };
        out.push(Line { id: k.id, pos: k.place, who: who(k, &p.body), time: k.time.0, text: text_of(&p.body), reply_to, // as the person, or by them as another actor they are in
            mine: k.author == me || k.behind.contains(&me), edited: p.edited.is_some() });
    }
    Ok(out)
}

/// The newest `n` messages, oldest first, read outside a view.
pub fn recent(db: &osis::Reads, c: Tid, n: usize) -> Result<Vec<Line>> {
    let me = osis_account::Account::of(db)?.map_or(db.actor(), |a| a.actor());
    let mut out = lines(&page(db, c, Start::Newest, n)?, me, c, |r| quote(db, c, r))?;
    out.reverse();
    Ok(out)
}

#[derive(Clone, Debug, PartialEq)]
struct Reply(String, Option<CommitId>);
impl Action for Reply {
    fn run(&self, act: &Act, _: &Input) -> Result<()> {
        match self.1 {
            Some(r) => act.set_state(REPLY_TO, &self.0, &r.to_string()),
            None => act.clear_state(REPLY_TO, &self.0),
        }
    }
}

/// A composer field's entry in `draft.0`.
fn field(node: &str, name: &str) -> String {
    format!("{node}#{name}")
}

/// The answered message of the node, if a valid one.
fn reply_of(cx: &Reader, node: &str) -> Result<Option<CommitId>> {
    Ok(cx.state(REPLY_TO, node)?.and_then(|s| s.parse().ok()))
}

#[derive(Clone, Debug, PartialEq)]
struct Send(Tid, String);
impl Action for Send {
    fn run(&self, act: &Act, _: &Input) -> Result<()> {
        let c = self.0;
        let node = &self.1;
        // the drafts' sessions commit what is pending, so the drafts hold all of it
        act.window.sessions.commit(act.data.window()?)?;
        let read = |name| -> Result<String> { Ok(act.state(DRAFT, &field(node, name))?.unwrap_or_default()) };
        send(act.data, c, &read("subject")?, &read("text")?, reply_of(act, node)?)?;
        let win = act.data.window()?;
        act.commit(|w| {
            for name in ["subject", "text"] {
                w.at(win, DRAFT).path::<osis::Value>(Path::root().push(field(node, name).as_str())).remove()?;
            }
            w.at(win, REPLY_TO).path::<osis::Value>(Path::root().push(node.as_str())).remove()
        })
    }
}

/// "Mon 3 Nov 14:05", local.
fn when(utc_ms: u64) -> String {
    use crate::time::{DAY, fmt_day, fmt_time, local_of};
    let l = local_of(i64::try_from(utc_ms).unwrap_or(i64::MAX));
    format!("{} {}", fmt_day(l.div_euclid(DAY)), fmt_time(l))
}

fn entry_of(c: Tid, s: &Summary, l: &Line) -> Entry {
    let mut e = Entry::of(c, s);
    let mut head = format!("{} · {}", l.who, when(l.time));
    if l.edited {
        head.push_str(" · edited");
    }
    // its place's text sorts as places do: rows of one time sort as history pages them
    e.key = format!("{c}/{}", l.pos);
    e.author = Some(head);
    e.text = l.text.clone();
    e.time = Some(l.time);
    e.quote = l.reply_to.as_ref().map(|(_, q)| q.clone());
    e.raised = l.mine;
    e
}

/// The message of a row, by its key (`entry_of`).
fn message_of(key: &str) -> Option<CommitId> {
    key.rsplit('/').next()?.parse().ok()
}

impl Facet for LogFacet {
    fn id(&self) -> &'static str {
        ID
    }
    fn claims(&self, ak: &str) -> bool {
        ak.starts_with("chat:")
    }
    fn summarize(&self, cx: &Reader, t: Tid, s: &mut Summary) -> Result<()> {
        s.words.insert(0, "Chat".into());
        s.mark = Mark::Icon(Icon::People);
        if s.name.is_empty() {
            s.name = name(&cx.db, t)?;
        }
        if s.sub.is_empty() {
            s.sub = "Conversation".into();
        }
        Ok(())
    }
    fn show(&self, cx: &Cx, t: Tid) -> Result<Section> {
        let node = cx.path();
        let reply = reply_of(cx, &node)?;
        let mut blocks = Vec::new();
        if *cx.memo(("no messages", t), |r, &(_, t)| Ok(page(&r.db, t, Start::Newest, 1)?.is_empty()))? {
            blocks.push(Block::Line("No messages yet.".into()));
        } else {
            blocks.push(stream(cx, vec![t], "log", Some(Do::new(osis_kit::view::Open(Some(t)))))?);
        }
        let mut foot = Vec::new();
        let composing = cx.config().get("composer") != Some("none") && cx.may_write(t)?;
        if let Some(r) = reply.filter(|_| composing) {
            let quoted = (*quote_memo(cx, t, r)?).clone();
            let what = format!("Replying to {}", quoted.unwrap_or_else(|| r.to_string()));
            foot.push(Block::Line(what));
            foot.push(Block::Chips(vec![Chip::action(Icon::Back, "Don't reply", Do::new(Reply(node.clone(), None)))]));
        }
        if composing && let Some(win) = cx.window_opt()? {
            foot.push(Block::Composer(Composer {
                fields: vec![
                    ComposerField { thing: win, ak: "osis_app:draft.0".into(), key: field(&node, "subject"), placeholder: "Subject (optional)".into() },
                    ComposerField { thing: win, ak: "osis_app:draft.0".into(), key: field(&node, "text"), placeholder: "Message, Enter sends".into() },
                ],
                send: Do::new(Send(t, node.clone())),
            }));
        }
        Ok(Section { blocks, foot })
    }
    fn stream(&self, cx: &Reader, t: Tid, at: &At, n: usize, out: &mut Vec<Entry>) -> Result<()> {
        let mine = format!("{t}/");
        // a row's place, and its message where it is one of this chat's: any other's sorts beside all this chat has of its time
        let place = |k: &str| -> Option<(Place, Option<CommitId>)> {
            let (ms, key) = split_sort_key(k)?;
            Some(match key.strip_prefix(&mine).and_then(|p| Some((p.parse().ok()?, message_of(key)?))) {
                Some((p, id)) => (p, Some(id)),
                None => (Place::at(Time(if mine.as_str() < key { ms.saturating_add(1) } else { ms })), None),
            })
        };
        let messages = match at {
            At::Start | At::End => page(&cx.db, t, Start::Newest, n)?,
            At::Before(k, _) => match place(k) {
                Some((p, _)) => page(&cx.db, t, Start::Before(p), n)?,
                None => return Ok(()),
            },
            At::From(k, _) => match place(k) {
                Some((p, own)) => {
                    let mut v = Vec::new();
                    if let Some(id) = own {
                        v.extend(osis_chat::message(&cx.db, t, id)?);
                    }
                    v.extend(page(&cx.db, t, Start::After(p), n.saturating_sub(v.len()))?);
                    v
                }
                None => return Ok(()),
            },
        };
        let s = cx.summary(t)?;
        out.extend(lines(&messages, cx.me()?, t, |r| Ok((*quote_memo(cx, t, r)?).clone()))?.iter().map(|l| entry_of(t, &s, l)));
        Ok(())
    }
    fn stream_row(&self, cx: &Cx, e: &mut Entry) -> Result<()> {
        if cx.may_write(e.thing)?
            && let Some(id) = message_of(&e.key)
        {
            e.actions = vec![Chip::action(Icon::Back, "Reply", Do::new(Reply(cx.path(), Some(id))))];
        }
        Ok(())
    }
}
