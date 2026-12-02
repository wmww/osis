# Dissolve spec/requirements.md
> Summary: vision/ supersedes spec/requirements.md; its contents go into the subsystem specs or notes, or are dropped. Do not act on this until Tess says so.
> Priority: low
> Tags: tess-call, spec

vision/abstract-model.md now describes the model, so spec/requirements.md no longer has a role of its own: its Concepts duplicate the model, and its properties are either rules a subsystem spec should state, reasons a note should hold, or promises nobody needs.

Dissolving it means moving each item to the spec or note it belongs in, dropping the rest, deleting the file, and updating everything that cites it (notes/principles.md, notes/terms.md, spec/overview.md, notes/overview.md, notes/agents/common.md, issues, models and tests quoting it).

Waits on Tess: nothing here starts until she says so.
