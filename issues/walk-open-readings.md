# Open questions in the role walk
> Summary: Three rules of the walk (notes/perm-paths.md; items 1, 3 and 4) that are not settled: which lowerings to test for forks, a list naming a snapshot the node lacks, and a write that applies nowhere deciding between two removals.
> Priority: normal
> Tags: perm, spec, tess-call

1. **Which lowerings a node tests for forks.** Testing one costs a walk with it trusted, so k candidates cost k walks per change. (a) When to compute is left to the node. (b) Test only lowerings without a verdict, or whose drops removed another lowering or the grant one applied under. (c) Compute when a thing's roles are shown: a fork nobody looks at goes unreported, against spec/validity.md §5.1. To settle: run (b) in the model with the full rule as control.
3. **A list naming a snapshot the node does not hold.** Only the snapshot says which writes it carries, so a node holding a removed write and the removal, but not the snapshot, reads the write as cut. (a) Lists name through held snapshots only, as now; where the snapshot is forgotten everywhere the write stays cut, though a later snapshot still shows its effect. (b) The snapshot becomes evidence and must be kept. (c) The list names the carried commits too, and grows. roles-model knows every snapshot everywhere, so it has to be changed to test (a) or (b).
4. **A write that applies nowhere decides a removal.** The walk judges each lowering once, when it first reaches it. A write that let it be reached can later undo itself, and the verdict stands.
   - Among parties that all held their role this decides between admins with no fork shown. The smallest case is a ring: A removes B, B removes C, C removes A, none listing the removal it cuts. No outcome fits the list rule, and dates decide. So a fork is not only a pair.
   - In about one world in a million it lets a party that never rightly held the role change the outcome, against "no gain by a fork". Hand world: roles-model `repro_an_idle_write_with_no_right_decides_nothing`, ignored on this issue. (N6 is admin by Z's grant, changes H's admin and back; H removes Z, so N6 never held its role. With those idle writes held, Z's later removal of N6 gets no verdict; without them it applies.)
   - Every walk tried that can take a verdict back fails worse (notes/reference-models.md, paths 16).

**For Tess** (4): accept it and restate that promise, or keep looking?
