# Spec rules without code, and code rules without spec
> Summary: Places where an implementation built from the spec would differ from ours: which recorded sides "held first" reads, when a link has ended, and whether a Wanted is answered before the peer states the open.
> Priority: normal
> Tags: tests, spec, engine, perm

- **Held first** (spec/validity.md §5.2, "no recorded lowering cannot stand beside R"): `sides::held_first` reads every recorded side, roles-model only the trusted ones. They differ where an untrusted record cannot stand beside R. By reading, the trusted ones alone look right for that clause, since an untrusted record says only "not R". To settle it the model must first record untrusted lowerings, and its control `-unapplied` then needs a new world. Low.
- **A link ends once every route refused it** (spec/links.md §2): unbuilt (issues/waits-on-a-designated-node.md).
- **Wanted** (spec/sync-opens.md §4) is answered "with an open on the connection, open at both sides". The code answers by this side's open alone (`Opens::answer_asks`). Asking for the peer's statement too was tried, and an asker that never states the covering point then waits for good. Either the spec states the looser rule, and what it tells a peer whose proof is all the open rests on (a removed holder still in `proven`), or the asker states the point open first.
- Comments in perm `Paths::countered` and engine `sides::record` cite "§5.2 Choosing R"; the rule is §5.2 Recorded side.
