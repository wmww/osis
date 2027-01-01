# An expiring write replaced before anyone else held it counts as missing
> Summary: Whoever gets the header of an expiring write that was replaced and covered before anyone else held it counts its body as missing and asks for it, though nobody has it.
> Priority: low
> Tags: sync, engine, tests

No snapshot reaches an expiring delta, so nothing says that the write is covered. The ask ends after a pass; until then that node's snapshots reach nothing later of the same session. By reading the rules: no test shows it.

A fix needs a cover that can vouch for an expiring delta it does not carry.
