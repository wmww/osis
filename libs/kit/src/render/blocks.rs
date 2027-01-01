//! Masonry widgets for `Block`s: the only code that touches widgets apart from the shell.

use crate::store::Data;
use crate::view::paged::{Item, List, ListRow, Style};
use crate::view::{Block, ChipMark, Composer, Do, Entry, FormRow, Mark, Pick, TYPE_IN, TextRole, WindowState};
use osis::Tid;
use crate::icons::Icon;
use crate::masonry::core::{Capitalize, EnterKey, NewWidget, Properties, TextInputHints, Widget, WidgetId, WidgetMut};
use crate::masonry::properties::Padding;
use crate::masonry::properties::types::{CrossAxisAlignment, Length};
use crate::masonry::widgets::{Flex, SizedBox, TextInput};
use crate::theme::{Look, parse};
use crate::widgets::style::{self, Text};
use crate::view::keyed::Op;
use crate::widgets::{Chip as KChip, Panel, PanelKind, Tile, TileGrid, TileIcon, TileStyle, Page, VirtualList, Wrap};
use std::collections::HashMap;
use std::sync::Arc;

/// A form input: what it saves (equal for the same field made anew), the value last saved, the text it shows now.
pub struct FormInput {
    pub save: Do,
    pub saved: String,
    pub text: String,
}

impl FormInput {
    /// Typing in it is not saved.
    pub fn pending(&self) -> bool {
        self.text.trim() != self.saved.trim()
    }
}

/// What a slot's widgets registered, so it can be forgotten with them.
#[derive(Default)]
pub struct Built {
    /// Child views' slots: key and the slot's widget.
    pub children: Vec<(String, WidgetId)>,
    /// Filled children, by key, and the page each fills: its foot is pinned there.
    pub pages: Vec<(String, WidgetId)>,
    /// The field to type in now (`TYPE_IN`).
    pub typing: Option<WidgetId>,
    /// The kept lists, by the index of their block.
    pub lists: HashMap<usize, RowList>,
    ids: Vec<WidgetId>,
}

/// A list's widget and, row by row, its key and what the row registered; its more row's label
/// and side, and what it registered.
pub struct RowList {
    pub widget: WidgetId,
    pub rows: Vec<(String, Built)>,
    pub more: Option<(String, bool, Built)>,
}

impl RowList {
    /// The keys shown, in order.
    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.rows.iter().map(|(k, _)| k)
    }

    /// Applies `ops` (from `reconcile` against `keys()`) to `list` and to the rows. Masonry cannot
    /// move a widget between slots, so a row that moved or changed is rebuilt.
    pub fn apply(&mut self, list: &mut WidgetMut<'_, VirtualList>, ops: &[Op<String>], builder: &mut Builder, rows: &[ListRow], style: Style) {
        for op in ops {
            match op {
                Op::Remove(i) if *i < self.rows.len() => {
                    builder.acts.forget(&self.rows.remove(*i).1);
                    VirtualList::remove_row(list, *i);
                }
                Op::Insert(i, k) if *i <= self.rows.len() => {
                    let (w, _, b) = match rows.get(*i) {
                        Some(row) => builder.row(row, style),
                        None => (NewWidget::new(SizedBox::empty()).erased(), false, Built::default()),
                    };
                    self.rows.insert(*i, (k.clone(), b));
                    VirtualList::insert_row(list, *i, w);
                }
                _ => {}
            }
        }
    }

    /// Makes the more row match `l`'s, when its label or side changed.
    pub fn update_more(&mut self, list: &mut WidgetMut<'_, VirtualList>, builder: &mut Builder, l: &List) {
        if self.more.as_ref().map(|(label, before, _)| (label.clone(), *before)) == more_of(l) {
            return;
        }
        if let Some((_, _, b)) = self.more.take() {
            builder.acts.forget(&b);
        }
        let (row, before) = match builder.more(l) {
            Some((row, label, before, built)) => {
                self.more = Some((label, before, built));
                (Some(row), before)
            }
            None => (None, false),
        };
        VirtualList::set_more(list, row, before);
    }
}

