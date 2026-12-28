# Who left a thing revokes others by a date before its leave
> Summary: An admin of T that has left signs a revoke dated just before its leave. A leave strikes nothing dated earlier, so the revoke stands at every node, with no fork: a founder that left takes everybody's role, with no key replaced.
> Priority: critical
> Tags: security, perm

Checked in roles-model: F mints T, lets in X (`ts` 10) and leaves (20). At 300 a node that has read T receives a revoke of X by F, dated 15, with an empty list. It stands, and X is out.

Cause: spec/validity.md §1.4 strikes an act by a **later lowering**, and a self-revoke is none (§1.1). Revoked by somebody else F could not do it: that revoke strikes the one dated back, and where they strike each other it is a fork that trust settles.

What helps today: an admin left also revokes F after its leave, before the made-up revoke comes. Checked too: that one then falls.

Direction, open: a node that had the leave first could refuse it. An honest revoke made just before a leave may also arrive after it, so this too turns on what came first (issues/a-succession-dated-back-takes-what-its-author-granted.md).
