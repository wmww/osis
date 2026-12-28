# A succession dated back takes from others what its author once granted
> Summary: Whoever holds an actor's admin key replaces it by a whole succession dated before a thing T: nothing that actor did on T was then in time, so all it granted there falls, though it is revoked from T or has left. The rule meant to close it (D') is written here and neither modelled nor built.
> Priority: critical
> Tags: security, perm

Story (`attack.rs`, `who_is_out_replaces_its_own_keys_and_takes_nobody_along`): Mallory mints T, grants others, and leaves. She then replaces her own actor's keys, dated before T. Everybody loses T and nobody is left to speak a word (spec/actors.md §4.2 In time).

Closed already, for lower successions under a whole one: spec/actors.md §2, Takes in.

**Principle**: a party's own date takes from others no more than the party may undo in the open.

**D'**: what a whole succession S of F hides on T by its date is a taking by F on T, one for each T, resting on F's grant there, ordered at S's `ts` and judged by spec/validity.md §1.4 and §1.5 as any. It needs admin of that grant for what it takes of role commits, write for content. Where it stands, all is as now. Where not, in time is by receipt alone. No list names it.

Where it would go:
- **Model first** (core/test/roles-model/src/model.rs): `asked_by` gives `Asked::InTime` where a commit came by S's `ts` and before S. One that came after the `ts` and before S would get a way too, cut by the taking (S, T): `Way { by: None, cuts }` has that form, so a loop with it is a fork as any other.
- **osis-perm**: `Term::until` holds both conditions in one number. It would need a second one, by receipt alone, that counts unless the taking stands, and an act for each (S, T) in `parts.rs`: up to one per succession and thing its actor wrote on.

To find out: whether the trust set holds (S, T); whether it always settles with who authored what, as an authored grant is the ground of the taking that decides whether it is authored; that the honest case opens no fork, where a node of an account is revoked and F stays admin on T; rest.

The random hostile runs of `core/perm/tests/it/honest.rs` found none of this in 17,600 runs: there the authors stay, and speak for what is theirs. A test for D' needs authors that have left.