/// What a widget reporting an action does with it.
#[derive(Default)]
pub struct Hooks {
    pub press: Option<Do>,
    /// A chip's ×.
    pub remove: Option<Do>,
    pub reorder: Option<Do>,
    /// A list widget's path for its window (`LIST_WINDOW`), and the slot and block holding it.
    pub list: Option<(String, String, usize)>,
    pub form: Option<FormInput>,
    /// A field panel reporting its input's blur: that input.
    pub blur: Option<WidgetId>,
    pub editor: Option<crate::view::sessions::Key>,
    /// Run on Enter.
    pub enter: Option<Do>,
}

/// The widgets that report an action, and what each does.
#[derive(Default)]
pub struct Acts {
    hooks: HashMap<WidgetId, Hooks>,
    /// Form inputs gone with typing not saved: the same field made anew takes it (`Builder::form_input`), and the shell
    /// saves what is left.
    left: Vec<FormInput>,
}

impl Acts {
    pub fn clear(&mut self) {
        self.left.extend(self.hooks.drain().filter_map(|(_, h)| h.form).filter(FormInput::pending));
    }
    pub fn get(&self, id: WidgetId) -> Option<&Hooks> {
        self.hooks.get(&id)
    }
    pub fn at(&mut self, id: WidgetId) -> &mut Hooks {
        self.hooks.entry(id).or_default()
    }
    /// The first widget whose hooks are so.
    pub fn find(&self, is: impl Fn(&Hooks) -> bool) -> Option<WidgetId> {
        self.hooks.iter().find(|(_, h)| is(h)).map(|(id, _)| *id)
    }
    /// The widget of the editor of this session.
    pub fn editor_for(&self, key: &crate::view::sessions::Key) -> Option<WidgetId> {
        self.find(|h| h.editor.as_ref() == Some(key))
    }
    /// The form input `id`.
    pub fn form(&mut self, id: WidgetId) -> Option<&mut FormInput> {
        self.hooks.get_mut(&id)?.form.as_mut()
    }
    /// The form inputs gone for good with typing not saved.
    pub fn take_left(&mut self) -> Vec<FormInput> {
        std::mem::take(&mut self.left)
    }
    pub fn forget(&mut self, b: &Built) {
        for l in b.lists.values() {
            for row in l.rows.iter().map(|(_, b)| b).chain(l.more.as_ref().map(|(_, _, b)| b)) {
                self.forget(row);
            }
        }
        for id in &b.ids {
            self.left.extend(self.hooks.remove(id).and_then(|h| h.form).filter(FormInput::pending));
        }
    }
}

/// Makes the widgets of blocks, registering what they do: a slot's (`blocks`), or rows the shell
/// patches into a kept list (`RowList::apply`).
pub struct Builder<'a> {
    data: &'a Data,
    window: &'a WindowState,
    look: &'a Arc<Look>,
    acts: &'a mut Acts,
    built: Built,
    current: Option<Tid>,
    path: &'a str,
    /// The block being placed, while it can keep a list: where the list is recorded.
    listing: Option<usize>,
    /// The slot being filled.
    list_slot: Option<String>,
}

