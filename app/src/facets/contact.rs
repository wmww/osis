//! `contact:*`: a person's fields.

use osis_kit::store::Reader;
use crate::contact::{EMAILS, Labeled, NAMES, NICKNAME, Names, ORG, PHONES, PROFILE, names, org};
use osis_kit::facets::fields::{Edit, Row};
use osis_kit::store::Data;
use osis_kit::view::{Act, Action, Block, Cx, Do, Facet, FormRow, Icon, Input, Mark, Offer, Section, Summary};
use osis::{Path, Result, Tid};

/// What saving a form row does.
#[derive(Clone, Debug, PartialEq, Eq)]
enum FormAct {
    /// Writes the row's value at its path.
    Field(Row),
    /// Renames a map entry (an email address, a phone number); empty text removes it.
    RenameKey { ak: &'static str, old: String },
    /// Adds a map entry keyed by the text.
    AddKey { ak: &'static str },
}

/// A contact's form: names, nickname, title, organisation, emails, phones.
pub fn contact_form(d: &Reader, t: Tid) -> Result<Vec<FormRow>> {
    let row = |label: &str, value: String, placeholder: &str, act: FormAct| FormRow { label: label.into(), sub: String::new(), depth: 0, value, placeholder: placeholder.into(), save: Some(Do::new(Save(t, act))) };
    let n = d.db.at(t, NAMES).get()?;
    let o = d.db.at(t, ORG).get()?;
    // a text field of `ak` at `path`
    let field = |label: &str, ak: &str, path: Path, name: &str, value: String, optional: bool| {
        row(label, value, "", FormAct::Field(Row { ak: ak.into(), path, depth: 0, label: name.into(), ty: String::new(), value: String::new(), edit: Edit::Text, optional }))
    };
    let mut out = vec![
        field("Given name", "contact:names.0", Path::root().push(names::GIVEN), "given", n.as_ref().and_then(|n| n.given.clone()).unwrap_or_default(), true),
        field("Family name", "contact:names.0", Path::root().push(names::FAMILY), "family", n.as_ref().and_then(|n| n.family.clone()).unwrap_or_default(), true),
        field("Nickname", "contact:nickname.0", Path::root(), "nickname", d.db.at(t, NICKNAME).get()?.unwrap_or_default(), false),
        field("Title", "contact:org.0", Path::root().push(org::TITLE), "title", o.as_ref().map(|o| o.title.clone()).unwrap_or_default(), false),
        field("Organisation", "contact:org.0", Path::root().push(org::NAME), "name", o.as_ref().map(|o| o.name.clone()).unwrap_or_default(), false),
    ];
    for (ak, key, label, add) in [("contact:emails.0", EMAILS, "Email", "Add an email"), ("contact:phones.0", PHONES, "Phone", "Add a phone")] {
        for k in d.db.at(t, key).get()?.unwrap_or_default().into_keys() {
            out.push(row(label, k.clone(), "removed when empty", FormAct::RenameKey { ak, old: k }));
        }
        out.push(row(label, String::new(), add, FormAct::AddKey { ak }));
    }
    Ok(out)
}

/// Saves a form row's text.
fn form_apply(d: &Data, t: Tid, act: &FormAct, text: &str) -> Result<()> {
    let text = text.trim();
    match act {
        // a field of an absent struct is written alone (reads fill the others from defaults):
        // writing the whole struct first would overwrite a concurrent write to a sibling
        FormAct::Field(row) => d.set_field(t, row, text),
        FormAct::RenameKey { ak, old } if text != old => {
            let key = d.registry.key(ak)?;
            let entry = d.db.at(t, key.clone()).path(Path::root().push(old.as_str())).get()?.unwrap_or(Labeled { label: String::new(), pref: false });
            d.commit(|w| {
                w.at(t, key.clone()).path::<osis::Value>(Path::root().push(old.as_str())).remove()?;
                if !text.is_empty() {
                    w.at(t, key.clone()).path(Path::root().push(text)).set(&entry)?;
                }
                Ok(())
            })
        }
        FormAct::AddKey { ak } if !text.is_empty() => {
            let key = d.registry.key(ak)?;
            d.commit(|w| w.at(t, key).path(Path::root().push(text)).set(&Labeled { label: String::new(), pref: false }))
        }
        FormAct::RenameKey { .. } | FormAct::AddKey { .. } => Ok(()),
    }
}

pub struct ContactFacet;
pub static FACET: ContactFacet = ContactFacet;

#[derive(Clone, Debug, PartialEq)]
struct Save(Tid, FormAct);

impl Action for Save {
    fn run(&self, act: &Act, input: &Input) -> Result<()> {
        let Input::Text(text) = input else { return Ok(()) };
        form_apply(act.data, self.0, &self.1, text)
    }
}

fn start(_: &Data, w: &mut osis_kit::store::Write<'_>, t: Tid) -> Result<()> {
    w.at(t, NAMES).set(&Names { given: None, family: None, middle: None, prefix: None, suffix: None })
}

fn initials(name: &str) -> String {
    let s: String = name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect();
    if s.is_empty() { "?".into() } else { s.to_uppercase() }
}

impl Facet for ContactFacet {
    fn id(&self) -> &'static str {
        "contact"
    }
    fn claims(&self, ak: &str) -> bool {
        ak.starts_with("contact:")
    }
    fn summarize(&self, cx: &Reader, t: Tid, s: &mut Summary) -> Result<()> {
        s.words.insert(0, "Person".into());
        s.mark = Mark::Initials(initials(&s.name));
        s.profile = cx.db.at(t, PROFILE).get()?.map(|w| w.0);
        if s.sub.is_empty() {
            let org = cx.db.at(t, ORG).get()?.map(|o| if o.title.is_empty() { o.name } else { o.title }).filter(|x| !x.is_empty());
            s.sub = match org {
                Some(o) => o,
                None => cx.db.at(t, EMAILS).get()?.and_then(|m| m.into_keys().next()).unwrap_or_else(|| "Contact".into()),
            };
        }
        Ok(())
    }
    fn show(&self, cx: &Cx, t: Tid) -> Result<Section> {
        let mut rows = contact_form(cx, t)?;
        if !cx.may_write(t)? {
            rows.retain(|r| !r.value.is_empty());
            rows.iter_mut().for_each(|r| r.save = None);
        }
        Ok(Section::of(vec![Block::Form { rows, wide: false }]))
    }
    fn search(&self, cx: &Reader, t: Tid) -> Result<Vec<String>> {
        let mut parts = Vec::new();
        if let Some(o) = cx.db.at(t, ORG).get()? {
            parts.extend([o.name, o.department, o.title]);
        }
        parts.extend(cx.db.at(t, EMAILS).get()?.unwrap_or_default().into_keys());
        parts.extend(cx.db.at(t, PHONES).get()?.unwrap_or_default().into_keys());
        Ok(parts.into_iter().filter(|s| !s.is_empty()).collect())
    }
    fn offers(&self, cx: &Reader, t: Option<Tid>) -> Result<Vec<Offer>> {
        Ok(match t {
            Some(t) if cx.has(t, "contact:")? => Vec::new(),
            Some(_) => vec![Offer { id: "person-fields", label: "Person fields", icon: Icon::Contact, set: start }],
            None => vec![Offer { id: "person", label: "Person", icon: Icon::Contact, set: start }],
        })
    }
}
