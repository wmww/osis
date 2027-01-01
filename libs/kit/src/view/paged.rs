//! The one list block (notes/fast.md): `cx.list(page, row)`. `page` returns keys of a window
//! of the list, `row` runs only for those. Where the window is lives in a local cell per list, set
//! by the list widget as it scrolls, so a render asks only for what is shown and scrolling is a
//! re-render of one node.

use super::{Cx, Do, Entry, Local, ViewSpec};
use osis::{Result, Tid};

/// Rows a list holds before the widget has said how much it wants, all a list laid out whole
/// shows before its more row, and the window's unit for everything the harness bounds (Minor:
/// past the shown rows a little extra is built, or a tall list loads once more; 0 would show
/// nothing, or only a whole list's more row, infinity builds the whole list).
pub const WINDOW: usize = 64;
/// The most rows on one side of a window a list ever asks for (Resource bound: a viewport cannot
/// use more; 0 would never scroll, infinity lets a widget ask for a whole history).
pub const MAX_SIDE: usize = 512;

/// A place in a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum At {
    /// The first rows.
    Start,
    /// The last rows.
    End,
    /// This key and the rows after it, in list order. The number: where the row last stood, to
    /// keep the place when the key has left the list, or the row asked for when the key is empty
    /// (`None`: from the top).
    From(String, Option<usize>),
    /// The rows just before this key (or row), in list order.
    Before(String, Option<usize>),
}

impl At {
    /// Whether the row `key` is on the side asked for, in a list its keys sort.
    pub fn takes(&self, key: &str) -> bool {
        match self {
            At::Start | At::End => true,
            At::From(k, _) => key >= k.as_str(),
            At::Before(k, _) => key < k.as_str(),
        }
    }
}

/// A window of a list, in list order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page<T> {
    pub rows: Vec<T>,
    /// More rows lie past this window, in the direction it was asked for.
    pub more: bool,
    /// The index of `rows[0]` in the whole list, when the source knows it (a reorderable or
    /// column-aligned list needs it).
    pub first: Option<usize>,
    /// How many rows the whole list has, when the source knows it.
    pub total: Option<usize>,
}

impl<T> Default for Page<T> {
    fn default() -> Page<T> {
        Page { rows: Vec::new(), more: false, first: None, total: None }
    }
}

/// What a row of a page is called.
pub trait Row {
    fn key(&self) -> String;
}

impl Row for Tid {
    fn key(&self) -> String {
        self.to_string()
    }
}

impl Row for Entry {
    fn key(&self) -> String {
        self.key.clone()
    }
}

/// A window of a list held whole, in order: what a set source pages over. `pos` is the index of a
/// key; a key that left the list stands at the row that took its place.
pub fn page_of<T: Clone>(all: &[T], pos: impl Fn(&str) -> Option<usize>, at: &At, n: usize) -> Page<T> {
    let place = |k: &str, row: Option<usize>| pos(k).or(row).unwrap_or(0).min(all.len());
    let (from, to) = match at {
        At::Start => (0, n.min(all.len())),
        At::End => (all.len().saturating_sub(n), all.len()),
        At::From(k, r) => {
            let i = place(k, *r);
            (i, (i + n).min(all.len()))
        }
        At::Before(k, r) => {
            let i = place(k, *r);
            (i.saturating_sub(n), i)
        }
    };
    let more = match at {
        At::Start | At::From(..) => to < all.len(),
        At::End | At::Before(..) => from > 0,
    };
    Page { rows: all.get(from..to).unwrap_or_default().to_vec(), more, first: Some(from), total: Some(all.len()) }
}

/// Where a list looks: the row at its top (or its first or last rows, while none has been chosen),
/// and how many rows it wants on each side of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListWindow {
    /// `None`: the start of the list, or the end of one that follows its end.
    pub anchor: Option<String>,
    /// The row's place in the list (`anchor` empty: a jump to that row, a key not known yet).
    pub row: Option<usize>,
    pub before: usize,
    pub after: usize,
    /// `Shape::scope` when this window was chosen: another scope starts over.
    pub scope: String,
}

impl Default for ListWindow {
    fn default() -> ListWindow {
        ListWindow { anchor: None, row: None, before: 0, after: WINDOW, scope: String::new() }
    }
}

/// Each list's window, by its path.
pub const LIST_WINDOW: Local<ListWindow> = Local::new("list window", ListWindow::default);

/// How rows are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// One after another, each as tall as it needs.
    Stream,
    Card,
    Row,
}

/// A list's shape, the same whatever is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub style: Style,
    /// Columns (0: as many as fit).
    pub cols: usize,
    /// Dragging a row reorders the source.
    pub reorder: Option<Do>,
    /// A "new" tile at the end.
    pub new: Option<Do>,
    /// Opens what this list lists on a page of its own. A list laid out whole (not its page's
    /// scroller) offers it as a row past its window while rows remain there.
    pub open: Option<Do>,
    /// Opens at the end, and stays at the end while scrolled there.
    pub follow_end: bool,
    /// What this list lists, where that can change under one id (a search's query): a new scope
    /// is a new list, at its start.
    pub scope: String,
}

