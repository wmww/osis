# What a node dials: addresses that lead nowhere or at a victim
> Summary: A node takes every address others list. So a hostile writer of a dial list can aim every reader at one address, and a peer that takes connections and answers nothing is proved to again and again.
> Priority: normal
> Tags: sync, transport, security

- **No limit on others' entries**: `Engine::dial_peers` takes all of `dial.0` on what the node reads. Listing many keys at one address makes every reader dial it; listing another node's key at many addresses makes readers dial them all, up to `max_peers` at once, each for up to `DIAL_TIMEOUT_MS`. One key's addresses hold no slot another due key needs (`Dials::yields`), but many keys do: due keys take turns, each up to `DIAL_TIMEOUT_MS`. Missing: a rule for which candidates are worth dialing.
- **LAN addresses of known nodes that left are still dialed**, each once a pause, until `DISCOVERED_KEEP` later ones were heard.
- **Proved to for nothing**: a peer that takes every connection and answers nothing is dialed again each `REDIAL_MS` once the stall closes it, and sent this node's proofs, 13 KB against the 55 bytes of its Hello: 36 MB a day each. osis-sync's `bent::one_bend_plain` and `two_bends_plain` allow this case (`Part::Stranger` with `Lie::Hold`) 6 times what honest nodes send, where all others get 3. It takes about 5.5, so one of these failing by a little is this fault. Missing: a wait that grows with each connection the peer let stall before it proved anything.