impl<'a> Builder<'a> {
    pub fn new(data: &'a Data, window: &'a WindowState, look: &'a Arc<Look>, acts: &'a mut Acts, current: Option<Tid>, path: &'a str) -> Builder<'a> {
        Builder { data, window, look, acts, built: Built::default(), current, path, listing: None, list_slot: None }
    }

    /// Child views the rows made opened, for the shell to give slots.
    pub fn children(self) -> Vec<(String, WidgetId)> {
        self.built.children
    }
}

/// The widgets of `blocks`, registering what they do.
pub fn blocks(data: &Data, window: &WindowState, look: &Arc<Look>, acts: &mut Acts, path: &str, blocks: &[Block], current: Option<Tid>) -> (NewWidget<dyn Widget>, Built) {
    let mut r = Builder { list_slot: Some(path.to_string()), ..Builder::new(data, window, look, acts, current, path) };
    let mut col = style::column(look, 8.0);
    // what fills the space takes what the column is given: a lone child view, or a filled one
    let fill = |b: &Block| matches!(b, Block::Filled { .. } | Block::List(_)) || (blocks.len() == 1 && matches!(b, Block::View { .. }));
    for (i, b) in blocks.iter().enumerate() {
        r.listing = matches!(b, Block::List(_)).then_some(i);
        let w = r.block(b);
        col = if fill(b) { col.with_flex_child(w, 1.0) } else { col.with_child(w) };
    }
    (NewWidget::new(col).erased(), r.built)
}

/// Space between a page and its head and foot, before spacing.
const PAGE_GAP: f64 = 10.0;

/// Puts `foot` at the foot of the page `w`, or takes what is there away.
pub fn set_foot(w: &mut WidgetMut<'_, Page>, look: &Arc<Look>, foot: Option<NewWidget<SizedBox>>) {
    let panel = foot.map(|f| NewWidget::new(Panel::new(f, look.clone(), PanelKind::Panel, (12.0, 14.0))).erased());
    Page::set_foot(w, panel, look.sp(PAGE_GAP));
}

/// A list's more row, offered while rows remain past its window and it can open them
/// (`Shape::open`): its label, and whether those rows are before the window.
pub fn more_of(l: &List) -> Option<(String, bool)> {
    l.shape.open.as_ref().filter(|_| l.more_before || l.more_after)?;
    Some((l.left().map_or_else(|| "More".to_string(), |n| format!("+{n} more")), !l.more_after))
}

fn tint(c: &Option<String>) -> Option<crate::masonry::peniko::Color> {
    c.as_deref().and_then(parse)
}

fn tile_icon(m: &Mark) -> TileIcon {
    match m {
        Mark::Icon(i) => TileIcon::Icon(*i),
        Mark::Initials(s) => TileIcon::Initials(s.clone()),
    }
}

impl Builder<'_> {
    /// What `id` does, to fill in; forgotten with the slot.
    fn hook(&mut self, id: WidgetId) -> &mut Hooks {
        self.built.ids.push(id);
        self.acts.at(id)
    }

    fn press(&mut self, id: WidgetId, d: Do) {
        self.hook(id).press = Some(d);
    }

    fn block(&mut self, b: &Block) -> NewWidget<dyn Widget> {
        let look = self.look.clone();
        match b {
            Block::Heading(s) => style::heading(&look, s, Text::Title),
            Block::Text(s) => style::prose(&look, s, Text::Body).erased(),
            Block::Line(s) => style::prose(&look, s, Text::Muted).erased(),
            Block::Unshown(s) => self.unshown(s),
            Block::Label(s) => style::heading(&look, s, Text::Section),
            Block::Chips(c) => self.chips(c),
            Block::Tabs(tabs) => {
                let mut wrap = Wrap::new(look.clone());
                for t in tabs {
                    let w = NewWidget::new(KChip::new(&t.label, None, ChipMark::Icon(Icon::List), look.clone()).flat(!t.current));
                    self.press(w.id(), t.press.clone());
                    wrap = wrap.with_child(w);
                }
                NewWidget::new(wrap).erased()
            }
            Block::List(l) => self.list(l),
            Block::Days(days) => self.days(days),
            Block::View { key, .. } => self.child(key).erased(),
            Block::Filled { key, plain, above, below, .. } => self.filled(key, *plain, above, below),
            Block::Bar { back, descriptor, favorite, star, more, menu } => self.bar(back, descriptor, *favorite, star, more, menu),
            Block::Form { rows, wide } => self.form(rows, *wide),
            Block::Editor { thing, ak, key, placeholder, role, multiline, lead } => self.editor(*thing, ak, key, placeholder, *role, *multiline, lead),
            Block::Composer(c) => self.composer(c),
            Block::Pick { cols, options } => self.pick(*cols, options),
        }
    }

    /// What stands where something could not be shown: why.
    fn unshown(&self, why: &str) -> NewWidget<dyn Widget> {
        style::prose(self.look, why, Text::Muted).erased()
    }

