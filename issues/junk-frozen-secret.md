# A junk frozen secret strands the nodes through M until a writer rotates
> Summary: The freezing grant's frozen secret is the one epoch secret a non-writer picks; only nodes holding the epoch of M it names can tell it from the derivation. A reader with may-grant that freezes a secret of its choosing and boxes M junk leaves every node through M with no current secret (orphaned, spec/crypto.md §4 Encrypting under) until a writer rotates: they read nothing written under it meanwhile. On a random thing such a reader stalls encrypting (a grantee of its own leaving by itself) but not reading. A difference between derived and boxed roles; no check closes it without M's secret.
> Priority: low
> Tags: keys, crypto, security, spec, tess-call

## Scenario
D minted with M, read derived. R, a reader of M with may-grant, grants g read on D: its frozen keyset names an epoch e' whose secret s' it picked, boxes g s' and M junk. Every node counts e' current (a frozen keyset is judged by its commit alone); the nodes through M derive the real epoch, which is not current (a derived epoch of a boxed role is current only where frozen), and hold no secret of e'. Writers find e' orphaned and rotate at their next pass; until then readers through M read nothing g writes. Model: core/test/tla/freeze `P_junk`.

## Why it stays
- g cannot check s': only a holder of M's named epoch derives the secret, and a public derivation that would let anyone check it gives a frozen epoch's readers outside M the parent secret (notes/epoch-derivation.md, What cannot be had).
- The nodes through M can tell, but every rule they could follow on finding it (count e' not current, re-seal at the derivation) still needs a writer to make an epoch every holder counts.

## For Tess
Whether this stays as the one bounded difference, or a reader's first share of a derived role waits for a writer (another difference: on a random thing it does not wait).
