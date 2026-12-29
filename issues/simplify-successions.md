# Simplify actor successions and clear opaque-actors blockers
> Summary: Cut avoidable complexity from succession rules (lower vs read-only rotation, rival vouches, arrival-time persistence, outsider fetches of `told`) and clear the remaining bugs on this branch.
> Priority: normal
> Tags: perm, keys, engine, sync, security, spec

The succession and authorship rules in `spec/actors.md` are where almost every subtle bug on `plumb-opaque-actors` lives. Simplifying those rules before building further is cheaper and safer than patching around them.

The rules are in spec/actors.md §2 to §5 and §8, spec/validity.md and spec/permissions.md §2.3; why they are so: notes/studies/succession-rules.md; the model: core/test/roles-model.

## What is left
1. **core/perm** reads as the model does in all but 3 of 60,000 worlds (`live::kept_as_the_model_reads_it_large`, by hand `WORLD=`): 1046533 and 1046785, a side that trust or a choice should settle stays open, near `Reading::at_rest`, `in_time` and what a self-revoke takes (`Act`); 1031387, a text comes to be hidden and `Changed` does not tell.
2. **Its tests** `hand`, `honest`, `names` and `net` are off in `tests/it/main.rs`: they use calls that are gone. `names` is covered by roles-model's `names.rs` and `live`; the others go to the new writers' rules (ends alone named, put out, handed over; words against what a node goes by; answers that name nothing, from `Perm::owed`).
3. **What calls it** does not build: `Actors::ends(f, all)` in place of `current`, `ends` by level and `names`; `Gives::To`, `Succession::puts_out`; `late_by`, `Auth::is_plain`.
4. **Forms**: a succession's put out sets and the set it hands over to (spec/wire.md §4 Successions still has the old form); a self-revoke's list (spec/commits.md §2, spec/links.md §1, spec/overview.md, spec/sync-opens.md §6 still speak of one without).
5. **core/keys and the engine**: due keys, the read key alone, handing over, leaves with lists, giving way by a leave dated now, words said at once.
6. An unsettled fork of n ends asks n successions of a commit by each key: n² to open for who gets them all in one batch, made by whoever holds a replaced key.
7. The spec's three files are to be cut further where a sentence repeats a rule. Many references in code and notes are to sections of spec/actors.md since renumbered: which it picks is §3.2, forks of keys §3.3, hidden role commits §5.4, words written unasked §5.5.
8. notes/actors.md, vouches.md, perm.md and forks.md describe the rules before. Then the issues below go, those solved.

## Beside it
- **Bound what outsiders hold of `told`.** They cannot open it, but where a revoker reaches an outsider alone and is then lost, that copy is all by which those behind the actor get the new keys. So whoever follows the actor keeps it for the sets that are current, and drops it once they are replaced, in place of one for every succession ever (issues/actor-aspects-grow.md). Built with issues/actors-not-things.md.

## Existing blockers to clear alongside this
- Critical date holes (also on `main`): issues/who-left-revokes-dated-before-its-leave.md, issues/what-a-links-text-still-takes.md.
- Honest successions that do not settle, and a node that never rests: issues/a-join-not-gone-by-leaves-a-set-behind.md.
- Newcomer safety: issues/a-revoked-founder-speaks-to-who-comes-after.md, issues/a-thing-counts-as-read-too-early.md.
- Blind-store room during a key fork: issues/a-rival-of-keys-lives-on-at-a-store.md (quota per key set, choice 4 beside 1).
