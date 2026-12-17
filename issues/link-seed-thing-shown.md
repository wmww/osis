# A link's seed thing shows in the app as an untitled thing
> Summary: The thing keeping a link's seed carries `link:seed.0`, which is not a core key by its form, so kit counts it as the user's: every sharer sees an "Untitled" thing in Recent and search, opens to raw fields, and can edit the seed.
> Priority: normal
> Tags: app, kit, spec, engine

Seen by hand: Alice made a link from the CLI; her app's Recent listed "Untitled", whose raw view showed `link:seed.0 {0: K, 1: 32 bytes, 2: target, 3: false}` with a field to edit.

Cause checked: spec/links.md puts the seed in `link:seed.0` (core/engine/src/flows/links.rs `LINK_SEED`), a namespaced key, while a core key is one name segment (`Ak::core`, spec/data-model.md §2). kit's `store::system` hides only core keys, so the seed thing counts as content and is "held" from home's `holds.0`.

Direction: make the seed a core key (one segment, declared in the core schema), so every layer that tells system data from the user's by `Ak::core` is right with no list of exceptions. Special-casing `link:` in kit would be the wrong fix.
