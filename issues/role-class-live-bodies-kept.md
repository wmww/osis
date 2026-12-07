# Live role-class bodies are kept for good: rotations grow every holder's store
> Summary: spec/history.md §3 Kept while live keeps a live role-class delta for good, so each rotation's `secrets.0` boxes and history box stay as bodies at every holder, beside the state (and a snapshot) that carries them too. Replaced role-class bodies are compacted (keysets, removed holders' boxes); live ones never are, so storage grows per rotation, not with current state.
> Priority: normal
> Tags: retention, engine, keys, spec

Property: storage follows current state (notes/principles.md, storage attributable; notes/test-scale.md Scale), and every drop but expiry and purge is a cover (spec/history.md §1).

Measured: 30 rotations of every role of a thing with two holders leave about 30 more `secrets.0` bodies at the admin and the reader (`keys.0` stays flat: `growth::rotations_keep_keysets_flat`). The state grows too (history boxes), a separate matter (the history boxes row of the growth census, notes/growth.md); the bodies double it.

Why live role-class bodies are kept: certificate copies, evidence of a commit and stubs (spec/sync-judgement.md §2 Copies) are role commits' parts (stubs and role entries whole, copies excerpted to grant-class parts and `keys.0`), so a node must keep the commit's body to serve them. A snapshot already stands in where the spec allows it: Established takes a `secrets.0` snapshot keying an epoch (spec/keys.md §9 Established and current).

Options:
1. Copies, evidence and stubs served from the newest valid snapshot where the commit's part dropped; then drop the Kept while live rule for role-class (live parts drop under covers like content, past `ROLE_KEEP` of what?). Needs: what a stub is once its rotations' parts are gone (H's boxes live in X's snapshot), and a keep bound for live role-class parts (a node offline across it must still find its boxes).
2. State it: role-class bodies grow per rotation and grant for good (notes/growth.md row as now).

Cover risk to weigh with option 1 (it exists for replaced parts now): a role-class snapshot whose writer is later removed by a removal not listing it turns invalid (spec/validity.md §2.6, A cover is its writer's edit); the bodies dropped under it count as never received, and a live box only it carried is lost where no node still holds its body. Own covers are content snapshots only (spec/wire.md §4 field 14), so no lowerer re-covers role-class writes.
