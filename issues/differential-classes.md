# An engine fault the retired random tests found, untraced
> Summary: An engine "Corrupt" seen once at the end of a history.
> Priority: normal
> Tags: engine, tests

**Corrupt.** "a verified delta failed to decode again", decoding a stored streamed delta (`apply::atomic::stream_stored`), with store faults on all three nodes. Not seen since 78d1462a33.

Not checked since 41c18af109.
