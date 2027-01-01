# A dialer that seeks every name it knows tells of its other actors
> Summary: Where no name is known with the key dialed, and on the LAN, a dialer seeks every name it knows. A listener recognises its own among them, so one that has two sees that whoever it is then shown knows both: two actors of the dialer are one node's. And whoever knows a name is found by it at any key.
> Priority: normal
> Tags: security, sync, spec

Both by reading, not run.
- **Two names sought on one connection.** F1 and F2 are of one listener, I1 and I2 of one dialer, I1 a contact of F1 alone and I2 of F2 alone. The dialer finds the listener on the LAN, seeks both names and shows I1: the listener knows that I1's node has I2 too. With a name known for the key one is sought alone, so nothing is told (spec/sync-opens.md §2 Exchange, 1).
- **A name proves no key.** A contact of F1 knows F1's name. On the LAN it can answer to it with a proof of its own actor. The dialer then takes it for that name's actor (`Opens::met`), shows it whom a link or locator names there, and looks for F1 no more while it stays.

Direction: on the LAN seek on one connection only names that one own actor knows, and take a name as found at another key than it is known with only where its actor is the one found there before, or the one that gave the name.
