# Standing jobs
> Summary: The workflow and cleanup jobs a coordinator keeps running: test optimizer, cleanup, prose editor. A brief names notes/agents/worker.md plus one section here.

Each picks its area by evidence and reports what it measured before and after.

- **Test optimizer**: make the tests faster and cleaner without losing real coverage. Pick the area from issues/test-time.md, `tools/limits.py tests` or a full default-suite run from a worktree under `tools/heavy`; delete tests that are not useful, speed up slow ones, redesign a harness, or make core faster where tests pay for its slowness. Count work, no timing runs.
- **Cleanup**: simplify, refactor and delete code in an area picked with `tools/loc.py`, `tools/deprecated_probe.py` and `tools/dup_windows.py`. Behaviour stays; report line counts before and after.
- **Prose editor**: rewrite notes, spec or issues so what a reader looks for is easy to find and true; delete what is no longer or never was useful; keep Tess's own wording. A note states the design; who decided it is in git.
