# Theming
> Summary: The app's theming: a theme is a fixed set of parameters every platform implements once; no CSS, no per-theme code. The design rules, and what each parameter is for. A first draft.

## Goals
- **Diverse**: the knobs reach designs as different as the six defaults (Clarity, Glass, Project, Memphis, Slate, Velocity), and users can make equally distinct themes of their own.
- **Implementable everywhere**: every value of every parameter is implemented once per platform, with plain 2D primitives (fills, gradients, rounded rects, skews, shadows, masks, an optional backdrop blur), and does not depend on how a particular widget is built.
- **Hard to get wrong, not impossible**: no arbitrary CSS, which ties themes to one implementation's structure and breaks layouts easily.
- One theme gives both light and dark; mode is a user setting outside the theme, as are other user settings.
- Themes are data: stored in osis as a thing (sync, sharing) once built.

## Design rules
- **A contextual colour from the content**: the open thing's colour (else the first among what it holds or links, else a soft grey); inside a sub-view that stands for a thing with a colour of its own, that thing's. A theme has no main colour of its own; each theme colour's `dynamic` says how much of the contextual colour mixes in.
- **Backgrounds**: patterns use only background 1 and background 2, so what a theme picks is all there is. Placement comes from seeds hashed from the open thing's tid, so each thing keeps its own arrangement.
- **Text on cards** turns white once card bottom's dynamic passes about half.
- **Outlines only where they frame**: panels and fields; cards (tiles, chips, the selection) have none.
- **Things that must agree share one knob**: tiles, the selected sidebar row and chips share the card colours; cards, hover, selection, placeholder and search fields share slant; panel outline and shadow fade with the panel colour's alpha.
- **One knob, one job**: label case and mark are separate enums rather than one bundle.
- **Little motion**: only unobtrusive fades or motion that adds clarity.
- **Fonts are shippable**: every font except the platform's system font is OFL and good for everyday app use (Tess: freely licensed, with variety).

## Parameters
The list, with every value, is app/mockup's themes.js (`THEME_SECTIONS`) and libs/kit/src/theme.rs (`Theme`): change the two together. What the lists do not say:
- Colours are { light, dark, dynamic }: light and dark are RGBA, picked by mode, none derived from the other; dynamic (0..1) mixes in the contextual colour in oklab, the theme's alpha kept.
- **Background**: one pattern per theme (Tess: simpler beats layering), placed by four seeds. Background 1 is the page, background 2 the decorations.
- **Text and heading** pick font, colour, size and weight independently; section labels use the heading's. Muted text is a fade of the text colour. The mark (underline, slash, dot) is in the main colour, before section labels and titles with no icon.
- **Cards** run top to bottom between card top and card bottom, each in its own thing's context; equal colours give a flat card, spread 1 a soft gradient, spread 0 a hard gloss line. Fields stand for no thing: the panel colour, at least 62% opaque.
- **Shape**: spacing is a factor on every padding, gap and margin. With slant, cards, fields, icon backgrounds and the slash mark lean, text and glyphs stay upright.
- **Shadow**: softness 0 is a hard Memphis shadow; panels scale theirs.

## Implementations
- app/mockup (reference): engine.css implements every value once over the layout in style.css; the switcher's editor edits any parameter.
- kit: `Theme` resolved into a `Look` for the screen's colour; `Look::card(tint)` resolves a card in the colour of the thing it stands for. Gaps: no panel blur (Vello has no backdrop blur), beams drawn without blur, the underline mark in the title's own colour, no custom themes or parameter editor in the app.
