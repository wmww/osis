# A departed party reads later role parts
> Summary: A commit giving read epochs (rotation, grant, re-seal) is wrapped under an epoch they supersede, so a party removed at epoch e opens their role parts (who was granted, keysets, box keys; never a box or content) while it still opens S at a peer lacking S's step for e. Tess: a violation of the strict model, accepted for shipping; take any fix that adds no complexity or other tradeoff.
> Priority: low
> Tags: security, crypto, engine, sync

**Decided (Tess):** a violation of the strict model, not to be acted on before shipping; fix it if a way comes up with no added complexity or other tradeoff. In practice a lag or ordering effect: with everyone online and an admin removing, the step for e is issued at once and registered at each store as the rotation reaches it, and a peer holding the step serves the removed party's older credential only up to that step's end (spec/sync-opens.md §4 One open rule), so it fetches nothing later; it shows only through a store behind the step, a rotation by a writer (no step until an admin acts), or a grant made before the step spreads.

## The leak
Role parts of commits giving e (spec/crypto.md §5, Who wraps under what, the exception): wrapped under the epoch e supersedes, whose roles secret X still holds, until S's step for e reaches the peers X uses (admin-only, so after a writer's removal until an admin next writes). Smallest: X removed from S at the rotation minting e; Y grants Z read on S; X opens the grant's role parts (Z's name, the box keys). The wrap exists because a recipient may hold only an older epoch and have no other way to be told.

The fresh deposit seed in a rotation's `keys.0` is no leak of its own: a deposit is signed with the key a thing's deposit seed derives (spec/sync-deposits.md §1), and the seed rides in the thing's current `keys.0` commits, which every holder of its public key record holds by design; a removed party holding it can do what any such party can (spec/sync-hostile.md §2: anyone able to deposit can fill the deposit budget).

## What closing needs
A recipient lacking e learns e only from its box, which sits in `secrets.0` inside the role section inside the blob whose key is in the wrap. So the wrap and that section must open with something every such recipient holds before it holds e, and the only thing they hold that X does not is their own KEM key. Candidates:
- *Plain rule plus sealed delivery* (wrap under e; recipients lacking e take their box by a sealed message): at a rotation every holder lacks e, so every rotation becomes one sealed delivery per holder, and core delivers nothing to a holder outside the thing (notes/key-holding.md).
- *Role parts under the new epoch, boxes outside* (`secrets.0` under the superseded roles secret, `roles.0` and `keys.0` under the new one): hides who was granted and the keysets, not the box keys; a shrink, not a close, and a section class every reader and copy path must know.
- *Per-holder KEM wrap* of the blob key outside the blob: by holder tid it shows X who was boxed; anonymous, it needs trial decapsulation of every box by every recipient (O(holders²) per rotation).
- *Wrap derived from e's secret*: the same chicken-and-egg, resolved only by one of the above.

Any design where a recipient lacking e finds its box without X learning that it was boxed needs anonymous per-holder delivery and trial decryption: judged too costly to close it now.
