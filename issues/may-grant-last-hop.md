# A path's may-grant reads only its last hop
> Summary: spec/permissions.md §2 (Path's may-grant) and osis-perm (`graph.rs`, `gives`) give a path may-grant when every hop gives the role and the last hop gives admin or carries the flag. So any writer of I, flag or not, may add writers to everything I administers (every thing minted with I among them), though it may not on I itself. The flag must hold at every hop (admin implying it).
> Priority: critical
> Tags: security, perm, spec

- Rule today: X holds write (no flag) on I; I holds admin on D (a record grant or any admin grant). The path X → I → D gives write and its last hop gives admin, so X's grant of write on D to anyone applies as a may-grant grant.
- Fix: a path gives may-grant at role r iff every hop gives at least r and every hop lets grant (gives admin, or carries the flag). Spec §2 and §5.1 (lets grant), `osis_perm` (`graph.rs` ways, `paths/walk.rs` `may_grant`), a hand test of the case above refused, and roles-model if it models may-grant.
