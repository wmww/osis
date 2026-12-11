# Engine: lost access and forgetting
> Summary: How a node drops what it lost read access to (spec/keys.md §15 Lost access): when a thing counts as lost, nothing taken back, owed role commits, the pass-gated drop, losses by time, what forgetting erases and keeps, kept copies, self-removal drops.

## Principle
A node holds no secret of a thing it cannot read. Whether a thing is lost is a value of the held state (no list fed by arrivals), dropped only once sync has had its chance to bring the role back; the one place secrets are taken enforces the rule for whatever arrives later.

## When a thing is lost
A thing is lost when the node holds a secret of it (reading-only included; epochs observed without one are not access), neither the node thing nor a link key it reads as has a role on it now (any path, `until` honoured), and no held unapplied role commit boxes secrets to the node on a thing whose role reaches it. A grant not yet applied, whose secrets may already be read, is never a loss. Each thing is judged on its own, so what was reached only through a lost one is lost with it.
- **Sync secrets with no role**: kept in a blind store where their epoch covers every known departure of the node's own things (what a claim made after those departures gives), dropped otherwise (the node's from before it left). Whether it also held read secrets when its removal applied never decides it. Judging sync secrets held alone by no role at all kept those of a removed reader that briefly read sync boxes.
- A thing whose secrets came only from a commit not yet judged is kept while that commit's entries are.

## Nothing taken back (`rotation::may_take_role`)
The trigger drops what the node holds; the one place secrets are taken enforces it for what comes later, so no box's arrival is judged again (re-judging after a join would loop: forget, refetch, rejoin).
- **Boxes**: every `secrets.0` opening keeps a role's new secrets only where `may_take_role` allows (every role's while the node reads the thing, the sync secret alone where its roles give only sync). A role kept out is listed (`Waits::untaken`) and `flows::retake` opens the thing again once allowed: without it a box applied before the grant that makes it ours (commits of different authors apply in any order) stayed unopened. The list is only a hint; listing more costs a retry, never a secret.
- **Claimed** (`rotation::claimed`): boxes a commit opened by the node's own claim gives are taken past `may_take_role` while the node holds no applied grant there; once it does, the claims go, so losing that holder later never makes them give again. It is how a grantee meeting the thing after a rotation superseded its grant's epoch reads the grant.
- **Derived**: deriving is taking, allowed under the same rule, or while the thing's grants as held give the role, no timeline is held yet, or an own self-removal on it waits. Content they read stays and is dropped as a lost thing.
- **Copies** (`Engine::copy_stale`): a per-unit copy's section is under its blob key, so a copy left under a unit that lost the thing would give the content back: a copy carrying a content part on a thing S's thing may not read now opens nothing. Role-class parts never make a copy stale (each is judged as used).
- **Content** applies only where the node closure reads it (`sync::units::reads`: read, or left read and not released while a read secret is still held for a role) or it is a retained copy; else it waits and counts never received. Only the closure decides, so a copy arriving before or after the loss ends alike. A thing up X's record chain opens nothing of X by that (spec/crypto.md §3: the derivation chain carries no authority).
- Rejected: stripping such parts at ingest by "no secret held" (arrival before the secrets made holdings depend on order).

## Owed role commits (`Engine::role_duty_due`)
What this node owes before it next encrypts under a thing (finalizes, required rotations, stale or keyless boxes, on the thing and holders below) is a value derived per held thing, read-only with a memo clock up to the next `until`, so own and received commits, restarts and clock wakes make it due alike. osis-sync follows one `Effects` key per held thing and runs `ensure_rotated` when it settles true. Duties are owed only on what the node closure holds; a holder not held never fails the cascade above it. Rejected: a list fed by arrivals (a removal on D makes t due through M, not the targets it writes).

