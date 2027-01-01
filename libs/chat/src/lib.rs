//! Chat's shared rules (notes/chat.md): a chat is one thing C, participants hold write on it, a
//! message is one fire of C's `chat:msg~0`, its sender the commit's verified author, an edit its
//! sender's `replace` of it. Reading and writing are plain `osis` calls on the keys in `schema`;
//! this crate holds what every chat writer must do alike: create a chat under its retention setting,
//! edit as the chat's settings say, and tell what was not shown yet.

#![forbid(unsafe_code)]

use osis::core::{RETENTION, RetentionEntry, RetentionSetting};
use osis::{ActorId, Body, Commit, CommitId, Error, History, Osis, Page, Place, Purge, PurgeBy, Reads, Result, Scope, Start, Tid, Weak, p};
use std::collections::BTreeMap;
use std::time::Duration;

/// Typed keys of schema/chat.osis.
#[allow(dead_code, clippy::all)]
pub mod schema {
    use osis::generated as osis_schema;
    include!(concat!(env!("OUT_DIR"), "/chat.rs"));
}

use schema::{EditMode, MSG, SEEN, SETTINGS};

impl schema::Message {
    /// The message it answers, when that names a commit: another writer's id that does not is no
    /// reply.
    pub fn reply(&self) -> Option<CommitId> {
        self.reply_to.as_deref().and_then(|r| r.parse().ok())
    }
}

/// How a chat starts. Default: author or admin deletes, edits purge the old text, nothing
/// disappears, a kicked participant retains a read-only copy.
#[derive(Clone, Debug)]
pub struct Options {
    pub name: String,
    /// Who may delete a message besides admins: `AuthorOrAdmin`, `Admin` or `Writer` (admins
    /// may always purge; `create` refuses another).
    pub purge_by: PurgeBy,
    /// What an edit does to the old text; `None`: messages cannot be edited (the message rule
    /// refuses replacements).
    pub edit: Option<EditMode>,
    /// Messages disappear this long after they are sent.
    pub disappear: Option<Duration>,
    /// A kicked participant retains a read-only copy, unless the kick says otherwise.
    pub retain_copies: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options { name: String::new(), purge_by: PurgeBy::AuthorOrAdmin, edit: Some(EditMode::Purge), disappear: None, retain_copies: true }
    }
}

/// A new chat, minted with the actor `admin` (such as an account's) and held by `home`, a thing written as that actor, its settings written before anyone is granted: every message kept for good (expiry ends a
/// disappearing one), replacements refused when editing is off, and who may delete a message.
/// One commit makes it whole (record, `retention^.0`, settings, the strong in `home`'s `holds.0`).
/// Until its first grant or link its key derives from `admin`'s; that first share gives it a key of its own. Changing a setting later writes `retention^.0` whole; a participant
/// who has not seen it writes as before (its messages keep the expiry they were written with).
pub fn create(db: &Osis, o: &Options, admin: ActorId, home: Tid) -> Result<Tid> {
    let purge = match o.purge_by {
        PurgeBy::AuthorOrAdmin => None,
        PurgeBy::Admin => Some(schema::Deletes::Admins),
        PurgeBy::Writer => Some(schema::Deletes::Anyone),
    };
    let msg = RetentionEntry { history: Some(History::Forever), expires: o.disappear, refuse_replace: o.edit.is_none(), purge_on_replace: false };
    let setting = RetentionSetting { rules: BTreeMap::from([(MSG.name(), msg)]), default: None, retain_copies: o.retain_copies, history_holds_targets: false };
    let mut w = db.write();
    let c = w.create(admin, None)?;
    w.at(c, RETENTION).set(&setting)?;
    w.at(c, SETTINGS).set(&schema::Settings { name: o.name.clone(), edit: o.edit.clone().unwrap_or(EditMode::Purge), purge })?;
    w.at(home, osis::core::HOLDS).add(&osis::Strong(c))?;
    w.commit()?;
    Ok(c)
}

/// The purge-by a message carries: who may delete it, as the chat's settings say.
fn purge_by_of(settings: Option<&schema::Settings>) -> PurgeBy {
    match settings.and_then(|s| s.purge.as_ref()) {
        None | Some(schema::Deletes::SenderOrAdmins) => PurgeBy::AuthorOrAdmin,
        Some(schema::Deletes::Admins) => PurgeBy::Admin,
        Some(schema::Deletes::Anyone) => PurgeBy::Writer,
    }
}

/// The purge-by a message sent on chat `c` carries.
pub fn purge_by(r: &Reads, c: Tid) -> Result<PurgeBy> {
    Ok(purge_by_of(r.at(c, SETTINGS).get()?.as_ref()))
}

/// Sends `m` on chat `c`, purgeable as the chat's settings say: its id.
pub fn send(db: &Osis, c: Tid, m: &schema::Message) -> Result<CommitId> {
    let by = purge_by(db, c)?;
    let mut w = db.write();
    w.at(c, MSG).purge_by(by).fire(m)?;
    w.commit()?.ok_or_else(|| Error::Invalid("nothing written".into()))
}

