# sheave-p13-public
> Summary: an issue's repro described the wrong failing assertion, so the brief targeted a rule that had no bug.

issues/public-claim-off-head.md said node 1 keeps X unread; its ignored test passed that assertion and failed on the next one (Y, read through X), a different gap. Proving the head rule sound took a mutation run and path probes before the real gap could be studied. An issue's repro line should quote the assertion that fails (file:line and message), checked by running it when the issue is written.
