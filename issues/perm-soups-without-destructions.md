# osis-perm's random soups make no destructions
> Summary: `shapes.rs`'s random soups never generate a destruction (a purge request on `created.0`); enabling them fails the soup's `Changed` check on what a close reports. Untraced: a gap in `Changed` for closes, or in the check.
> Priority: low
> Tags: perm, tests

Cause: untraced (seen while removing perm's purge readings; the soup generator was left as it was).

Direction: let the soups draw destructions, trace the first failing `Changed` check, and fix the walk's report or the check's expectation.
