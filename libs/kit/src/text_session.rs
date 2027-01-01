//! A text session: a buffer an editor types into, over the public `osis` API. `commit` writes what changed since the last
//! commit as one edit, and so does a pause without typing, and the session's drop: one commit per pause, never one per
//! keystroke (notes/principles.md, Core permits). A session follows its field, whoever writes it (a watch): a value other
//! than the text it last committed or merged (another session, a removal, an undo, another node) has pending typing
//! committed first, then the merged text replaces the buffer, and is told with the edits that lead there; its own commit's
//! echo changes nothing.
//!
//! At most one save of a session is in flight, and none holds the buffer's lock across a call of osis: a keystroke never
//! waits for a save. A session whose thing is not here any more keeps its pending text uncommitted: it never makes the
//! thing anew, and commits if the thing comes back.

use osis::{DynamicAspectKey, Error, Osis, Path, Reads, Result, Tid, Value, Watch};
use osis_undo::Undo;
use std::ops::Range;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

/// The pause without typing that commits. Minor: at 0 every keystroke is a commit, at infinity
/// typing reaches others only as the session is committed or dropped.
const PAUSE: Duration = Duration::from_secs(2);

/// One edit of a session's text by a merge, in chars: `del` chars at `at` replaced by
/// `text`, at the text as it was before this edit (a list applies in order).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Splice {
    /// Where the edit is.
    pub at: usize,
    /// How many chars it replaces.
    pub del: usize,
    /// What it puts there.
    pub text: String,
}

impl Splice {
    /// Where char position `pos` of the text before this edit is after it: one up to `at`
    /// stays (an insert there goes after it), one past the replaced chars shifts, one inside
    /// them moves to the end of the inserted text.
    pub fn map(&self, pos: usize) -> usize {
        let ins = self.text.chars().count();
        if pos <= self.at {
            pos
        } else if pos >= self.at + self.del {
            pos - self.del + ins
        } else {
            self.at + ins
        }
    }
}

/// `old → new` as splices (a char diff).
fn splices(old: &str, new: &str) -> Vec<Splice> {
    let (a, b): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
    osis_crdt::changes(&a, &b).into_iter().map(|(o, n)| Splice { at: n.start, del: o.len(), text: b.get(n).unwrap_or_default().iter().collect() }).collect()
}

/// `old -> new` as one splice of `old` in chars, common prefix and suffix kept: the chars it
/// removes and the text it inserts there. A splice inside a run of equal chars (`aa -> aaa`) can
/// sit anywhere in it: `left` takes the leftmost place, else the rightmost.
fn one_splice<'a>(o: &[char], n: &'a [char], left: bool) -> (Range<usize>, &'a [char]) {
    let common = |a: &mut dyn Iterator<Item = (&char, &char)>| a.take_while(|(a, b)| a == b).count();
    let min = o.len().min(n.len());
    let (pre, suf) = if left {
        let suf = common(&mut o.iter().rev().zip(n.iter().rev()));
        (common(&mut o.iter().zip(n).take(min - suf)), suf)
    } else {
        let pre = common(&mut o.iter().zip(n));
        (pre, common(&mut o.iter().rev().zip(n.iter().rev()).take(min - pre)))
    };
    (pre..o.len() - suf, n.get(pre..n.len() - suf).unwrap_or_default())
}

/// The char diff `old -> new` (`osis_crdt::changes`), each change as far `left` as a run of
/// equal chars lets it sit, else as far right; `whole`: as one change from the first to the last.
fn changes(o: &[char], n: &[char], left: bool, whole: bool) -> Vec<(Range<usize>, Range<usize>)> {
    let rev = |v: &[char]| v.iter().rev().copied().collect::<Vec<_>>();
    let flip = |r: Range<usize>, len: usize| len - r.end..len - r.start;
    let c = match left {
        true => osis_crdt::changes(&rev(o), &rev(n)).into_iter().rev().map(|(a, b)| (flip(a, o.len()), flip(b, n.len()))).collect(),
        false => osis_crdt::changes(o, n),
    };
    match (c.first(), c.last()) {
        (Some(f), Some(l)) if whole => vec![(f.0.start..l.0.end, f.1.start..l.1.end)],
        _ => c,
    }
}

