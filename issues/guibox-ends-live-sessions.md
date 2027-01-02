# The gui-testing plugin ends other agents' sessions
> Summary: `guibox start` deletes the directories of sessions that are still running, those of other agents on this machine too. Its fix is in the plugin, not here.
> Priority: low
> Tags: tools, workflow

It sweeps each `/tmp/guibox.*` for which `grep -lz ... /proc/[0-9]*/environ` fails, and that `grep` exits 2, found or not, where it cannot read some of these files, as those of other users. Fix in github.com/wmww/agent-skills: `grep -qz`, which exits 0 once it found one.
