# App: small faults
> Summary: Faults and gaps of the app that stand alone: one-line chat messages, a field's edge that takes the focus away, leftovers of the one-scroller page, no screen reader support.
> Priority: low
> Tags: app, kit

By how much a user meets them:
- **A chat message is one line**: Shift+Enter sends too. Needs a newline key and a box that grows (`Block::Composer`, rendered in libs/kit/src/render/blocks.rs), and a log that shows the line breaks a post already carries.
- **A click on a field's edge** (the padding of the `Panel` around its `TextInput`) takes the focus from the field and gives it to none: what is typed next is lost. The press should reach the input.
- **No screen reader support**: the `accessibility` feature is off to keep the build small. Turn it on for the first release, test it with Orca, and handle the advisories of its zbus crates in `cargo deny` then. Android has no adapter either way.
- **The page** (libs/kit/src/widgets/page.rs): each scroll lays the loaded rows out twice; the status line sits outside the page, so below some 50 px nothing shows; the list's bar can be grabbed only where it overlaps the list; no test that a field taking focus scrolls into view.
