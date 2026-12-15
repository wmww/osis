# The first-party app
> Summary: The first-party app (app/) and its toolkit (libs/kit/); read before changing either. The app is divided by view, never by feature: the terms, the model, code shape, state in osis, platforms and input, scrolling, patches, how to run and test it.

## Direction
- Built around data, not functionality: no tab for notes and another for calendar. A view shows whatever things it can usefully place.
- Its own look, fresh and timeless: bright colours, flattish, few borders, almost no motion. Themes: notes/theming.md.
- Light and responsive on every device. No webview. Linux desktop first, then Android (experimental, notes/android.md), iOS and the web.
- One design for all sizes. The layout follows the space it is given, and more room adds columns. Platform, kind of input and window size are independent of each other: touch does not mean Android, and Android does not mean a small window. Code keys each behaviour on what it is about, never on the OS.
- The easiest way to build something is also the fast one (notes/fast.md).
- `app/mockup/` (plain HTML, no osis) is a test bed for look and theme, not a design to copy.
- The app is osis's first demanding client. Friction here is a finding about osis: file an issue on the component, never route around it. Core is not edited from app work.

## The rule: the app is divided by view, never by feature
There is no notes, calendar or chat area, in the app or in its source. osis data is a graph of things carrying any mix of aspects. An app shaped around one kind of data soon meets that data nested, repeated or mixed with others, and answers by growing a second copy of everything.

Good interfaces are specific, and things are not. So views are specific and things have no kind: a view says which aspects it is good for, and any thing with those aspects can be seen through it, whatever else it carries.

The property aimed at: **once two pieces of functionality each work, they work together, without anyone having thought of the pair.** Something that needs code naming both is a defect in the structure.

Check every change against these:
- **Could this be a thing?** What a user might arrange, name, tag, share or find is a thing shown by the ordinary machinery: settings, a person's own name, saved views.
- **No kind.** `if chat`, `match kind` or "things of type X" is the smell. A view's fit is computed from the aspects present, and several may fit.
- **No destination.** No screen, tab or section exists for one kind of data.
- **Name the general concept.** Say what a new widget is without the data: "a list ordered by time", never "the message list". If nothing general is left, the design is not finished.
- **Facets do not know each other.** Only the registry lists them. One needing another's data is a missing method of the facet contract.
- **Any mix works.** A view shows what it can place and leaves out the rest without error: unknown aspects, a thing appearing twice, a cycle, things unreadable or deleted.

## Terms
Used exactly, in code and notes.
- **Facet**: what the app knows about one family of aspects. It supplies parts and draws nothing on its own terms.
- **View**: a node of the view tree: a view type (code), a subject and a config. Its output is `Block`s, some of them child views.
- **View spec**: the data naming a view: type, subject, config.
- **Config**: a view type's display properties. Unknown ones are ignored, so a stored config survives other versions.
- **View tree**: the window's nested views. A node's identity is its path, so one thing may be on screen twice, each with its own state.
- **Content view**: presents one thing's content (note, event, person, stream, collection). It knows nothing of how it was reached.
- **Opener**: the view any opened thing gets. It picks a content view, shows tabs if several fit, and holds what belongs to the thing (bar, context menu, Add, places, who can see it, undo).
- **Raw view**: shows and edits every aspect from its schema type.
- **Collection view**: the content view of many things.
- **Element spec**: the view type and config a collection uses for each element. The default is a tile.
- **Tile**: the small view of a thing, from its summary.
- **Block**: the closed, toolkit-free vocabulary a view outputs.