    /// An empty slot for the child view at `key`.
    fn child(&mut self, key: &str) -> NewWidget<SizedBox> {
        let w = NewWidget::new(SizedBox::empty());
        self.built.children.push((key.to_string(), w.id()));
        w
    }

    /// A child filling a page: what is above it as the page's head, the child and what is below
    /// it in a panel. The child's foot is the page's (`foot_panel`), once it has shown one.
    fn filled(&mut self, key: &str, plain: bool, above: &[Block], below: &[Block]) -> NewWidget<dyn Widget> {
        let look = self.look.clone();
        let sp = |x: f64| look.sp(x);
        let mut head = style::column(&look, 8.0);
        for b in above {
            head = head.with_child(self.block(b));
        }
        // the child takes what the page leaves when everything fits
        let mut body = style::column(&look, 16.0).with_flex_child(self.child(key), 1.0);
        for b in below {
            body = body.with_child(self.block(b));
        }
        let body = NewWidget::new_with_props(body, Properties::new().with(Padding::all(sp(28.0))));
        let body: NewWidget<dyn Widget> = if plain { body.erased() } else { NewWidget::new(Panel::new(body, look.clone(), PanelKind::Panel, (0.0, 0.0)).fill_height(true)).erased() };
        let mut page = Page::new(body, look.clone());
        if !above.is_empty() {
            page = page.with_head(NewWidget::new(head), sp(PAGE_GAP));
        }
        let page = NewWidget::new(page);
        self.built.pages.push((key.to_string(), page.id()));
        page.erased()
    }

    fn bar(&mut self, back: &Option<Do>, descriptor: &str, favorite: bool, star: &Do, more: &Do, menu: &[crate::view::Chip]) -> NewWidget<dyn Widget> {
        use crate::widgets::IconButton;
        let look = self.look.clone();
        let sp = |x: f64| look.sp(x);
        let mut bar = Flex::row().with_gap(Length::px(sp(8.0)));
        if let Some(d) = back {
            let b = NewWidget::new(IconButton::new(Icon::Back, "Home", look.clone()));
            self.press(b.id(), d.clone());
            bar = bar.with_child(b);
        }
        bar = bar.with_child(style::label(&look, descriptor, Text::Muted)).with_flex_spacer(1.0);
        let s = NewWidget::new(IconButton::new(Icon::Star, "Favorite", look.clone()).on(favorite));
        self.press(s.id(), star.clone());
        bar = bar.with_child(s);
        let m = NewWidget::new(IconButton::new(Icon::More, "More", look.clone()));
        self.press(m.id(), more.clone());
        bar = bar.with_child(m);
        let bar = NewWidget::new_with_props(bar, Properties::new().with(Padding::from_vh(0.0, sp(4.0))));
        if menu.is_empty() {
            return bar.erased();
        }
        let menu = self.chips(menu);
        NewWidget::new(style::column(&look, 6.0).with_child(bar).with_child(menu)).erased()
    }

    fn chips(&mut self, chips: &[crate::view::Chip]) -> NewWidget<dyn Widget> {
        let look = self.look.clone();
        let mut wrap = Wrap::new(look.clone());
        for m in chips {
            let w = NewWidget::new(KChip::new(&m.label, tint(&m.color), m.mark, look.clone()).flat(m.flat).removable(m.remove.is_some()));
            if let Some(d) = &m.press {
                self.press(w.id(), d.clone());
            }
            if let Some(d) = &m.remove {
                self.hook(w.id()).remove = Some(d.clone());
            }
            wrap = wrap.with_child(w);
        }
        NewWidget::new(wrap).erased()
    }

    fn tile(&mut self, style: TileStyle, e: &Entry) -> NewWidget<Tile> {
        self.window.graph.add_row();
        let w = NewWidget::new(Tile::new(style, tile_icon(&e.mark), &e.title, &e.text, tint(&e.color), self.look.clone()).current(self.current == Some(e.thing)));
        self.press(w.id(), Do::new(crate::view::Open(Some(e.thing))));
        w
    }

