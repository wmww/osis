# The first-party app
> Summary: The first-party app (app/) and its toolkit (libs/kit/); read before changing either. The app is divided by view, never by feature: the terms, the model, code shape, state in osis, platforms and input, scrolling, patches, how to run and test it.

## Direction
- Built around data, not functionality. A view shows whatever things it can usefully place.
- Its own look, fresh and timeless: bright colours, flattish, few borders, almost no motion. Themes: notes/theming.md.
- Light and responsive on every device. No webview. Linux desktop first, then Android (experimental, notes/android.md), iOS and the web.
- One design for all sizes: the layout follows the space it is given. Platform, kind of input and window size are independent of each other. Code keys each behaviour on what it is about, never on the OS.
- The easiest way to build something is also the fast one (notes/fast.md).
- The app is osis's first demanding client. Friction here is a finding about osis: file an issue on the component, never route around it. Core is not edited from app work.

## The rule: the app is divided by view, never by feature
There is no notes, calendar or chat area, in the app or in its source. osis data is a graph of things carrying any mix of aspects. An app shaped around one kind of data soon meets that data nested, repeated or mixed with others, and answers by growing a second copy of everything. So views are specific and things have no kind: a view says which aspects it is good for, and any thing with those aspects can be seen through it, whatever else it carries.

The property aimed at: **once two pieces of functionality each work, they work together, without anyone having thought of the pair.** Something that needs code naming both is a defect in the structure.

Check every change against these:
- **Could this be a thing?** What a user might arrange, name, tag, share or find is a thing shown by the ordinary machinery: settings, a person's own name, saved views.
- **No kind.** `if chat`, `match kind` or "things of type X" is the smell. A view's fit is computed from the aspects present, and several may fit. No screen, tab or section exists for one kind of data.
- **Name the general concept.** Say what a new widget is without the data: "a list ordered by time", never "the message list". If nothing general is left, the design is not finished.
- **Facets do not know each other.** Only the registry lists them. One needing another's data is a missing method of the facet contract.
- **Any mix works.** A view shows what it can place and leaves out the rest without error: unknown aspects, a thing appearing twice, a cycle, things unreadable or deleted.

