# A claimed box of a commit that never applies keeps a thing's secrets forever
> Summary: `rotation::claimed::note` records a box when the node's own claim opens its commit, before validity; if that commit never applies and the node never holds a grant on the thing, `claimed::gives` stays `Some`, so `lost::over_held` never drops the thing's secrets it holds by another path (a kept sync secret, one opened through a holder it later left).
> Priority: low
> Tags: engine, security

`over_held` returns false while `gives` is `Some`, whatever the claimed epochs: the entries are dropped only by `settle` (a grant held) or `forget`. Who writes the input: anyone who can put a commit with a claim to the node under a unit it opens, so a hostile writer can pin it. Likely fix: note only boxes of commits that apply, or let `over_held` keep only secrets of the claimed epochs themselves (spec/permissions.md §3 No secret taken back, §3 Lost access).
