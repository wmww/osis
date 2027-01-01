# App: small faults
> Summary: Faults and gaps of the app that stand alone: one-line chat messages, no pictures, no word on syncing, leftovers of the one-scroller page, no screen reader support.
> Priority: low
> Tags: app, kit

By how much a user meets them:
- **A chat message is one line**: Shift+Enter sends too. Needs a newline key and a box that grows (`Block::Composer`, rendered in libs/kit/src/render/blocks.rs), and a log that shows the line breaks a post already carries.
- **No pictures**: a chat's message is text alone (`schema/chat.osis`), no view shows a blob, and a picture pasted is ignored without a word. Needs the schema first.
- **Nothing says whether this device is connected** or what has not reached the others: a window offline looks as one that syncs (`Reads::status` tells).
- **A title typed on two devices at once keeps one of the two**: `name.0` is a string, replaced whole, and the other's Undo says "Can't undo". A body merges.
- **The notice at the foot stays** until the next one, long after what it tells of.
- **No screen reader support**: the `accessibility` feature is off to keep the build small. Turn it on for the first release, test it with Orca, and handle the advisories of its zbus crates in `cargo deny` then. Android has no adapter either way.
- **The page** (libs/kit/src/widgets/page.rs): each scroll lays the loaded rows out twice; the status line sits outside the page, so below some 50 px nothing shows; the list's bar can be grabbed only where it overlaps the list; no test that a field taking focus scrolls into view.
