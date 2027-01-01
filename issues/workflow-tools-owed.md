# Fixes owed to test tools
> Summary: Failure messages that do not name what failed, and a few missing knobs in the harnesses. Each gap cost a probe build.
> Priority: low
> Tags: tests, tools

- Messages: sync's quiet check names things by tid where the script has indices; the order harness should name the failing check and which pack a step came from; `Engine::why_role` should say why `class_of` gave its class; the storage tests, who holds a leaked row; the sync trace, why an entry stays unopened.
- A census of which of a model's generators write a given shape, and a knob in the sync harness that holds pushes back.
- `tools/mutate.py` credits a test that fails with or without the fault.
- The gui-testing plugin's `guibox start` deletes live sessions, other agents' too: it sweeps each `/tmp/guibox.*` whose tag `grep -lz ... /proc/[0-9]*/environ` does not find, and that grep exits 2 when some of these files cannot be read. Fix in the plugin (github.com/wmww/agent-skills): `grep -qz` for each file.

Not checked since 0e6b4ab9a8.