/// `buf` with the user's change `base -> new` placed in it (`TextSession::edit`), where `buf` is
/// `base` with merges the UI does not show yet. The change is read as one splice of `base`, the
/// merges as changes of `base`: as one change, else as the char diff, each tried with the splice
/// leftmost and the merges rightmost, then the reverse; the first reading where they are
/// disjoint, else the char diff's first. The splice removes the chars of `base` it removed that
/// the merges kept, and inserts where its point is in `buf`: after a merge's insert there, at the
/// end of a merge's change it falls inside.
fn placed(base: &str, new: &str, buf: &str) -> String {
    let (sh, nw, rm): (Vec<char>, Vec<char>, Vec<char>) = (base.chars().collect(), new.chars().collect(), buf.chars().collect());
    let reading = |left: bool, whole: bool| (one_splice(&sh, &nw, left), changes(&sh, &rm, !left, whole));
    let ((del, ins), merged) = [(true, true), (false, true), (true, false), (false, false)]
        .into_iter()
        .map(|(left, whole)| reading(left, whole))
        .find(|((d, _), m)| m.iter().all(|(o, _)| d.end <= o.start || d.start >= o.end))
        .unwrap_or_else(|| reading(true, false));
    let to_buf = |p: usize| match merged.iter().take_while(|(o, _)| o.start < p || o.end <= p).last() {
        Some((o, n)) if o.end <= p => p - o.end + n.end,
        Some((_, n)) => n.end,
        None => p,
    };
    let gone: std::collections::BTreeSet<usize> = del.clone().filter(|i| !merged.iter().any(|(o, _)| o.contains(i))).map(to_buf).collect();
    let at = to_buf(del.start);
    let mut out = String::new();
    for (j, c) in rm.iter().enumerate() {
        if j == at {
            out.extend(ins);
        }
        if !gone.contains(&j) {
            out.push(*c);
        }
    }
    if at == rm.len() {
        out.extend(ins);
    }
    out
}

/// What a session tells its editor, on whichever thread it comes up.
pub enum Told<'a> {
    /// The field was merged into the buffer: the text now, and the edits from the buffer before.
    Merged(&'a str, &'a [Splice]),
    /// Typing that no caller waits for could not be committed. It stays in the buffer, but where the field was written
    /// meanwhile or the session ended.
    Failed(Error),
}

struct State {
    /// The text as last committed or merged.
    base: String,
    buf: String,
    last_edit: Option<Instant>,
    /// A timer for the pause is pending.
    armed: bool,
}

/// Called between a save's snapshot and its commit (tests).
pub type SaveHook = Arc<dyn Fn() + Send + Sync>;

/// The node, and the watch of the field: what it last read is what the session last took from it.
struct On {
    db: Osis,
    watch: Watch,
}

struct Session {
    tid: Tid,
    key: DynamicAspectKey,
    path: Path,
    undo: Undo,
    /// Taken briefly, by keystrokes too; never held across a call of osis.
    st: Mutex<State>,
    /// Held across a save or a merge: at most one in flight, so no edit is committed twice and
    /// `base` changes only here. None once the `TextSession` is gone: its drop waits for whoever is at either, so nothing of a
    /// session keeps the node open after.
    save: Mutex<Option<On>>,
    tell: Box<dyn Fn(Told<'_>) + Send + Sync>,
    pause: Duration,
    hook: Option<SaveHook>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl Session {
    /// The field's text now: one that is absent reads empty.
    fn field(&self, r: &Reads) -> Result<String> {
        match r.at(self.tid, self.key.clone()).path(self.path.clone()).get::<Value>()? {
            Some(Value::Str(s)) => Ok(s),
            None => Ok(String::new()),
            Some(_) => Err(Error::Invalid("not a string".into())),
        }
    }

    /// `field`, and called again once it differs from this.
    fn follow(&self, on: &On) -> Result<String> {
        on.watch.read(|r| self.field(r))
    }

    /// Commits `base -> buf`: whether anything changed.
    fn save(&self) -> Result<bool> {
        let (saved, other) = {
            let g = lock(&self.save);
            let Some(on) = &*g else { return Ok(false) };
            let (told, saved) = self.save_held(&on.db)?;
            (saved, saved && self.follow(on).is_ok_and(|now| now != told))
        };
        // what another wrote beside it is merged now: the watch tells only what differs from what it read
        if other {
            self.merge();
        }
        Ok(saved)
    }

    /// `save` with `save` held: the text the field was told (the new `base`), and whether that was anything. The buffer is
    /// snapshotted, committed unlocked, and the snapshot becomes `base`: typing meanwhile stays pending.
    fn save_held(&self, db: &Osis) -> Result<(String, bool)> {
        let (base, buf) = {
            let st = lock(&self.st);
            (st.base.clone(), st.buf.clone())
        };
        if buf == base {
            return Ok((buf, false));
        }
        if let Some(h) = &self.hook {
            h();
        }
        if db.aspects(self.tid)?.is_empty() {
            return Err(Error::UnknownThing { tid: self.tid });
        }
        let mut w = self.undo.write(db);
        w.at(self.tid, self.key.clone()).path::<String>(self.path.clone()).edit(&base, &buf)?;
        w.commit()?;
        lock(&self.st).base = buf.clone();
        Ok((buf, true))
    }

    /// Called as the field reads otherwise. Unless it reads `base` (an echo of this session's commit), pending typing is
    /// committed (osis merges it) and the merged text replaces the buffer. Typing that comes in meanwhile is committed
    /// and merged by another round. Typing that cannot be committed is told and goes from the buffer (the merged text
    /// wins), except on a thing not here, where it stays pending.
    fn merge(&self) {
        let g = lock(&self.save);
        let Some(on) = &*g else { return };
        match self.follow(on) {
            Ok(now) if now != lock(&self.st).base => {}
            _ => return,
        }
        let (merged, edits) = loop {
            let told = match self.save_held(&on.db) {
                Ok((told, _)) => Some(told),
                Err(e) => {
                    let gone = matches!(e, Error::UnknownThing { .. });
                    (self.tell)(Told::Failed(e));
                    if gone {
                        return;
                    }
                    None
                }
            };
            let Ok(merged) = self.follow(on) else { return };
            let mut st = lock(&self.st);
            if told.is_some_and(|t| t != st.buf) {
                continue;
            }
            let edits = splices(&st.buf, &merged);
            st.base = merged.clone();
            st.buf = merged.clone();
            break (merged, edits);
        };
        // no call under a lock: it may ask this session anything
        drop(g);
        if !edits.is_empty() {
            (self.tell)(Told::Merged(&merged, &edits));
        }
    }
}

/// Commits `s` once it has been without typing for its pause, `d` from now at the soonest.
fn arm(s: Weak<Session>, d: Duration) -> bool {
    std::thread::Builder::new()
        .name("osis-typing".into())
        .spawn(move || {
            std::thread::sleep(d);
            let Some(s) = s.upgrade() else { return };
            {
                let mut st = lock(&s.st);
                match st.last_edit.map(|t| t.elapsed()) {
                    Some(e) if e < s.pause => {
                        st.armed = arm(Arc::downgrade(&s), s.pause - e);
                        return;
                    }
                    // a keystroke during the save starts the next pause
                    _ => (st.armed, st.last_edit) = (false, None),
                }
            }
            // on failure the edits stay in the buffer; the next keystroke arms another try
            if let Err(e) = s.save() {
                (s.tell)(Told::Failed(e));
            }
        })
        .is_ok()
}

/// A text buffer bound to a string position of an aspect.
pub struct TextSession(Arc<Session>);

impl std::fmt::Debug for TextSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "TextSession({} {:?})", self.0.tid, self.0.key)
    }
}

