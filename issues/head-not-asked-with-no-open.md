# A holder behind a source that shows none of its epochs never asks its head
> Summary: A node asks a peer Head of P only where its open toward it stands outdated, it tests a claim key of P or it holds no head of P (spec/sync-opens.md §5 Testing). One reading P at a head its own secrets derive tests no claim key; toward a peer that holds none of its epochs (a store or reader granted after them) it holds no open either, so it never asks, the peer's HeadMoved included, and never computes the claim key at the peer's head that would open P. Modelled (`OVC_askclaims`); not reproduced in a test.
> Priority: normal
> Tags: sync, spec

The rule predates opens as a verdict (the same gate, then on "a test sending no Hit"). The verdict's design asks wherever the open is not whole, closed included (notes/opens-verdict-design.md, The verdict: Head asked), which passes in the same world (`OV_behind`, core/test/tla/opens/README.md); the build kept the gate (As built).

Case: B reads P at epoch 1 and misses a rotation that boxes it. Its only peer K was granted at epoch 2 and holds no epoch 1 secret, so K's filter shows nothing B tests. K answers B Head (B's proven role) and tells it HeadMoved at the take; B re-marks P, tests, Hits nothing, and `ask_head_where_due` returns: B holds a head, tests no claim key (`Engine::read_credentials_now` computes claim keys only at head sync epochs no held secret derives, and at heard heads), and holds no open. B stays at epoch 1 until it meets a peer holding that epoch.

Why not the design's rule as it stands: Head names P (spec/sync-opens.md Properties), so asking every peer at each change of P tells each which things this node follows, and costs a Head per peer per change. A node with no head or testing a claim key does that already.

Direction: Head is also owed to a peer that told this side HeadMoved of P, until asked: the peer named P first, and it is one Head per HeadMoved. Kept by the connection alone it fails where the connection is lost between the HeadMoved and the ask (`OVC_askmoved`: the peer's `acked_pos` is past the move by then, so it tells nothing again): the debt has to be the record's (a row), or the peer's HeadMoved has to stay owed until this side's Head arrives.
