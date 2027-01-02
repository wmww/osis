# A thing whose mint admin is gone ends up forked for good
> Summary: Every grant on a thing comes from its mint admin in the end. Once that actor has no role there, the next change of its keys puts its grants in question and nobody can vouch for them. So nearly every thing whose mint admin lost its role will show a fork for good, with everybody honest. No rule tried solves it without giving the mint admin lasting power.
> Priority: critical
> Tags: perm, keys, security, spec, tess-call

Tess is to come back with an idea. Until then the rules on whose a commit is (issues/design-pass.md, Commits by replaced keys) are not settled, and neither spec nor build begins. Run in core/test/actor-model/tests/mint_admin.rs, whose stories assert today's outcome.

## What happens
F is an owned actor, T a thing. Nobody is hostile, and everything is delivered.
1. F mints T and makes Olga an admin. Dan is let in by F, New by Olga.
2. F's role on T ends: it leaves, or Olga revokes it.
3. F's keys change, as they do from time to time for reasons that have nothing to do with T.
4. F's grants are now commits by replaced keys that nobody has vouched for, so they may have been dated back by whoever held those keys.
5. To vouch takes a role (vision/permissions.md, Vouches). F has none. Olga's rests on the very grant in question, so her vouch would be circular, and everybody else's rests on hers or on F's.

| who | what they see from then on |
|---|---|
| a node that had T before | nothing changes, but for a fork shown for good |
| a new node of somebody Olga let in | the same |
| a new node of Dan, whom F let in | its user is asked to pick a side, at each such node |
| a blind store that has chosen no side | serves F again: new data as ciphertext, no keys |

- Olga cannot end it: not by putting F out again, nor by letting Dan in herself.
- F's later changes of keys add nothing further.
- Where Olga minted T and let F in, nothing happens at all, as Olga's own ground is not in question.

**How many things**: all grants descend from the mint admin, and the keys of owned actors change regularly. So this is the way of nearly every thing whose mint admin lost its role, sooner or later, and no corner case. Left out are those minted by a freestanding actor, whose key never changes. While F has the role it vouches as anybody does, and there is no fork.

## Why it is hard
An honest hand-over and a made-up one can be the same commits: F's grant of Olga, and Olga's revoke of F, signed by keys since replaced. F itself still holds those keys, so it takes nobody but F. What tells the two apart is an admin whose ground does not rest on F's commits, and where F minted T there is none. So for those who were not there, something has to decide:
- **The old keys do** (what they signed stands): F can take T back whenever it likes, by commits it makes up and dates back.
- **F does** (by its new keys): then F has a say over T for good.
- **Nobody does**: a fork. This is what the rules do now.

## What an answer has to keep
- **No immutable owner.** An actor whose role ended can take nothing back, also where it minted the thing, whether or not anybody else ever had its keys. A large part of the design, forks among it, is there for this. The mint admin is an admin like any other (vision/permissions.md, Mint admin).
- **Nothing shown as forked as a matter of course**, where everybody is honest.
- **No duty for who is gone**: no list of things given away, and no need to reach them as one's keys change.
- **Nodes never disagree unshown**: outside a fork a reading depends on the commits held alone.

## What was tried
- **F vouches for its own commits without a role.** In the model today (rule 2, `Mine`), and it ends the fork. But F's nodes have to remember every thing that F gave away, and get a word to each at every change of keys, which also goes against *Revoked is never held* (notes/principles.md). And where F does not speak, by choice or not, all of the above happens. So that outcome has to be bearable anyway, and it is not.
- **F's earlier commits stand unless F objects.** "Earlier" can't be known: it is only "signed by the old keys", and these sign at any time, F's "role has ended" included.
- **Olga's vouch counts although it is circular.** Argued, not run: it is the first choice above. Whoever holds the old keys makes up a grant of Dan, and Dan vouches for it.
- **Leave it a fork.** F gains no more by it than any admin whose role ended can have by dating back a revoke, whoever minted T (`any_ex_admin_forks_a_thing_by_an_earlier_date`). But that takes somebody hostile, and this comes about by itself.

What else no rule can give: notes/impossible.md.
