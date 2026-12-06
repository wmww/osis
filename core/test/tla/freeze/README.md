# The freezing grant (TLA+)
> Summary: TLC model of the grant that makes a role of a thing minted with M boxed (spec/crypto.md §4 Derived epochs, Freezing) against a random thing: a sync-only granter, concurrent freezes at two epochs of M, a hostile reader's junk freeze, M closing. Properties say what a grant gives without a writer acting; controls weaken one rule each.

`Freeze.tla`; the design is notes/epoch-derivation.md. One sync role (read moves with it). Through M: readers r1, r2 and sync-only p (may-grant), writer m (rotates D, re-seals). Outside M: g1, g2 granted by r1, r2 or p; h by g1. A frozen epoch is the derivation at an epoch of M; a hostile r1 (`Junk`) freezes a secret of its choice with a junk box to M and junk step keys. A grant may be blind (written without knowing an earlier freeze, at a lagging view of M). Claims are found only under a published step key.

Rules (TRUE the design but `FrozenByRecord`): `Steps` (a sync epoch's step keys are those the readers writing claims at it publish; control: one, in the keyset its maker writes), `AllFreezes` (control: the first frozen keyset by key order counts), `FrozenByRecord` (control: a frozen epoch is current only while D's record grant stands). `World` "rnd" is the baseline: D random, boxed to M, from genesis.

Properties: `NoRefuse` (whoever may grant can), `HeldNoWriter` (no writer acting, a grantee boxed by its grant holds a current epoch), `ReaderClaims` (no writer acting, an honest reader's grantee finds its claim), `Reach` (writer duties done while a writer stands: every grantee finds its claim, every reader through M holds a current epoch). `MSideHeld` is a probe.

## Run
`../run.sh freeze`.

| cfg | instance | result | distinct states |
|---|---|---|---|
| `C_der`, `C_derw` | derived D, junk on; with and without a writer | pass | 4,600; 388 |
| `C_rnd`, `C_rndw` | random D | pass | 656; 96 |
| `E_key` | `Steps` off: p cannot write the frozen keyset's step key | fails `NoRefuse` | |
| `E_junkkey` | `Steps` off: r1's junk step key, then g1 grants h | fails `ReaderClaims` | |
| `E_first` | `AllFreezes` off: g2's freeze at M's newer epoch loses | fails `HeldNoWriter` | |
| `E_record` | `FrozenByRecord`: M closes, g1 holds nothing | fails `HeldNoWriter` | |
| `P_junk` | r1's junk freeze, no writer | fails `MSideHeld` (expected) | |

`P_junk` is the residual: a junk freeze leaves the nodes through M without a current secret until a writer rotates (orphaned, spec/crypto.md §4 Encrypting under). A may-grant reader stalls a random thing the same way (a grantee of its own leaves by itself: an uncovered departure blocks every node that may not rotate), and no rule can tell a junk frozen secret from the derivation without M's secret.

Not modelled: read apart from sync, floors, forks of D other than freezes, writes.