/// Replaces one's own message `id` (the original's id) with `text`, keeping its name and reply.
/// Under `EditMode::Purge` the same commit purges the old text, where the chat's purge set lets
/// this account (under `admin` it stays). `Invalid` from osis for another's message,
/// a version's id, or a chat with editing off.
pub fn edit(db: &Osis, c: Tid, id: CommitId, text: &str) -> Result<()> {
    let k = message(db, c, id)?.ok_or_else(|| Error::Invalid(format!("no message {id}")))?;
    let (name, reply_to) = match k.at(c, MSG).map(|p| p.body) {
        Some(Body::Value(Some(m))) => (m.name, m.reply_to),
        _ => (None, None),
    };
    let new = schema::Message { text: text.into(), name, reply_to };
    let settings = db.at(c, SETTINGS).get()?;
    let purge = settings.as_ref().is_none_or(|s| s.edit == EditMode::Purge);
    let by = purge_by_of(settings.as_ref());
    let write = |purge: bool| -> Result<()> {
        let mut w = db.write();
        w.at(c, MSG).purge_by(by).replace(id, &new)?;
        if purge {
            w.at(c, MSG).purge(Purge::Commit(id))?;
        }
        w.commit().map(drop)
    };
    // a purge this account may not make refuses the whole commit: the edit goes alone
    match write(purge) {
        Err(Error::Permission { .. }) if purge => write(false),
        r => r,
    }
}

/// Every message of chat `c`, as `Reads::history` takes it.
pub fn messages(c: Tid) -> Scope {
    Scope::Aspects(vec![(c, MSG.name())])
}

/// Message `id` of chat `c` as it reads now; `None`: none here, or a version's id.
pub fn message(db: &Reads, c: Tid, id: CommitId) -> Result<Option<Commit>> {
    Ok(db.history(&Scope::Commit(id), Start::Newest, 1)?.items.pop().filter(|k| k.at(c, MSG).is_some()))
}

/// Purges every message `account` sent that is here, its edits too.
pub fn purge_sent(db: &Osis, c: Tid, account: ActorId) -> Result<()> {
    let mut w = db.write();
    let mut from = Start::Newest;
    loop {
        let page = db.history(&messages(c), from, usize::MAX)?;
        for k in &page.items {
            from = Start::Before(k.place);
            if k.author == account {
                w.at(c, MSG).purge(Purge::Commit(k.id))?;
            }
        }
        if !page.more {
            break;
        }
    }
    w.commit().map(drop)
}

/// Messages of a chat remembered as shown, the newest. Resource bound: at 0 each is shown every time, at infinity the node
/// root grows with each chat. A message that comes later than this many newer ones is not told as new.
const SHOWN: usize = 512;

/// The version of message `k` that shows: its edit's place, empty where it has none.
fn version(k: &Commit, c: Tid) -> String {
    k.at(c, MSG).and_then(|p| p.edited).map(|e| e.to_string()).unwrap_or_default()
}

/// The messages of chat `c` this node has not shown (`seen`), the oldest first, at most `n`: one that came late, as its
/// sender was offline, is among them, and one that was edited since is again. A deletion alone makes none new.
pub fn unseen(db: &Reads, c: Tid, n: usize) -> Result<Page<Commit>> {
    let shown: BTreeMap<String, String> = db.at(db.node_root(), SEEN).path(p![Weak(c)]).get()?.unwrap_or_default();
    // older than all that is remembered: not known
    let end: Option<Place> = if shown.len() < SHOWN { None } else { shown.keys().next().and_then(|k| k.parse().ok()) };
    let (mut items, mut from) = (Vec::new(), Start::Newest);
    'all: loop {
        let page = db.history(&messages(c), from, usize::MAX)?;
        for k in page.items {
            if end.is_some_and(|e| k.place < e) {
                break 'all;
            }
            from = Start::Before(k.place);
            let purged = k.at(c, MSG).is_some_and(|p| matches!(p.body, Body::Purged(_)));
            if shown.get(&k.place.to_string()).is_none_or(|v| !purged && *v != version(&k, c)) {
                items.push(k);
            }
        }
        if !page.more {
            break;
        }
    }
    items.reverse();
    let more = items.len() > n;
    items.truncate(n);
    Ok(Page { items, more })
}

/// Remembers that `of`, messages of chat `c` as `unseen` gave them, were shown.
pub fn seen(db: &Osis, c: Tid, of: &[Commit]) -> Result<()> {
    let root = db.node_root();
    let mut shown: BTreeMap<String, String> = db.at(root, SEEN).path(p![Weak(c)]).get()?.unwrap_or_default();
    let base = shown.clone();
    shown.extend(of.iter().map(|k| (k.place.to_string(), version(k, c))));
    while shown.len() > SHOWN {
        shown.pop_first();
    }
    let mut w = db.write();
    w.at(root, SEEN).path(p![Weak(c)]).edit(&base, &shown)?;
    w.commit().map(drop)
}

/// Gives up `actor`'s role on chat `c`, and forgets what was shown of it.
pub fn leave(db: &Osis, c: Tid, actor: ActorId) -> Result<()> {
    db.set_role(c, actor, None, osis::RoleOpts::default())?;
    let mut w = db.write();
    w.at(db.node_root(), SEEN).path::<BTreeMap<String, String>>(p![Weak(c)]).remove()?;
    w.commit().map(drop)
}
