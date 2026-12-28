# An ended link reads as nobody answered
> Summary: Whoever redeems a link that has ended is told, once the time is out, that nobody answered. The peer reached knows that it ended and has no way to say so.
> Priority: low
> Tags: sync, cli

Traced with real daemons: the redeemer seeks the name in the link, is shown the sharer's actor and shows L (or, where the address given names the node root, is shown that alone). L's grant is gone, so nothing is shared, the connection closes quiet, and the redeem waits out its time (`--timeout`, else about an hour). Before a grant went through a thing of the link's, whose end the redeemer read.

The library already has the error (`Osis::redeem`: the link has ended), given where this node reads the target already. Direction: one who proves an actor that had a role on a thing the peer reads, and has none now, is told what ended it (spec/sync-opens.md, Ended): then `Engine::link_ended` answers. If that does not cover a stranger, it takes a message of its own.
