# verdicts-5
> Summary: A gate failed on a tool race, not a test: `tools/icount` exec'd `~/.cache/osis/icount` while another run was writing it.

The gate's `-p osis --test it` stage ended with `tools/icount: 13: exec: /home/ai/.cache/osis/icount: Text file busy` (exit 126), reported as a crash "before its summary"; the tests passed rerun by hand. Another worktree's gate or mutate run was building the shared cached binary at the same moment. Would have prevented it: icount building its cached binary to a temporary name and renaming it into place (atomic), so an exec never meets a half-written file.
