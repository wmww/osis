# A removal's rank reaches grant writes made after it
> Summary: a certificate blob ranks at the least epoch of the giving commits whose evidence holds it (spec/crypto.md §5), and a commit's evidence holds every grant write on its path whatever its order (spec/permissions.md §4), so every later grant write on a removal's path, and its own evidence, goes under the epoch that removal superseded for good: a holder it removed opens them wherever a source serves them past its `until`, against "learns at most one rotation past what it read" (spec/sync-hostile.md).
> Priority: low
> Tags: security, sync, engine

Honest sources serve a removed holder up to its step's end (spec/sync-opens.md §6), so the gap needs a source serving it more: a store that kept the holder's older proof admissible, or one colluding. What it opens is grant writes on the remover's chain (who holds roles through it, and changes to them), never content.

Judging the removal needs the grant writes concurrent with it or before it, not those causally after it at a node that held it. Shapes: rank by the evidence a commit had when it was made (writes its signer had not seen are concurrent; those causally after it are not), or rank a write by the givers it does not descend from.
