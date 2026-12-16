# A path a link key opened, once the key is dropped: untested
> Summary: `paths::open` tries a held link key's epochs (`Core::link_key_epochs`) up a thing's record chain; the paths table reads `State::link_keys` stamped, so dropping the key should decide such an entry again, but no flow makes a split commit that needs the key, so nothing tests it.
> Priority: low
> Tags: engine, tests, keys-rethink

- The route is reached only where `Indexes::secrets` holds nothing for link key L (`open` tries it first), and a node holding L's `secrets.0` state holds L's secrets after its first sync whether it keeps the key or not: dropping the key there moves no path. So the case is a split commit with an entry for L (or a thing under L) held where L's secrets are not yet.
- No flow writes one: link creation and redeem commits are not split, and only a node signing as L writes L's aspects. A redeemer at a two-peer link holds no split commit at all.
- Wanted: a hand-built split commit with an entry for L (L's aspect beside a grant on K, signed as L), held at a node with the key and without L's `secrets.0`; drop the key (`Engine::drop_link_key`, `unfollow_link`); the entry waits, as after a reload.

Not checked since bf9d534d3c.
