# A thing made an actor and un-made goes back to derived
> Summary: `rotation::role_boxed` boxes every role of an actor, but reads `is_actor` as it stands now: a thing minted with a mint admin, made an actor and then un-made, has its roles derived again, though spec/crypto.md §4 (Derived and boxed roles) says boxed stays boxed; its random epochs then sit in a derived role (`rotation_due` asks none of it).
> Priority: low
> Tags: engine, spec

No leak found: a removed party of the mint admin opened nothing written after its removal in a probe. Either the actor history counts (boxed once it was an actor) or the spec's stickiness names only grants; decide which and make code and spec agree.
