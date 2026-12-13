# A unit read outside the node closure may show content that pends whole and goes each pass
> Summary: A thing the sync set follows outside the node closure (a wanted thing a peer found, a locator's target) is synced read once its record and a read secret of it are held, so its content opens, pends whole for the thing's entry and, the minting held, has no carrier: it goes at the grace's end. Unchecked whether it is then fetched or opened again each pass while the thing stays out (`UJC_part_only` fails `Quiet` where it is).
> Priority: low
> Tags: engine, sync

Cause guessed, by reading: `Engine::thing_holdings` holds a followed thing outside the closure read where a read secret of it is held (only a found thing with no record held, or one with no read secret, is a stub). Content on it waits `Outside` (`needed::applies_on` reads the node closure), and with its minting held `Carried::Outside` drops it at the grace's end, whatever entry carries its commit (the same as `needed::uncarried` did before carriers per part). A commit whose every held part is there is forgotten whole, so nothing keeps its blob known.

Bounded while redemption brings the thing in within the passes in flight (the strong the redeemer writes). Unchecked: a redemption that stalls with the unit read. Check: a probe holding a locator's target read and outside, counting fetches and examinations of its content across passes. Direction if it storms: sync a followed thing outside the closure as a stub until it enters (its content serves nothing there), not keep the copy.