    /// A row of a list on its own: its widget, whether it runs the full width, and what it
    /// registered (its child views also count as this builder's).
    fn row(&mut self, row: &ListRow, style: Style) -> (NewWidget<dyn Widget>, bool, Built) {
        let outer = std::mem::take(&mut self.built);
        let (w, span) = self.list_row(row, style);
        let built = std::mem::replace(&mut self.built, outer);
        self.built.children.extend(built.children.iter().cloned());
        (w, span, built)
    }

    /// A row of a list: its widget, and whether it runs the full width.
    fn list_row(&mut self, row: &ListRow, style: Style) -> (NewWidget<dyn Widget>, bool) {
        let look = self.look.clone();
        match &row.item {
            Item::Entry(e) => (
                match style {
                    Style::Stream => self.stream_entry(e),
                    Style::Card => self.tile(TileStyle::Card, e).erased(),
                    Style::Row => self.tile(TileStyle::Row, e).erased(),
                },
                false,
            ),
            Item::Label(s) => (style::heading(&look, s, Text::Section), true),
            Item::View(_) => (self.child(&row.key).erased(), false),
            Item::New(d) => {
                let w = NewWidget::new(Tile::new(TileStyle::New, TileIcon::Icon(Icon::Plus), "New", "Note, event, person, tag", None, look));
                self.press(w.id(), d.clone());
                (w.erased(), false)
            }
        }
    }

    /// A list's more row (`more_of`): its widget, label, whether it goes above the rows, and what
    /// it registered.
    pub fn more(&mut self, l: &List) -> Option<(NewWidget<dyn Widget>, String, bool, Built)> {
        let ((label, before), open) = more_of(l).zip(l.shape.open.clone())?;
        let outer = std::mem::take(&mut self.built);
        let w = NewWidget::new(KChip::new(&label, None, ChipMark::Icon(Icon::List), self.look.clone()).flat(true));
        self.press(w.id(), open);
        let built = std::mem::replace(&mut self.built, outer);
        Some((w.erased(), label, before, built))
    }

    /// A windowed list.
    fn list(&mut self, l: &List) -> NewWidget<dyn Widget> {
        let look = self.look.clone();
        let listing = self.listing.take();
        let (min, gap, cols) = match l.shape.style {
            Style::Stream => (100.0, 8.0, 1),
            Style::Card => (158.0, 12.0, l.shape.cols),
            Style::Row if l.shape.cols == 1 => (100.0, 3.0, 1),
            Style::Row => (crate::widgets::ROW_MIN, 4.0, l.shape.cols),
        };
        let mut w = VirtualList::new(look, min, cols, gap, l.shape.follow_end);
        let mut keyed = Vec::new();
        for row in &l.rows {
            let (row_w, span, built) = self.row(row, l.shape.style);
            w = w.with_child(row_w, span);
            keyed.push((row.key.clone(), built));
        }
        let fixed = usize::from(matches!(l.rows.last(), Some(ListRow { item: Item::New(_), .. })));
        if l.shape.reorder.is_some() {
            w = w.reorderable(fixed);
        }
        w = w.anchored(l.anchor, l.first.unwrap_or(0), l.total, l.more_before, l.more_after);
        let mut kept = None;
        if let Some((m, label, before, built)) = self.more(l) {
            w = w.with_more(m, before);
            kept = Some((label, before, built));
        }
        let w = NewWidget::new(w);
        if let (Some(i), Some(slot)) = (listing, self.list_slot.clone()) {
            self.built.lists.insert(i, RowList { widget: w.id(), rows: keyed, more: kept });
            self.hook(w.id()).list = Some((l.id.clone(), slot, i));
        }
        if let Some(d) = &l.shape.reorder {
            self.hook(w.id()).reorder = Some(d.clone());
        }
        w.erased()
    }

