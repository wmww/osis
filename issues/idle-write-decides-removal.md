# An idle write can decide a removal
> Summary: Because the walk judges each lowering once (notes/write-path.md, W1-W8), a write that applies nowhere in the end can still decide a fight among admins, unshown (accepted, counted), and in rare `tiny` worlds an idle write of a party that held its role in no reading decides whether a removal applies, against "no gain by a party that never legitimately held the role".
> Priority: low
> Tags: perm, tess-call

**What happens.** A verdict given when a pass first reaches a lowering stands for good. A write that let the pass reach it with its role can end up applying nowhere (its own drops undo it), and still the verdict stands. Among parties that each held the role at their write this decides a fight with no dispute shown, even with honest lists and honest writers (notes/reference-models.md, paths 34 to 36). The required properties still hold.

**The failing case** (paths 49): N6, admin by Z's grant, sets H's admin to end and then makes it standing again; H removes Z, which drops Z's grant, so N6 never held its role and neither write applies. Held, the second write gives H its right in the first pass, so Z's later removal of N6 is reached without its role and gets no verdict; without it, Z's removal of N6 is judged applied and that verdict stands. Hand world: roles-model `repro_an_idle_write_with_no_right_decides_nothing`; gate `illegit gains N` fails in about 1 of 1,000,000 `tiny` worlds.

**Options.** Accept it as the idle-write class and restate the property; or find a walk rule that closes it. Showing it as a dispute would need a candidate whose trust undoes a later counter-lowering holding its role by a re-grant, which seeds (writes before the trusted write) cannot do. Every non-monotone walk tried fails worse (paths 16).
