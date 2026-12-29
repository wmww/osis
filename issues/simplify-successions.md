# Simplify actor successions and clear opaque-actors blockers
> Summary: Cut avoidable complexity from succession rules (lower vs read-only rotation, rival vouches, arrival-time persistence, outsider fetches of `told`) and clear the remaining bugs on this branch.
> Priority: normal
> Tags: perm, keys, engine, sync, security, spec

The succession and authorship rules in `spec/actors.md` are where almost every subtle bug on `plumb-opaque-actors` lives. Simplifying those rules before building further is cheaper and safer than patching around them.

The rules are in spec/actors.md §2 to §5 and §8, spec/validity.md and spec/permissions.md §2.3; why they are so: notes/studies/succession-rules.md; the model: core/test/roles-model.

## What is left
1. **Two sentences of spec/actors.md §8 do not hold as written.** core/perm's `net.rs` does as said here; the spec, and `settle.rs` of the model, do not yet. Neither adds a rule, each says of which sets it is meant:
   - *Of several ends, who made the latest replaces them*: Ann and Ben, admins, each replaced F's keys apart. Cat, a writer, then makes a lower set of each. Both ends are hers, she may make no whole one, and Ann and Ben wait for her for good. It has to go by the whole sets that the ends are of: who made the latest of these replaces them; and within one whole set, who made the latest lower one.
   - *Handing over*: Cat's lower set and Dan's are of one whole set, and Cat is out. Hers handed over to his names their whole set, and so replaces both: that leads round, it goes as if nobody handed over, and she hands over again without end. Only a set of another whole one can be handed over.
2. **An unsettled fork of n ends** that came in one batch costs n², made by whoever holds a replaced key: 10.8 s in a debug build for 1,000, 0.04 s for 100. It is `Actors::renew`: `Unit::moved_since` asks each of n keys at each of n ends (`Form::asked`), each with a line as long as all sets. Direction: number the ends so that those below a set are a few ranges; at the ends below a key's own sets ask as now, by range; at the others only words count, so keep the shared list of what replaced the set they came of, less the key's own ranges, and stop at the first that no word answers. Then `counts` at 1,000 of each shape, that one among them.
3. **What calls it** does not build: `Actors::ends(f, all)` in place of `current`, `ends` by level and `names`; `Gives::To`, `Succession::puts_out`; `late_by`, `Auth::is_plain`.
4. **Forms**: a succession's put out sets and the set it hands over to (spec/wire.md §4 Successions still has the old form); a self-revoke's list (spec/commits.md §2, spec/links.md §1, spec/overview.md, spec/sync-opens.md §6 still speak of one without).
5. **core/keys and the engine**: due keys, the read key alone, handing over, leaves with lists, giving way by a leave dated now, words said at once.
6. **Lost with who left**: an admin revokes all others, replaces the keys of the thing's actor and leaves, by a list that does not name that revoke (another node of the same actor may do so). The others are back, and nobody in holds the key of an end: 3 of 20,000 honest runs. And where who made the latest rival is gone for good, the others wait for it until a key is due otherwise.
7. The spec's three files are to be cut further where a sentence repeats a rule. Many references in code and notes are to sections of spec/actors.md since renumbered: which it picks is §3.2, forks of keys §3.3, hidden role commits §5.4, words written unasked §5.5.
8. notes/actors.md, vouches.md, perm.md and forks.md describe the rules before. Then the issues below go, those solved.

## Beside it
- **Bound what outsiders hold of `told`.** They cannot open it, but where a revoker reaches an outsider alone and is then lost, that copy is all by which those behind the actor get the new keys. So whoever follows the actor keeps it for the sets that are current, and drops it once they are replaced, in place of one for every succession ever (issues/actor-aspects-grow.md). Built with issues/actors-not-things.md.

## Existing blockers to clear alongside this
- Critical date holes (also on `main`): issues/who-left-revokes-dated-before-its-leave.md, issues/what-a-links-text-still-takes.md.
- Newcomer safety: issues/a-revoked-founder-speaks-to-who-comes-after.md, issues/a-thing-counts-as-read-too-early.md.
- Blind-store room during a key fork: issues/a-rival-of-keys-lives-on-at-a-store.md (quota per key set, choice 4 beside 1).