    fn days(&mut self, days: &[crate::view::Day]) -> NewWidget<dyn Widget> {
        let look = self.look.clone();
        let mut g = TileGrid::new(look.clone(), 118.0).max_cols(7).gap(8.0);
        for d in days {
            let mut day = style::column(&look, 4.0);
            day = day.with_child(style::label(&look, &d.label, if d.today { Text::Body } else { Text::Muted }));
            if d.entries.is_empty() {
                day = day.with_child(style::label(&look, "Free", Text::Small));
            }
            for e in &d.entries {
                self.window.graph.add_row();
                let w = NewWidget::new(Tile::new(TileStyle::Row, TileIcon::Bar, &e.title, &e.text, tint(&e.color), look.clone()));
                self.press(w.id(), Do::new(crate::view::Open(Some(e.thing))));
                day = day.with_child(w);
            }
            if d.more > 0 {
                let w = NewWidget::new(KChip::new(&format!("+{} more", d.more), None, ChipMark::Icon(Icon::List), look.clone()).flat(true));
                self.press(w.id(), d.see_all.clone());
                day = day.with_child(w);
            }
            let kind = if d.today { PanelKind::Highlight } else { PanelKind::Inset };
            g = g.with_child(NewWidget::new(Panel::new(NewWidget::new(day), look.clone(), kind, (10.0, 8.0))));
        }
        NewWidget::new(g).erased()
    }

    /// One entry in a stream: who and when, what it answers, its text, its actions.
    fn stream_entry(&mut self, e: &Entry) -> NewWidget<dyn Widget> {
        self.window.graph.add_row();
        let look = self.look.clone();
        let mut col = style::column(&look, 4.0);
        let head = e.author.clone().unwrap_or_else(|| e.title.clone());
        col = col.with_child(style::prose(&look, &head, Text::Small));
        if let Some(q) = &e.quote {
            col = col.with_child(style::prose(&look, &format!("↩ {q}"), Text::Muted));
        }
        col = col.with_child(style::prose(&look, &e.text, Text::Body));
        if !e.actions.is_empty() {
            let row = Flex::row().with_flex_spacer(1.0).with_child(self.chips(&e.actions));
            col = col.with_child(NewWidget::new(row));
        }
        let kind = if e.raised { PanelKind::Highlight } else { PanelKind::Inset };
        NewWidget::new(Panel::new(NewWidget::new(col), look, kind, (10.0, 12.0))).erased()
    }

    fn form(&mut self, rows: &[FormRow], wide: bool) -> NewWidget<dyn Widget> {
        let look = self.look.clone();
        let mut col = style::column(&look, 8.0);
        for r in rows {
            let mut label = Flex::column().cross_axis_alignment(CrossAxisAlignment::Start).with_child(style::label(&look, &r.label, Text::Muted));
            if !r.sub.is_empty() {
                label = label.with_child(style::label(&look, &r.sub, Text::Small));
            }
            let indent = look.sp(16.0) * r.depth as f64;
            let label = NewWidget::new_with_props(label, Properties::new().with(Padding { left: indent, right: 0.0, top: 0.0, bottom: 0.0 }));
            let value: NewWidget<dyn Widget> = match &r.save {
                None => style::label(&look, &r.value, Text::Body).erased(),
                Some(d) => self.form_input(&r.value, &r.placeholder, d.clone()).erased(),
            };
            let row = Flex::row()
                .cross_axis_alignment(CrossAxisAlignment::Center)
                .with_gap(Length::px(look.sp(12.0)))
                .with_child(NewWidget::new(SizedBox::new(label).width(Length::px(if wide { 220.0 } else { 120.0 }))))
                .with_flex_child(value, 1.0);
            col = col.with_child(NewWidget::new(row));
        }
        NewWidget::new(col).erased()
    }

    /// A form field: the input in a field panel that reports losing focus.
    fn form_input(&mut self, value: &str, placeholder: &str, save: Do) -> NewWidget<Panel> {
        // raw values (dates, ids, numbers) as typed: no corrections
        let hints = TextInputHints { capitalize: Capitalize::None, suggest: false, enter: EnterKey::Done, ..Default::default() };
        let typed = self.acts.left.iter().position(|f| f.save == save).map(|i| self.acts.left.swap_remove(i).text);
        let text = typed.unwrap_or_else(|| value.to_string());
        let (input, id) = style::input(self.look, &text, placeholder, Text::Body, false, hints);
        let panel = NewWidget::new(Panel::new(input, self.look.clone(), PanelKind::Field, (5.0, 8.0)).report_blur(true));
        self.hook(id).form = Some(FormInput { save, saved: value.to_string(), text });
        self.hook(panel.id()).blur = Some(id);
        panel
    }