## Terms
Used exactly, in code and notes.
- **Facet**: what the app knows about one family of aspects, by one contract: whether it applies, its part of the summary (name, descriptor, icon, colour), its section of the page, its entries, its search text, what it offers to add or create. It draws nothing on its own terms.
- **View**: a node of the view tree: a view type (code), a subject and a config. Its output is `Block`s, some of them child views. A **view spec** is the data naming one.
- **Config**: a view type's display properties. Unknown ones are ignored, so a stored config survives other versions.
- **View tree**: the window's nested views. A node's identity is its path, so one thing may be on screen twice, each with its own state.
- **Content view**: presents one thing's content (note, event, person, stream, collection). It knows nothing of how it was reached.
- **Opener**: the view any opened thing gets. It picks the content view accounting for the most of what the thing carries (ties by registry order), shows tabs if several fit, and holds what belongs to the thing (bar, context menu, Add, places, who can see it, undo). The viewer's own choice is remembered on home, so it works on things they cannot write.
- **Raw view**: shows and edits every aspect from its schema type. Reached from the context menu, or used where nothing else fits; never a tab.
- **Collection view**: the content view of many things. A **tile** is the small view of a thing, from its summary; an **element spec** says what a collection uses for each element, by default a tile. One level deep: an embedded collection shows tiles, as what embeds what is data and may go in a circle.
- **Entry**: one item a view shows. A thing is one by default. A facet may expand it into several that are not things (the occurrences of a repeating event, a chat's messages).
- **Block**: the closed, toolkit-free vocabulary a view outputs.

## Model
- **Collection config**: source, narrowing, order, arrangement and element spec as data: `ui:collection.0` on any thing. Calendar, People, Tags and Recent are four seeded values of it and nothing else. A viewer's own arrangement beats the stored one.
  - **Source**: what a thing holds (`holds.0`), everything held, or the favorites, narrowed by aspects and ordered.
  - **Arrangement**: cards, rows, outline (nested by what each thing holds), days, stream (by time). Days and stream expand things into entries, so a week of a tag merges everything the tag holds.
- **Everything held** (`things()`): what home reaches by strong references in `holds.0`, at any depth, without things carrying only system aspects. A thing another app made shows once something here holds it.
- **Create** makes an empty thing plus what the chosen facet offers. **Add** offers the same list on any thing, so a note gains a time the way an event was made.
- Tagging never shares (notes/tags.md). Asking before placing something into a shared tag is unbuilt.

## Code shape
- `libs/kit/src/view/`: the toolkit-free core: `Block`, `Cx`, `Act`, the dependency graph, the tree, sources, arrangements, paging, search, text sessions.
- `libs/kit/src/views/`: view types, the opener, the shell. `facets/`: those of core aspects. `store.rs`: `Data`, the account's own state and the writes over it.
- `libs/kit/src/render/` and `widgets/`: the only code touching the toolkit.
- `app/src/`: the registry, and the facets and views of the app's own schemas.

A new family of aspects is one facet file and a registry line. It then shows on tiles, in search, in every arrangement and in the raw view. A designed interface for it is one more content view.

**Reading and writing are split by type.** A render gets `Cx`, whose database handle can only read: a write or a clock read does not compile there. An action gets `Act`, whose reads listen to nothing. The graph and memos: notes/fast.md, Kit.

**What fails says so in its place** (`Block::Unshown`): a part of a view, a view, a tile's second line. A thing that waits for a side to be chosen or is too large to read is listed with the others, and its page keeps its bar. So nothing else on the screen goes with it, and no list fails for one of its things.

**Typing outlives the widget it is in.** A change elsewhere may make a field anew. The shell gives the new one the focus and the caret, and a form field its text, by what the field writes (`render::Typing`). A form field that leaves the screen saves what was typed, as leaving it does.

`Block` and the arrangements are closed: a new one states its general concept first. Facets, actions and per-section state are open, with no central enum.

**Text sessions** (`text_session.rs`; notes/listeners.md, Text sessions): one per editor, following its field. An action commits pending typing first where that must land before it (Send, Undo, Delete).

**Schemas**: `schema/ui.osis` is kit's data model and `schema/app.osis` the app's own. A design change starts there. What a small app built on kit alone would need is `ui:`.

## State in osis
Any state a user could miss lives in osis, so it syncs, survives a restart and reacts as content does. There is no second path for UI state.
- **Window**: a thing per window, minted as the person, held by home's `ui:windows.0` and so not among everything held. **Node state** is typed aspects on it, each a map from node path to value. A path uses view types and child keys, never an index.
- **Where state goes**: on home, what a person decided (the view chosen for a thing, an arrangement, favorites, theme). On the thing, what is meant for its other readers. On the window, durable: where the window is and what is half done; ephemeral: an open menu or picker. Not in osis: what is too hot to be data (caret, focus, drag, animation, a list's loaded rows).
- **Home** is the account's home (notes/accounts.md, The arrangement), and `Reader::me` its actor: who the person is. What the app makes is minted with `me` and held by home's `holds.0` in the same commit.
- **Delete** removes every reference to the thing in a `holds.0` this node may write. A thing with none left is released, with no undo.
- **Seeding**: the app seeds home only where the account was made here. Two nodes may still seed before they sync, so `things()` and `favorites()` show equal seeds once.

## kit and app
`osis-kit` is for any small first-party app. It does not wrap the osis API or Masonry: it re-exports Masonry at one pinned version. Both crates build only when named (notes/build.md).

### Layers
A change of toolkit rewrites `render/` and `widgets/` only. All behaviour sits above them.

### Toolkit
Masonry without Xilem: a retained widget tree made to sit under other frontends. Xilem owns app state and diffs it, which osis already does. Costs: breaking releases, thin docs, few stock widgets. So the version is pinned and the driver stays small.

Rejected: **Slint** (a separate language for UI, plain-text editing only); **Makepad** (thin docs, no accessibility); **egui** (its look is hard to escape, mobile text input is weak); **iced**, **GPUI** (desktop only); **Dioxus native** (mobile is a webview); **Compose Multiplatform** (a JVM). Flutter and webviews are out.

## Platforms and input
A platform shell supplies only what really differs by platform, through the `platform::Platform` trait. Common code decides everything else. A `cfg(target_os)` outside a shell is the smell. winit serves the desktops. Android is a View of our own, since its keyboard works only through a View's input connection; expect the same on iOS.
- **Gestures**: `input::Input` is the one recognizer. A mouse passes straight through. A touch is held back until it is clear what it is, and then reaches widgets as a click, a scroll or a secondary press, so a widget needs no touch code. A widget acting on a press takes the primary button only.
- **Soft keyboard**: focus says where keys go and never shows the keyboard by itself. A tap on a text field asks for it, and so does an action that set `TYPE_IN` (the field to type in next). Wayland's on-screen keyboard still follows focus, a limit of winit.
- **Clipboard**: ask `has_clipboard_text` before offering Paste: Android shows a notice on every real read.

## Text input
One model on every platform, patched into masonry_core (`core::text_input`). The focused field's whole text, selection and composing region are readable, and an input method changes them only by an edit: replace a byte range, then set the selection. A shell turns its protocol into edits against the text as it is now, on the UI thread. Only an input method's edits set the composing region.
- winit sends no surrounding text and no hints (issues/text-input-gaps.md).
- Rich editing is unbuilt and has to be ours, as Parley has only a plain editor. First would come an editor showing styled source, not WYSIWYG.

## Startup
Every shell starts through `render::Start` and hosts the `Started` it returns: the UI, or a screen saying why the store did not open. Only where the store itself cannot be read does that screen offer to start fresh, which moves the old store aside and never deletes it. Close with `Started::close`: after a plain drop the store may stay open for a moment.

## Scrolling
**One scroller per page** (`widgets::Page`). Two are never nested on one axis. A page with a list is that list: what stands above and below are its first and last parts, and the list holds the one position, so a fling crosses from head to rows to foot. Any further list is laid out whole with one window of rows and a "more" row.

Rejected: a page and a list each holding a position and handing over (the two drift apart); the page as the only scroller over windowed lists (a list's place is known only after its parent is laid out).

The side rail shows exactly when it and a page both fit in the window (`render::rail_needs`). No size or device class exists.

## Patches
`libs/kit/patches/` holds patched masonry, masonry_core and masonry_winit, with a `.diff` per topic. Each diff is against the crates.io source with the earlier ones applied, in git log order. Upgrading Masonry means vendoring again and reapplying them. Accessibility on desktop is behind the `accessibility` feature, off by default (issues/app-small-faults.md).

## Running it
`cargo run -p osis-app -- DIR --demo --theme glass`. DIR is the store, made on first run. `--demo` adds demo data once; `--dial ADDR` dials a node while the app runs and is not stored. A store from an older build does not open: start fresh, or on Android `adb shell pm clear net.osis.app`.

Two nodes of one account, with no LAN between them: a third node holds all of it, as no node relays (notes/networking.md, First contact). `osis -s R init`, `osis -s R serve --listen quic://127.0.0.1:47833`, then for each of A and B `osis -s R pair offer` and `osis -s A --dial ADDR pair join '<line>'` (the offer reads the line the join prints), and the app with `--dial ADDR`. The app has no switch for being offline: a build whose `store::open` gives no `Net` is.

To join something shared, paste the `osis://link/...` line into search and press Enter.

## Tests
- `app/tests/it` and `libs/kit/tests/it`. Most read a page as the view tree, with no toolkit. `osis_kit::testing::check_views` holds every registered view to its costs (notes/fast.md, Holding it there).
- App tests never depend on the time now or the system's zone. Check the window itself with the gui-testing skill.

Traps:
- In a headless access tree, send `EnableAccessTree` before each redraw: later ones carry only changed nodes. `find_widget_under_pointer` ignores clips.
- A widget laid out from cache is silent. One reporting to an ancestor during layout needs `request_layout_of`; `request_layout` there loops without an error, and tests only get slower.
- `post_paint` runs before the children's `paint`: pass child state at layout.
- A `SizedBox` taller than the window, in a `Flex` inside a `Portal`, is laid out only window-tall. Build long test pages from many short boxes.
- `TextInput` overrides its text area's caret and selection colours: set them on the `TextInput`. `reset_text` drops the selection; kit restores it.
