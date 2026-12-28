# Text input and selection gaps in kit
> Summary: Platform text features kit lacks: a caret inside a grapheme cluster, surrounding text and hints for desktop input methods, other apps' actions in Android's selection menu, selecting read-only text.
> Priority: low
> Tags: app, android

- **A caret inside a grapheme cluster moves to its start** (by review), as Parley's cursor knows clusters only, and `ime::Sync` may not tell the keyboard. Keyboards for Indic scripts would meet it. Fix: a selection kept at any character, or the keyboard told whenever the selection is not the one it asked for.
- **Desktop input methods get no surrounding text, no delete around the cursor and no hints**: winit 0.30 carries only preedit and commit. The model is ready (notes/app.md, Text input). Missing: a winit that forwards the three calls on Wayland, and a desktop shell part that uses them.
- **Android's selection menu lacks other apps' text actions** (Translate): query the activities for `ACTION_PROCESS_TEXT` when the menu opens, with a `<queries>` entry in the manifest, and replace the selection by the result only if field, text and selection are unchanged.
- **Read-only text cannot be selected or copied** (chat messages): Masonry shows a selection only where there is focus.

Not checked since 1442dc82b6.
