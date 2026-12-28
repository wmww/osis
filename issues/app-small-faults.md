# App: small faults
> Summary: Faults and gaps of the app that stand alone: overlapping search tiles, long words, one-line chat messages, the first tab of home, leftovers of the one-scroller page, a view rendered twice, no screen reader support.
> Priority: low
> Tags: app, kit

None checked again lately. By how much a user meets them:
- **Search result tiles overlap**: searching "Planning" in the demo drew two tiles on top of each other, and a held chat was not listed. Seen once in a screenshot, untraced.
- **A chat message is one line**: Shift+Enter sends too. Needs a newline key and a box that grows (`Block::Composer`, rendered in libs/kit/src/render/blocks.rs), and a log that shows the line breaks a post already carries.
- **A long word** (a pasted link) is drawn past the edge of the search field and over the page.
- **Home opens at its Look tab** once a theme and a mode are set: the opener picks the view accounting for the most of what a thing carries. What a person set about the app itself should not count.
- **No screen reader support**: the `accessibility` feature is off to keep the build small. Turn it on for the first release, test it with Orca, and handle the advisories of its zbus crates in `cargo deny` then. Android has no adapter either way.
- **The page** (libs/kit/src/widgets/page.rs): each scroll lays the loaded rows out twice; the status line sits outside the page, so below some 50 px nothing shows; the list's bar can be grabbed only where it overlaps the list; no test that a field taking focus scrolls into view.
- **The opener renders its content view twice** (libs/kit/src/views/opener.rs), once to learn `has_foot`. Learn it from the one render.
