# A node leaving a thing is told its access was removed
> Summary: `leave` (and `remove_contact`, which leaves) fires `lost_access` on the leaving node: "This device can no longer read a thing: its access was removed." The user did it; the notice is noise and says someone else removed it.
> Priority: low
> Tags: engine

**Seen**: osis `promises::a_leave_and_a_grant_again_leave_readers_reading`, `sync::a_grant_needs_the_holders_current_keys`; osis-account `a_removed_contact_is_granted_nothing`.

**Cause** (guessed): lost access is noted wherever the node's read role ends, whoever's commit ended it.

**Direction**: a role this node's own commit ended notes nothing. Then drop the Interim allowances naming this issue.