## Model
- **Facet**: one contract for every family of aspects: whether it applies, its part of the summary (name, descriptor, icon, colour), its section of the page, its entries, its search text, what it offers to add or create.
- **Opening a thing** goes through the opener. The content view accounting for the most of what the thing carries wins, and ties go by registry order. The viewer's own choice is remembered on home, so it works on things they cannot write. The raw view is reached from the context menu, or is used where nothing else fits; it is never a tab.
- **Embedding**: a parent names a content view and config, and that view is shown with no tabs or bar.
- **Entry**: one item a view shows. A thing is one entry by default. A facet may expand it into several that are not things (the occurrences of a repeating event, a chat's messages).
- **Source**: what a collection looks at: what a thing holds (`holds.0`), everything held, or the favorites, narrowed by aspects and ordered.
- **Arrangement**: how entries are placed: cards, rows, outline (nested by what each thing holds), days, stream (by time). Days and stream expand things into entries, so a week of a tag merges everything the tag holds.
- **Collection config**: source, narrowing, order, arrangement and element spec as data: `ui:collection.0` on any thing. Calendar, People, Tags and Recent are four seeded values of it and nothing else. A viewer's own arrangement beats the stored one.
- **Everything held** (`things()`): what home reaches by strong references in `holds.0`, at any depth, without things carrying only system aspects (a link's thing). A thing another app made shows once something here holds it.
- **Create** makes an empty thing plus what the chosen facet offers. **Add** offers the same list on any thing, so a note gains a time the way an event was made.
- Tagging never shares (notes/tags.md). Asking before placing something into a shared tag is unbuilt.

## Code shape
- `libs/kit/src/view/`: the toolkit-free core: `Block`, `Cx`, `Act`, the dependency graph, the tree, sources, arrangements, paging, search, text sessions.
- `libs/kit/src/views/`: view types, the opener, the shell. `facets/`: those of core aspects. `store.rs`: `Data`, the account's own state and the writes over it.
- `libs/kit/src/render/` and `widgets/`: the only code touching the toolkit.
- `app/src/`: the registry, and the facets and views of the app's own schemas.

A new family of aspects is one facet file and a registry line. It then shows on tiles, in search, in every arrangement and in the raw view. Needing an edit elsewhere breaks the rule. A designed interface for it is one more content view.

**Reading and writing are split by type.** A render gets `Cx`, whose database handle can only read: a write or a clock read does not compile there. An action gets `Act`, whose reads are untracked.

**The graph** has one kind of node: a key, a value, what it read, a dirty flag. A view's render, a `cx.memo(key, f)` and a local cell (search text, the minute) are all nodes. An equal result stops there. `f` cannot capture, so a memo depends only on its key and its reads. What many nodes read goes through a shared memo, so each address has one listener.

**Closed and open sets.** `Block` and the arrangements are closed: a new one states its general concept first. Facets, actions and per-section state are open, with no central enum.

**Text sessions**: one per editor, following its field, so typing committed in one editor shows in all. An action commits pending typing first where that must land before it (Send, Undo, Delete).

## Schemas
`schema/ui.osis` is kit's data model and `schema/app.osis` the app's own. Every stored concept is declared there, documented for someone who has not read the code. A design change starts there. The line between them: what a small app built on kit alone would need is `ui:`.

## State in osis
Any state a user could miss lives in osis, so it syncs, survives a restart and reacts as content does. There is no second path for UI state.
- **Window**: a thing per window, minted with admin home, held by home's `ui:windows.0` and so not among everything held.
- **Node state**: typed aspects on the window, each a map from node path to value. A path uses view types and child keys, never an index.
- **Where state goes**:
  - On home: what a person decided (the view chosen for a thing, an arrangement, favorites, theme).
  - On the thing: what is meant for its other readers.
  - On the window, durable: where the window is and what is half done (the open thing, a week, a draft).
  - On the window, ephemeral: an open menu or picker.
  - Not in osis: what is too hot to be data (caret, focus, drag, animation, a list's loaded rows).
- **Home** is the account's thing (notes/tags.md). What the app makes is minted with admin home and held by home's `holds.0` in the same commit, so it reaches every node of the account.
- **Delete** removes every reference to the thing in a `holds.0` this node may write. A thing with none left is released, with no undo.
- **Seeding**: the app seeds home only where the account was made here, so a node just paired gets the account's seeds by sync. Two nodes may still seed before they sync, so `things()` and `favorites()` show equal seeds once.

## kit and app
`osis-kit` is for any small first-party app. It does not wrap the osis API or Masonry: it re-exports Masonry at one pinned version, and apps use its types directly. Both crates build only when named (notes/build.md).

### Layers
A change of toolkit rewrites `render/` and `widgets/` only. All behaviour sits above them.

### Toolkit
Masonry without Xilem. Masonry is a retained widget tree made to sit under other frontends. Xilem owns app state and diffs it, which osis already does. Costs: breaking releases, thin docs, few stock widgets. So the version is pinned and the driver stays small.

Rejected:
- **Slint**: the most mature on all targets, but a separate language for UI, plain-text editing only and less control.
- **Makepad**: thin docs, no accessibility, needs a GPU.
- **egui**: its look is hard to escape and mobile text input is weak.
- **iced**, **GPUI**: desktop only. **Dioxus native**: mobile is a webview. **Compose Multiplatform**: a JVM.
- Flutter and webviews are out.

## Platforms and input
A platform shell supplies only what really differs by platform, through the `platform::Platform` trait: raw input, gesture thresholds, clipboard, soft keyboard, a native selection menu if there is one, insets, Back, scale, dark mode. Common code decides everything else. A `cfg(target_os)` outside a shell is the smell.

- **Gestures**: `input::Input` is the one recognizer. A mouse passes straight through. A touch is held back until it is clear what it is, and then reaches widgets as a click, a scroll or a secondary press (a long press), so a widget needs no touch code. A widget acting on a press takes the primary button only.
- **Selection menu**: what it holds, and where, is common code. The shell shows its platform's own menu, else kit draws one.
- **Soft keyboard**: focus says where keys go and never shows the keyboard by itself: home's search has focus at start so that a hardware keyboard types into it. A tap on a text field asks for the keyboard, and so does an action that set `TYPE_IN` (the field to type in next, such as a new thing's title). Wayland's on-screen keyboard still follows focus, a limit of winit.
- **Clipboard**: the widget asks and the shell answers. Ask `has_clipboard_text` before offering Paste: Android shows a notice on every real read.

winit serves the desktops. Android is a View of our own, since its keyboard works only through a View's input connection. Expect the same on iOS: winit's support there is thin.

## Text input
One model on every platform, patched into masonry_core (`core::text_input`). The focused field's whole text, selection and composing region are readable, and an input method changes them only by an edit: replace a byte range, then set the selection. A shell turns its protocol into edits against the text as it is now, on the UI thread.
- Only an input method's edits set the composing region. Anything else ends it and keeps the text.
- kit's `ime` holds Android's rules (UTF-16 offsets) and what a keyboard keeping its own picture of the text must be told.
- winit sends no surrounding text and no hints (issues/text-input-gaps.md).
- Rich editing is unbuilt and has to be ours, as Parley has only a plain editor. First would come an editor showing styled source, not WYSIWYG.

## Startup
Every shell starts through `render::Start` and hosts the `Started` it returns: the UI, or a screen saying why the store did not open. Only where the store itself cannot be read does that screen offer to start fresh, which moves the old store aside and never deletes it. Close with `Started::close`: after a plain drop the store stays locked until the node's runtime is down.

## Scrolling
**One scroller per page** (`widgets::Page`). Two are never nested on one axis.
- A page with a list is that list: what stands above and below are its first and last parts, and the list holds the one position. Every input moves that position, so a fling crosses from head to rows to foot.
- The page's list is the first one laid out in it. Any other is laid out whole with one window of rows and a "more" row, so its cost is bounded.
- Rejected: a page and a list each holding a position and handing over (the two drift apart); a least page height (two nested scrollers); the page as the only scroller over windowed lists (a list's place is known only after its parent is laid out, and Masonry cannot lay it out again when only the page moved).

The side rail shows exactly when it and a page both fit in the window (`render::rail_needs`). No size or device class exists.

## Patches
`libs/kit/patches/` holds patched masonry, masonry_core and masonry_winit, with a `.diff` per topic. Each diff is against the crates.io source with the earlier ones applied, in git log order. Upgrading Masonry means vendoring again and reapplying them. Accessibility on desktop is behind the `accessibility` feature, off by default (issues/app-accessibility-off.md).

## Running it
`cargo run -p osis-app -- DIR --demo --theme glass`. DIR is the store, made on first run. `--demo` adds demo data once; `--dial ADDR` dials a node while the app runs and is not stored.

Two nodes of one account, through a third node:
1. `osis -s R init`, then `osis -s R serve --listen quic://127.0.0.1:47833`. Its first line is its address, with its key after `#`: quote it in a shell.
2. `cargo run -p osis-app -- A --dial '<address>' --demo`, then close the window: an open store is locked.
3. `osis -s A pair offer` prints a line; `osis -s B pair join '<line>'` in another terminal prints one to paste back.
4. Open the app on A and on B.

To join something shared, start with `--dial` to a node that has it, paste the `osis://link/...` line into search and press Enter.

## Tests
- `app/tests/it` and `libs/kit/tests/it`. Most read a page as the view tree, with no toolkit.
- `osis_kit::testing::check_views` holds every registered view to its costs: no address read twice by one node, a write runs exactly the nodes that read it, and the screen equals a fresh render.
- App tests never depend on the time now or the system's zone.
- What a thing is shared with is tested by copying commits through `osis::internals`, which app code never uses.
- Check the window itself with the gui-testing skill.

Traps:
- In a headless access tree, send `EnableAccessTree` before each redraw: later ones carry only changed nodes. `find_widget_under_pointer` ignores clips.
- A widget laid out from cache is silent. One reporting to an ancestor during layout needs `request_layout_of`; `request_layout` there loops without an error, and tests only get slower.
- `post_paint` runs before the children's `paint`: pass child state at layout.
- A `SizedBox` taller than the window, in a `Flex` inside a `Portal`, is laid out only window-tall. Build long test pages from many short boxes.
- `TextInput` overrides its text area's caret and selection colours: set them on the `TextInput`.
- `reset_text` drops the selection; kit restores it.
- Check a behaviour test with the behaviour turned off.
- A store from an older build does not open: start fresh, or on Android `adb shell pm clear net.osis.app`.
