# Explainer site
> Summary: docs/explainer, the slide-deck site explaining osis: how it is built and kept true. Updated only on request.

- Plain HTML/CSS/JS modules, no build. Modules do not load from file://: `python3 -m http.server -d docs/explainer`.
- `app.js`: hash router (`#/` grid, `#/<deck>/<n>`), theme toggle, and two view modes: slides, and the whole deck on one scrolling page.
- `mount()` crops static diagrams to their content and replaces marker arrowheads on drawn-in paths. Demos that render again (`.demo`) call these helpers themselves.
- `lib/svg.js`: diagram helpers returning SVG strings. Colors are role classes (c1/c2 two parties, c3 ok, c4 crypto, bad, blind); `d` is the entrance delay.
- `decks/index.js` sets reading order. A deck is `{id, title, blurb, icon, slides: [{title, stage, text, more?, enter?}]}`.
- Content describes the design, not shipped code, and lags the spec: check every claim against spec/ when updating it.