impl Shape {
    pub fn new(style: Style) -> Shape {
        Shape { style, cols: 0, reorder: None, new: None, open: None, follow_end: false, scope: String::new() }
    }
}

/// One row as shown.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Entry(Entry),
    /// A label across the list, naming what follows.
    Label(String),
    /// A child view of this list, at the row's key.
    View(ViewSpec),
    /// The "new" tile.
    New(Do),
}

impl From<Entry> for Item {
    fn from(e: Entry) -> Item {
        Item::Entry(e)
    }
}

impl From<ViewSpec> for Item {
    fn from(v: ViewSpec) -> Item {
        Item::View(v)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ListRow {
    pub key: String,
    pub item: Item,
}

/// A window of a list, as a block. Only `Cx::list` makes one.
#[derive(Clone, Debug, PartialEq)]
pub struct List {
    pub(crate) id: String,
    pub(crate) shape: Shape,
    pub(crate) rows: Vec<ListRow>,
    pub(crate) more_before: bool,
    pub(crate) more_after: bool,
    pub(crate) first: Option<usize>,
    pub(crate) total: Option<usize>,
    /// Rows past the window on the side it has more (after, else before), when known.
    pub(crate) left: Option<usize>,
    /// The row at the top when built, for a widget made fresh (a rebuild keeps the place).
    pub(crate) anchor: Option<usize>,
}

impl List {
    /// The rows shown.
    pub fn rows(&self) -> &[ListRow] {
        &self.rows
    }
    /// The entries shown.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.rows.iter().filter_map(|r| match &r.item {
            Item::Entry(e) => Some(e),
            _ => None,
        })
    }
    /// The index in the whole list of the first row shown, when known.
    pub fn first(&self) -> Option<usize> {
        self.first
    }
    /// Rows past the window on the side it has more (after, else before), when known.
    pub fn left(&self) -> Option<usize> {
        self.left
    }
    /// Nothing to show.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
    /// The keys of child views shown.
    pub(crate) fn views(&self) -> impl Iterator<Item = (&str, &ViewSpec)> {
        self.rows.iter().filter_map(|r| match &r.item {
            Item::View(v) => Some((r.key.as_str(), v)),
            _ => None,
        })
    }
    pub(crate) fn frame_eq(&self, other: &List) -> bool {
        self.id == other.id && self.shape == other.shape
    }
}

impl Cx {
    /// The list block. `page` gives keys of a window of the list; `row` makes a row for each of
    /// those, and is not asked for any other (`None` leaves it out). `id` tells a node's lists
    /// apart. There is no other way to make a list.
    pub fn list<T: Row, I: Into<Item>>(&self, id: &str, shape: Shape, page: impl Fn(&At, usize) -> Result<Page<T>>, row: impl Fn(&Cx, &T) -> Result<Option<I>>) -> Result<super::Block> {
        let path = format!("{}#{id}", self.path());
        let mut w = self.local_at(LIST_WINDOW, &path)?;
        if w.scope != shape.scope {
            w = ListWindow::default();
        }
        let (rows, more_before, more_after, first, total, before_n) = if w.anchor.is_none() && w.row.is_none() {
            let (at, more_before) = if shape.follow_end { (At::End, true) } else { (At::Start, false) };
            let p = page(&at, WINDOW)?;
            (p.rows, more_before && p.more, !more_before && p.more, p.first, p.total, None)
        } else {
            let k = w.anchor.clone().unwrap_or_default();
            let after = page(&At::From(k.clone(), w.row), w.after.clamp(1, MAX_SIDE))?;
            let before = page(&At::Before(k, w.row), w.before.min(MAX_SIDE))?;
            let n = before.rows.len();
            let first = after.first.map(|f| f.saturating_sub(n)).or(before.first);
            let total = after.total.or(before.total);
            let mut rows = before.rows;
            let (more_after, ab) = (after.more, after.rows);
            rows.extend(ab);
            (rows, before.more, more_after, first, total, Some(n))
        };
        let left = if more_after { total.zip(first).map(|(t, f)| t.saturating_sub(f + rows.len())) } else if more_before { first } else { None };
        let mut out = Vec::with_capacity(rows.len() + 1);
        // what `row` leaves out moves the anchor up with it
        let mut anchor = before_n;
        for (i, t) in rows.iter().enumerate() {
            match row(self, t)? {
                Some(r) => out.push(ListRow { key: t.key(), item: r.into() }),
                None => {
                    if before_n.is_some_and(|n| i < n) {
                        anchor = anchor.map(|a| a.saturating_sub(1));
                    }
                }
            }
        }
        if let Some(n) = shape.new.clone().filter(|_| !more_after) {
            out.push(ListRow { key: "new".into(), item: Item::New(n) });
        }
        Ok(super::Block::List(List { id: path, shape, rows: out, more_before, more_after, first, total, left, anchor }))
    }
}
