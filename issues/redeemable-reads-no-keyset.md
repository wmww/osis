# A redeem refused for K's keyset waits for its follow time
> Summary: `Engine::redeemable` says it checks that K's keyset is held but reads only the rosters, so a share redeem tried before K's keyset arrives is refused and not tried again until the follow time ends it.
> Priority: normal
> Tags: engine, sync

`redeem::link_stage` turns `Ready` once K is on the target's roster and L on K's (`redeemable`); the write then refuses (`isolate`, `None`) when K's secrets are not held yet. `ready` is settled again only when what `link_stage` read moves, and it never read K's keyset, so the keyset arriving wakes nothing: the redeem gives up at `follow_link_ms`. Cause guessed from the code, not replayed. Direction: `redeemable` reads whether K's current secrets for L's role are held (a memo read, so their arrival makes the stage due); a test redeems before K's keyset arrives and sees it join once it does.