## The drop (`Engine::lost_due`, `lost_passed`, `drop_lost`)
- `lost_due(a)`: a loss on record (a grant of the node ended or lowered on a thing reaching `a`, or reading-only secrets outliving their source) and lost by judgement, with no own self-removal behind it waiting; read with the memo clock up to the next `until` on what reaches `a`, so every cause makes it due alike.
- **Pass gate** (spec/keys.md §15 Lost access): osis-sync drops `a` only once a complete pass of each unit of `a` read here began after the loss was first judged. Until then the node keeps the secrets and syncs; what the pass brings may give the role back. With no unit of `a` read it drops at once. A thing let go loses no role by that, so a timed loss never races its release; the release carries out due drops first, so a retained copy keeps what it held.
- An app driving the engine alone has no passes: `role_duties()` drops every thing `lost_due` names.
- Rejected: a work list fed by received role commits (every source of a loss needed its own feeding, and the gate a re-list on every pass).

## Lost by time alone
A thing whose role would be there with every grant's time ahead is lost by time: it gets a `T/` record and drops once each unit read here is heard out, or `ROLE_KEEP_MS` after, so a renewal on its way and unsent writes from before the `until` come first, and no node keeping S in a blind store holds an erasure off for good. A writer finalizes the ended grant past the `until`, which ends the node's open there. Rejected: a peer's refusal as the test (any reader could claim a dial entry and make it drop).

## Forgetting (`retention/forget.rs`)
- The drop forgets each lost thing the node no longer reads, keeping only `created.0`, `retention^.0` and the role-class aspects but `secrets.0` (certificate material perm judges others' writes by).
- Shredded: aspect units and tables, the forgotten parts in `c/` records (a commit left with no part is deleted, so a re-grant fetches it), pending parts, per-aspect retention rows, timers, unit rows, ciphertexts nothing kept names, the freed set, and the pieces only the forgotten parts linked that are the thing's by salt (a link to another thing's piece releases nothing).
- **Sealed pending boxes** (`b/`): an unapplied commit by an author who may grant now, boxing the node an epoch newer than any it held (a re-grant after a rotation that left it out), keeps its `secrets.0` part sealed, giving nothing until it applies. A box at a held epoch is from before the removal and goes.
- Incremental, no reload (shared with release): forgotten aspects are rebuilt to nothing, the indexes stay current and persisted, cost flat in what was not lost. A drop then a re-grant reads as an open of the store would. A re-granted holder regains content by sync only: own writes that reached no other node are gone.

## Kept copies (`K/`; spec/keys.md §16 Retain)
- `keeps` is a least fixpoint over ended grants saying retain, live ways from a kept holder and held marks, every way only by a grant with key access (a keyless grant reads nothing through it, so keeps nothing). Key access is the grant's as it last stood for keys; a backdated removal reads only a state an honest write there would have. Holders cannot keep each other. Every drop re-judges every mark.
- A kept copy keeps its content and loses `secrets.0`: no secret, no sync, no write; later content parts on it are stripped. The user drops one with `LostScope::Kept`. Who reads it through the API: notes/client-port.md §3.

## Self-removal drops (the facade's `sync/held.rs`)
- Applying an own self-removal (by this node, its account or a link key it holds; local or received) puts it in `held_wait` (`hw/`, durable), so the writer and every sibling wait alike (spec/keys.md §15 Own self-removal). While it waits, key judgements treat it as not applied for a role the node may not rotate, so the leaver can still seal it under the units it leaves, and those units stay synced.
- Status calls `Engine::removal_done` once it is out (notes/sync-status.md Self-removals), which drops each lost thing with no other own self-removal waiting behind it. Only lost things drop, so a wrong `removal_done` delays or ends a wait but drops nothing still read. No timeout: a peer that never takes it keeps it waiting.
- Rejected: a refusal or a rotation leaving the leaver out as the signal (a hostile peer gives it for free); a rotation naming its departures (leaks names); a bounded leaving period (a picked number); dropping in the removal's own transaction (it must still seal the removal); setting the wait in the writing flow alone (a sibling that pulled the removal would drop before a source has it).
