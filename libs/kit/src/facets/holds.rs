//! A set of things: from `ui:collection.0`, a `tag.0` thing, or a thing whose `holds.0` holds some.

use crate::store::Reader;
use crate::schema::{Arrange, COLLECTION, CREATING, CollectionOrder, CollectionSource, WEEK};
use crate::store::Data;
use crate::view::source::{items, of};
use crate::view::{Act, Action, Block, Chip, Cx, Do, Facet, Icon, Input, Mark, Offer, Section, Summary, Toggle, arrange};
use crate::view::paged::{Shape, Style};
use osis::core::{TAG, Tag};
use osis::{Result, Tid};

pub struct HoldsFacet;
pub static FACET: HoldsFacet = HoldsFacet;

/// Colours a new tag takes, in turn.
pub const TAG_COLORS: [&str; 8] = ["#ef4444", "#f59e0b", "#22c55e", "#06b6d4", "#3b82f6", "#8b5cf6", "#ec4899", "#64748b"];

fn start(d: &Data, w: &mut crate::store::Write<'_>, t: Tid) -> Result<()> {
    let c = TAG_COLORS.get(d.all_tags()?.len() % TAG_COLORS.len()).map(|c| c.to_string());
    w.at(t, TAG).set(&Tag { color: c })
}

#[derive(Clone, Debug, PartialEq)]
struct SetWeek(String, i64);
impl Action for SetWeek {
    fn run(&self, act: &Act, _: &Input) -> Result<()> {
        if self.1 == 0 { act.clear_state(WEEK, &self.0) } else { act.set_state(WEEK, &self.0, &self.1) }
    }
}

/// How the viewer arranges a set.
#[derive(Clone, Debug, PartialEq)]
struct SetArranged(Tid, Arrange);
impl Action for SetArranged {
    fn run(&self, act: &Act, _: &Input) -> Result<()> {
        act.set_arranged(self.0, &self.1)
    }
}

/// Drags one of the favorites this set shows to another's place.
#[derive(Clone, Debug, PartialEq)]
struct MoveFavorite(Tid);
impl Action for MoveFavorite {
    fn run(&self, act: &Act, input: &Input) -> Result<()> {
        let Input::Reorder { from, to } = input else { return Ok(()) };
        let mut items = (*items(act, self.0)?).clone();
        if *from >= items.len() {
            return Ok(());
        }
        let x = items.remove(*from);
        act.move_favorite(x, items.get(*to..).unwrap_or_default())
    }
}

impl Facet for HoldsFacet {
    fn id(&self) -> &'static str {
        "holds"
    }
    fn claims(&self, ak: &str) -> bool {
        [COLLECTION.name(), TAG.name()].iter().any(|k| k.as_str() == ak)
    }
    /// `collection.0` or `tag.0`, or a thing that holds something.
    fn applies(&self, cx: &Reader, t: Tid) -> Result<bool> {
        Ok(cx.aspects(t)?.iter().any(|a| self.claims(a)) || !cx.holds(t)?.is_empty())
    }
    fn summarize(&self, cx: &Reader, t: Tid, s: &mut Summary) -> Result<()> {
        let view = cx.collection(t)?;
        let is_tag = cx.has(t, TAG.name().as_str())?;
        s.words.insert(0, if is_tag && view.is_none() { "Tag" } else { "Collection" }.into());
        let v = of(cx, t)?;
        s.mark = Mark::Icon(match (view.is_some(), &v.arrange) {
            (true, Arrange::Days) => Icon::Calendar,
            (true, Arrange::Cards) => Icon::People,
            (true, Arrange::Outline) => Icon::Tags,
            (true, _) => Icon::Recent,
            (false, _) => Icon::Tag,
        });
        if view.is_some() && matches!(v.arrange, Arrange::Rows) {
            s.sub = "Last touched first".into();
            return Ok(());
        }
        let n = crate::view::source::count(cx, t)?;
        s.sub = format!("{n} {}", if n == 1 { "item" } else { "items" });
        Ok(())
    }
    fn show(&self, cx: &Cx, t: Tid) -> Result<Section> {
        let view = of(cx, t)?;
        let arranged = cx.arranged(t)?.unwrap_or_else(|| view.arrange.clone());
        let week = cx.state(WEEK, &cx.path())?.unwrap_or(0);
        let favorites = view.source == CollectionSource::Favorites;
        let cfg = cx.config();
        let mut blocks = Vec::new();
        let arranged = cfg.get("arrange").and_then(arrange_named).unwrap_or(arranged);
        let shape = Shape {
            cols: cfg.get("cols").and_then(|c| c.parse().ok()).unwrap_or(0),
            new: (favorites && cfg.get("cols").is_none()).then(toggle_creating),
            reorder: (favorites && view.order == CollectionOrder::Own).then(|| Do::new(MoveFavorite(t))),
            open: Some(Do::new(crate::view::Open(Some(t)))),
            ..Shape::new(Style::Card)
        };
        let choices = [(Arrange::Cards, "Cards", Icon::Tag), (Arrange::Rows, "Rows", Icon::List), (Arrange::Days, "Days", Icon::Calendar), (Arrange::Outline, "Outline", Icon::Tags), (Arrange::Stream, "Stream", Icon::Recent)];
        let chips: Vec<Chip> = choices.into_iter().map(|(a, label, icon)| Chip::choice(icon, label, a == arranged, Do::new(SetArranged(t, a)))).collect();
        if !cfg.flag("no_chooser") {
            blocks.push(Block::Chips(chips));
        }
        if matches!(arranged, Arrange::Days) {
            use crate::time::{DAY, fmt_day};
            let monday = arrange::week_from(cx, week)?;
            blocks.push(Block::Chips(vec![Chip::action(Icon::Back, "Earlier", Do::new(SetWeek(cx.path(), week - 1))), Chip::action(Icon::Calendar, "This week", Do::new(SetWeek(cx.path(), 0))), Chip::action(Icon::Plus, "Later", Do::new(SetWeek(cx.path(), week + 1)))]));
            blocks.push(Block::Label(format!("{} – {}", fmt_day(monday / DAY), fmt_day(monday / DAY + 6))));
        }
        let placed = arrange::place(cx, t, &view, &arranged, week, shape, &Do::new(SetArranged(t, Arrange::Rows)))?;
        if matches!(&placed, Block::List(l) if l.is_empty()) {
            blocks.push(Block::Line("Nothing here yet.".into()));
        }
        blocks.push(placed);
        Ok(Section::of(blocks))
    }
    fn offers(&self, cx: &Reader, t: Option<Tid>) -> Result<Vec<Offer>> {
        Ok(match t {
            Some(t) if cx.has(t, TAG.name().as_str())? => Vec::new(),
            _ => vec![Offer { id: "tag", label: "Tag", icon: Icon::Tag, set: start }],
        })
    }
}

/// An arrangement by its config name.
fn arrange_named(s: &str) -> Option<Arrange> {
    Some(match s {
        "cards" => Arrange::Cards,
        "rows" => Arrange::Rows,
        "days" => Arrange::Days,
        "outline" => Arrange::Outline,
        "stream" => Arrange::Stream,
        _ => return None,
    })
}

/// Shows or hides the list of what can be made new (the shell's New).
pub fn toggle_creating() -> Do {
    Do::new(Toggle(CREATING, "shell".into()))
}