    #[allow(clippy::too_many_arguments)]
    fn editor(&mut self, thing: Tid, ak: &str, map: &Option<String>, placeholder: &str, role: TextRole, multiline: bool, lead: &Option<(Mark, Option<String>)>) -> NewWidget<dyn Widget> {
        let look = self.look.clone();
        let key = (self.path.to_string(), thing, ak.to_string(), map.clone());
        let shown = match self.window.sessions.show(self.data, &key) {
            Ok(s) => s,
            Err(e) => return self.unshown(&e.to_string()),
        };
        let role_t = match role {
            TextRole::Title => Text::Title,
            TextRole::Body => Text::Body,
            TextRole::Muted => Text::Muted,
        };
        let hints = TextInputHints { suggest: true, enter: EnterKey::Done, ..Default::default() };
        let (w, id): (NewWidget<TextInput>, _) = style::input(&look, &shown, placeholder, role_t, multiline, hints);
        self.hook(id).editor = Some(key);
        if self.built.typing.is_none() && self.window.graph.peek(TYPE_IN).is_some_and(|(t, a)| t == thing && a.as_str() == ak) {
            self.built.typing = Some(id);
        }
        if let Some((m, c)) = lead {
            // an avatar beside the title
            let avatar = NewWidget::new(Tile::new(TileStyle::Row, tile_icon(m), "", "", tint(c), look.clone()));
            let row = Flex::row().with_gap(Length::px(look.sp(4.0))).with_child(NewWidget::new(SizedBox::new(avatar).width(Length::px(46.0)))).with_flex_child(w, 1.0);
            return NewWidget::new(row).erased();
        }
        if role_t == Text::Title { style::marked(&look, w, Text::Title, false) } else { w.erased() }
    }

    fn composer(&mut self, c: &Composer) -> NewWidget<dyn Widget> {
        let look = self.look.clone();
        let mut col = style::column(&look, 8.0);
        let last = c.fields.len().saturating_sub(1);
        for (i, f) in c.fields.iter().enumerate() {
            let key = (self.path.to_string(), f.thing, f.ak.clone(), Some(f.key.clone()));
            let text = match self.window.sessions.show(self.data, &key) {
                Ok(s) => s,
                Err(e) => {
                    col = col.with_child(self.unshown(&e.to_string()));
                    continue;
                }
            };
            let enter = if i == last { EnterKey::Send } else { EnterKey::Next };
            let hints = TextInputHints { suggest: true, enter, ..Default::default() };
            let (input, id) = style::input(&look, &text, &f.placeholder, Text::Body, false, hints);
            let panel = NewWidget::new(Panel::new(input, look.clone(), PanelKind::Field, (8.0, 12.0)));
            self.hook(id).editor = Some(key);
            if i == last {
                self.hook(id).enter = Some(c.send.clone());
                let send = NewWidget::new(KChip::new("Send", None, ChipMark::Icon(Icon::Plus), look.clone()));
                self.press(send.id(), c.send.clone());
                let row = Flex::row().with_gap(Length::px(look.sp(8.0))).with_flex_child(panel, 1.0).with_child(send);
                col = col.with_child(NewWidget::new(row));
            } else {
                col = col.with_child(panel);
            }
        }
        NewWidget::new(col).erased()
    }

    fn pick(&mut self, cols: usize, options: &[Pick]) -> NewWidget<dyn Widget> {
        let look = self.look.clone();
        // 0 columns: as many as fit
        let mut g = TileGrid::new(look.clone(), 120.0).gap(4.0).max_cols(cols);
        for o in options {
            let w = NewWidget::new(Tile::new(TileStyle::Row, tile_icon(&o.mark), &o.label, "", tint(&o.tint), look.clone()).current(o.current));
            self.press(w.id(), o.press.clone());
            g = g.with_child(w);
        }
        NewWidget::new(g).erased()
    }
}