impl TextSession {
    /// A session on the string at `path` of `key` on `tid`, an absent one empty, its commits remembered by `undo`. `tell` hears of merges and failures.
    pub fn open(db: &Osis, undo: &Undo, tid: Tid, key: DynamicAspectKey, path: Path, tell: impl Fn(Told<'_>) + Send + Sync + 'static) -> Result<TextSession> {
        TextSession::open_with(db, undo, tid, key, path, tell, PAUSE, None)
    }

    /// `open`, with its pause and `SaveHook` (tests).
    #[allow(clippy::too_many_arguments)]
    pub fn open_with(db: &Osis, undo: &Undo, tid: Tid, key: DynamicAspectKey, path: Path, tell: impl Fn(Told<'_>) + Send + Sync + 'static, pause: Duration, hook: Option<SaveHook>) -> Result<TextSession> {
        let st = State { base: String::new(), buf: String::new(), last_edit: None, armed: false };
        let s = Arc::new(Session { tid, key, path, undo: undo.clone(), st: Mutex::new(st), save: Mutex::new(None), tell: Box::new(tell), pause, hook });
        let mut g = lock(&s.save);
        let of = Arc::downgrade(&s);
        let watch = db.watch(move |_| {
            if let Some(s) = of.upgrade() {
                s.merge();
            }
        });
        let on = On { db: db.clone(), watch };
        let now = match s.follow(&on) {
            Ok(now) => now,
            Err(e) => {
                // a call of the watch may wait for this, and `on`'s drop for that call
                drop(g);
                return Err(e);
            }
        };
        *g = Some(on);
        {
            let mut st = lock(&s.st);
            (st.base, st.buf) = (now.clone(), now);
        }
        drop(g);
        Ok(TextSession(s))
    }

    /// The buffer now.
    pub fn text(&self) -> String {
        lock(&self.0.st).buf.clone()
    }

    /// Writes the user's change `base -> new` into the buffer, `base` being the text the UI
    /// showed. Merges into the buffer the UI does not show yet are kept: the change removes what
    /// it removed that they kept and inserts where its point went (the UI then shows both, as it is told).
    pub fn edit(&self, base: &str, new: &str) {
        if base == new {
            return;
        }
        let mut st = lock(&self.0.st);
        st.buf = placed(base, new, &st.buf);
        st.last_edit = Some(Instant::now());
        if !st.armed {
            st.armed = arm(Arc::downgrade(&self.0), self.0.pause);
        }
    }

    /// Commits what changed since the last commit as one commit, and says whether anything did; `UnknownThing` (the edits
    /// kept) when the thing is not here any more.
    pub fn commit(&self) -> Result<bool> {
        self.0.save()
    }
}

impl Drop for TextSession {
    fn drop(&mut self) {
        let mut g = lock(&self.0.save);
        let on = g.take();
        if let Some(Err(e)) = on.as_ref().map(|on| self.0.save_held(&on.db)) {
            (self.0.tell)(Told::Failed(e));
        }
        // a call of the watch may wait for this, and `on`'s drop for that call
        drop(g);
    }
}
