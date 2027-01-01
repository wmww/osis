//! Writing notifications (notes/notifications.md, Writing): what the node noted in memory
//! (`Events::notify`) becomes fires of `notification~0` on its node root, each a commit of its
//! own, written after the work that found it, never inside it.

use super::Engine;
use super::write::Mutation;
use crate::events::notices::Note;
use osis_base::{Mono, Time};
use osis_schema::core_types::{NOTIFICATION, Notification};

impl Engine {
    /// Notes a notification, written by the next `write_notifications`.
    pub fn notify(&mut self, n: Note) {
        self.core.events.notify(n, self.clock.mono());
    }

    /// Writes every notification due: a report's fire, or an edit raising its count once its
    /// interval passed (`events::notices`), or with `closing` every count not yet written. A
    /// write refused (N's setting keeps none, or the node closed) drops the report and is never
    /// itself reported. Returns when the next edit is due.
    pub fn write_notifications(&mut self, closing: bool) -> Option<Mono> {
        if self.closed() {
            return None;
        }
        self.core.events.settle();
        let (now, wall) = (self.clock.mono(), self.clock.now_wall_ms());
        let node = self.root();
        // a time noted on the monotonic clock, as wall time now reads it
        let at = |m: Mono| Time(wall.0.saturating_sub(now.0.saturating_sub(m.0)));
        for (k, r) in self.core.events.notices.due(now, closing) {
            let message = match r.overflow {
                true => format!("{} (and more like it, from other sources)", r.note.message),
                false => r.note.message.clone(),
            };
            let n = Notification { kind: Some(r.note.kind), message, details: r.note.details.clone(), count: r.count, first: at(r.first), last: at(r.last), things: r.note.things.clone(), actors: r.note.actors.clone(), commit: r.note.commit };
            let mut m = Mutation::new();
            let mut edits = None;
            let written = (|| {
                m.set(node, &NOTIFICATION, &n)?;
                // an edit of a fire still listed here; else (out of history, purged) a fire anew
                if let Some(o) = r.id
                    && self.replaceable(&node, &NOTIFICATION.name(), &o, &self.core.me())?
                {
                    m.replaces(node, &NOTIFICATION, o)?;
                    edits = Some(o);
                }
                self.write(m)
            })();
            match written {
                Ok(Some(w)) => self.core.events.notices.written(&k, edits.unwrap_or(w.id), r.count, now),
                Ok(None) => self.core.events.notices.drop_report(&k),
                Err(e) => {
                    tracing::debug!("notification not written: {e}");
                    self.core.events.notices.drop_report(&k);
                }
            }
        }
        self.core.events.notices.next_due()
    }

    /// The notifications noted and not yet closed (tests: what was noted).
    #[doc(hidden)]
    pub fn noted(&self) -> Vec<(Note, u64)> {
        self.core.events.settled().reports().map(|r| (r.note.clone(), r.count)).collect()
    }
}
