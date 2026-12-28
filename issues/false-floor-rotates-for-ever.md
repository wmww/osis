# A false floor above every key may have a thing rotated without end
> Summary: spec/keys.md does not say whether the cap on an actor's floor counts the key being made. Read the one way, a hostile grant stating a floor above every key's makes each new key due for the next rotation.
> Priority: normal
> Tags: keys, spec, security

Found by reading spec/keys.md §8 (an actor's floor counts as no more than the greatest `n` of a current key) with §4 Due (a key whose floor is below that of a reading actor). If a builder's cap leaves the new key out, the floor always stays one ahead. What osis-keys does is not checked.

First step: a grant with a floor of 2^40 in the table `what_makes_a_rotation_due` (osis-keys), then one sentence in §8.
