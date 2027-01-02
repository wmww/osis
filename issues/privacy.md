# Who learns a node's network address
> Summary: Any positive act toward a node shows it this node's IP address, and a profile lists the addresses of a person's nodes to whoever reads it. Nothing to build until Tess asks; one default is hers to choose.
> Priority: low
> Tags: transport, sync, security, tess-call

What is consent to show an address: spec/sync-transport.md §3. Who learns one beside those dealt with:
- Whoever holds a locator of a public thing, or reads a profile that lists a node.
- Whoever knows a node's dialable key (its contacts, whoever followed its links, its relays) can tell that it is on the same LAN, without dialing it. A secret beside the key, in `dial.0` and links alone, would shut out those who only dialed it.
- No message says that two actors are one node's, but the address is the same for both.

**For Tess**: each node keeps its addresses on its account and on the account's profile, and links carry them and the relays. Should a user choose which nodes a profile lists, or should it list none unless asked to?
