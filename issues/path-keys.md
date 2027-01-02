# Path keys for content commits
> Summary: Each content commit carries the whole path of signatures behind its author, 4 KB for one step and twice that for two. A path key, certified once, would leave one signature. Designed on paper, one part to be modelled, not built.
> Priority: normal
> Tags: crypto, commit, perm, engine, sync, spec

vision/crypto.md (Path keys) asks for them. The format, the rules, what each party learns and the tests: notes/studies/path-keys.md. Whose a commit is once keys have changed: notes/studies/whose-commit.md, whose question 4 that study corrects.

**Not taken: judging on the thing behind an actor what that actor alone has a role on** (there, Cost), which would spare an answer on each such thing. It takes more than the one rule: the lists and vouches on A have to name what was written on each thing T that F alone holds; a fork on A then moves what counts on every T; and the first grant on T turns one way of judging into the other, so that whoever makes up a grant by old keys turns it too. So losing a phone costs an answer for each thing written as F. Where it is too much, that is a question of its own (issues/design-pass.md, Mint-admin-only optimization).

Touches osis-commit, osis-wire, osis-perm, osis-engine, osis-sync, and spec/commits.md, crypto.md, wire.md, actors.md.
