# What makes a derived role boxed (TLA+)
> Summary: TLC model of a grant on a derived role made void by its granter's concurrent lowering while its boxes and rotation stand (spec/keys.md §3 Derived and boxed roles). With the rule (a box or a rotation makes the role boxed) the void grantee is rotated out; with boxing by grants alone (a grant without history) or by grants and rotations (a freeze) it keeps a current epoch for good.

`RotBoxed.tla`. D minted with M, one role (read), derived. Through M: m and p, admins of M; m may lower p to writer on M. Outside M: x. p grants x read once: without history (a random read rotation boxing x and M) or a freeze (x and M boxed at the derived epoch). m's lowering, made without seeing the grant, voids it (it needs admin) but not its boxes or rotation (they need write). Writers rotate when due (a current epoch boxes x while x holds no valid grant, or no epoch is current) and by hand up to `MaxHand` times, and re-seal x where its grant is valid; a rotation supersedes every epoch current at its rotator and the derived one, and boxes M, and x where its grant is valid in the rotator's view. `MaxC` bounds commits (a writer whose view still has the grant valid re-seals x after each rotation of the other).

`Rule`: `"box"` (the design: the role is boxed once a box or a rotation applies), `"rot"` (once a rotation applies), `"grant"` (once a grant outside M applies, alone).

Properties, once every commit is delivered and nothing is due or to re-seal: `Gone` (x holds a current epoch only by a valid grant), `Reach` (an epoch is current, so M's holders hold one; x holds one by a valid grant).

## Run
`../run.sh rotboxed`.

| cfg | instance | result | distinct states |
|---|---|---|---|
| `S_box` | the rule, `MaxHand` 2, `MaxC` 6 | pass | 21,134 |
| `E_rot` | a rotation alone: a void freeze | fails `Gone` | |
| `E_grant` | a grant alone: a void grant without history | fails `Gone` | |

Not modelled: write and admin, departures from M after the role is boxed (the boxed role's own rules: its box to M goes stale), compaction.
