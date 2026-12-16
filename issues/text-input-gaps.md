# Text input and selection gaps in kit
> Summary: Platform text features kit lacks: a caret inside a grapheme cluster, surrounding text and hints for desktop input methods, other apps' actions in Android's selection menu, selecting read-only text.
> Priority: low
> Tags: app, android

- **A caret inside a grapheme cluster moves to its start** (by review, not seen on a device). `TextArea` sets an edit's selection through Parley, whose cursor knows clusters only. Typing a mark before existing text then goes on in the wrong place, and `ime::Sync` may not tell the keyboard. Keyboards for Indic scripts would meet it. Fix: a selection kept at any character, or the keyboard told whenever the selection is not the one it asked for.
- **Desktop input methods get no surrounding text, no delete around the cursor and no hints**: winit 0.30 carries only preedit and commit. So prediction is weak and every field gets the default layout. The model is ready (notes/app.md, Text input). Missing: a winit that forwards the three calls on Wayland, and a desktop shell part that uses them. No desktop on-screen keyboard was ever tried.
- **Android's selection menu lacks other apps' text actions** (Translate): only TextView adds them. Query the activities for `ACTION_PROCESS_TEXT` when the menu opens (with a `<queries>` entry in the manifest), and replace the selection by the result only if field, text and selection are still the same.
- **Read-only text cannot be selected or copied** (chat messages): Masonry shows a selection only where there is focus. It needs a selection that does not take the keyboard from a field, and `Input` finding the text under a long press.

Not checked since 1442dc82b6.
