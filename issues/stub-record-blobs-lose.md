# A record blob judged unneeded before the entry awaiting its record is taken
> Summary: `cert_blobs_missing` judges a record blob by what awaits its records now, so a record blob opened before the role entry that will await its record is dropped (its loose records with it) and nothing judges it again: a stub then never judges that role entry. Reproduced by the sync differential (issues/differential-classes.md, A stub never judges a role entry).
> Priority: normal
> Tags: sync, engine

A face of issues/diverged-while-held.md. Cause checked by trace: issues/differential-classes.md, A stub never judges a role entry (shrunk script, full seed 14).

- The judgement: `cert_blobs_missing` (core/sync/src/read/live.rs) keeps a record blob only while a record it carries is among `Engine::certificate_records(S)` or awaited; else the own store drops the entry (`forget_carrier`: its loose records go) and refuses it at the source. In one delivery bringing record blobs and the role entry needing their records, the blobs are judged before the entry is taken.
- A second route to the same drop (suspected, not reproduced): `certificate_records(S)` reads `read_thing(S)`, `None` while the node's read secrets of S's thing are unjudged (its grant pends), so every held record blob reads unneeded meanwhile.
- Nothing judges a record blob again when a commit comes to await a record it carries; the rows stay shown at the source, so only a pull anew of S brings it back.
- Fix direction: a record blob carrying a record something here awaits (`waits::awaits_record`) is needed (kept where held, fetched where shown) and judged again as what awaits moves; or the judgement waits until the delivery's entries are taken. Wants a hand test at the sync layer.
