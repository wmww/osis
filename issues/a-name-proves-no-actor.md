# Whoever knows a name can be found by it
> Summary: A node name says nothing a dialer can check of whose it is. So whoever knows the name of a contact's node can answer to it, with a proof of its own actor, and is taken for that node while it stays connected.
> Priority: normal
> Tags: security, sync, engine, spec

By reading, not run. F1's name is known to all who read a `dial.0` it is in. One of them is dialed for it in two ways: it writes an entry of that name with its own key on a thing the dialer reads, or it announces F1's node's tag on the LAN (spec/sync-transport.md §4).
- The dialer takes it for that name's actor (`Opens::met`) and looks for F1 no more while it stays.
- Where a link or locator names F1's node, it is shown L, or the actor that follows the locator: it learns of somebody it is not to know.

Direction: a name is known with its actor. An entry has one, the actor that wrote it; a link's or locator's peer would name it. A dialer then looks for the pair, and takes nobody else there. `Engine::dial_peers` and the link format would carry it, and `met` goes.
