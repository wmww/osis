//! `body.0`: a thing's text.

use crate::store::Reader;
use crate::view::{Block, Cx, Facet, Icon, Offer, Section, Summary, TextRole};
use osis::core::BODY;
use osis::{Result, Tid};

pub struct BodyFacet;
pub static FACET: BodyFacet = BodyFacet;

/// A body to write in.
fn start(_: &crate::store::Data, w: &mut crate::store::Write<'_>, t: Tid) -> Result<()> {
    w.at(t, BODY).set(&String::new())
}

/// A new thing is a note: nothing to write beyond what creation does.
fn note(_: &crate::store::Data, _: &mut crate::store::Write<'_>, _: Tid) -> Result<()> {
    Ok(())
}

/// The first non-blank line, trimmed.
fn first_line(s: &str) -> Option<&str> {
    s.lines().map(str::trim).find(|l| !l.is_empty())
}

impl Facet for BodyFacet {
    fn id(&self) -> &'static str {
        "body"
    }
    fn claims(&self, ak: &str) -> bool {
        BODY.name().as_str() == ak
    }
    fn summarize(&self, cx: &Reader, t: Tid, s: &mut Summary) -> Result<()> {
        let body = cx.db.at(t, BODY).get()?.unwrap_or_default();
        if !body.is_empty() {
            s.words.push("Note".into());
        }
        if s.sub.is_empty() {
            s.sub = first_line(&body).unwrap_or("Empty note").to_string();
        }
        Ok(())
    }
    fn show(&self, cx: &Cx, t: Tid) -> Result<Section> {
        if cx.config().flag("read_only") || !cx.may_write(t)? {
            return Ok(Section::of(vec![Block::Text(cx.db.at(t, BODY).get()?.unwrap_or_default())]));
        }
        Ok(Section::of(vec![Block::Editor { thing: t, ak: BODY.name().as_str().into(), key: None, placeholder: "Write something…".into(), role: TextRole::Body, multiline: true, lead: None }]))
    }
    fn search(&self, cx: &Reader, t: Tid) -> Result<Vec<String>> {
        Ok(cx.db.at(t, BODY).get()?.into_iter().collect())
    }
    fn offers(&self, cx: &Reader, t: Option<Tid>) -> Result<Vec<Offer>> {
        Ok(match t {
            None => vec![Offer { id: "note", label: "Note", icon: Icon::Note, set: note }],
            Some(t) if cx.has(t, BODY.name().as_str())? => Vec::new(),
            Some(_) => vec![Offer { id: "text", label: "Text", icon: Icon::Note, set: start }],
        })
    }
}
