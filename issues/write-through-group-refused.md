# A node's own write through a group is refused
> Summary: K's account holds write on group A and A holds write on T; K's node holds T and A, `Engine::role_on(T)` and `why_role` report write by the path node, account, A, T, yet `Engine::commit` of a write on T fails `Permission { needs: Write }`: `check_authority`'s `role_of` (the timeline's `role` at the commit's `ts`) gives the node no role on T.
> Priority: normal
> Tags: engine

**Checked**: in osis-sync's `reach` world (core/sync/tests/it/reach.rs) a plain `commit` by K's node of `x:v.0` on T fails in `check_role` with the node's role `None` (a probe printing it), while `why_role(K, T)` shows "chain path at Write: node -[Admin record grant]-> account -[Write]-> A -[Write]-> T" and `stated_paths` finds the path (the write goes through with `commit_hostile`, which skips only the role check). The reach tests write through `commit_hostile` meanwhile.

**Guessed**: `Timeline::role` (`roles_on` with `At::now(ts)`) and `role_now` (`roles_now`, read by `role_on`) disagree for this shape; compare them on it first. A write through one hop (an account's grant) works, so the second hop or the group being an actor minted by another node's account is the difference.
