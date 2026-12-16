# A peer's word makes a node serve an actor's log
> Summary: Whoever administers a thing U that a node holds can grant an actor M a role there, say it has M's log for U, and is then served M's log by any node holding or following M.
> Priority: critical
> Tags: security, sync, spec

spec/sync-judgement.md §2 Logs lets a node name M's log for T where "a peer named it M's log for T". Nothing shows that the peer has the log, so naming it is enough to be served it: `Engine::log_named` asks only that this node follows M, which the grant on U alone brings about. The party learns what a follower does: role changes inside M, who signed them, whom they ended. Test: `hostile::a_grant_on_a_trap_thing_brings_no_log` (ignored), core/sync/tests/it/hostile.rs.

core/test/tla/keys/log_served.py passes the rule, as no party there names a log it does not have.

Taking the word only of a peer that reads M is not enough: a follower two hops from a member then gets no log. Direction: a log is served for T only where T itself shows M used there, by a write along M or a signed statement of a member that holds T through M.
