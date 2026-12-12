# A writer removed and granted again reads a value its admin does not
> Summary: With the world driver granting removed nodes again, seed 152 of `OSIS_FULL=1` ends with a writer, removed after a write and granted write again after a quiet, reading its own write where the admin reads the value before it. Untraced: which of the two the spec gives is not checked. Seen only through a grant again (a removed node is no holder, so the check compares nothing before it).
> Priority: normal
> Tags: engine, sync, tests

Failing assertion (core/osis/tests/it/world/check.rs:37, from a run of the shrunk script): `convergence: holders of t6VQM3-z0cgX51lwGAQU read w:a.0 unlike: [(0, Some(2)), (2, Some(1))]`.

Shrunk (seed 152, `OSIS_WORLD_SHRINK=1`, 208 candidates): `driver::replay(152, 3, &[Mint(2), Write(2, 0, 0), Mint(1), Share(2, 0, 0, Sync), Mint(2), Share(1, 1, 0, Write), Share(2, 2, 0, Sync), Share(1, 1, 2, Sync), Share(2, 0, 0, Write), Share(2, 2, 1, Read), Remove(2, 2, 1), Restart(2), Remove(2, 2, 0), Write(0, 0, 0), Remove(2, 0, 0), Remove(1, 1, 2), Quiet, Share(2, 0, 0, Write)])`. Thing 0 is node 2's; node 0, granted sync then write, writes (2 over node 2's 1), is removed with no run between, and after the quiet is granted write again. The seed passes with the driver granting no removed node.

Guessed, not traced: node 0's write and its removal are concurrent (no step delivers the write before `Remove`), so the two nodes judge the write against the removal differently, or node 2 never takes it: the grant again makes node 0 a holder, and the check then compares them. The other things and holders of the script (things 1 and 2, node 1, the restart) survived the shrink, so the role of some holder through another thing may matter.

Direction: replay with `OSIS_NODE_TRACE=all`; at the end ask each node why it reads what it reads (`World::why_role`, `lost_body`); decide from spec/validity.md (a removed writer's writes in the removal's window) which value is right, then whether the fault is the engine's judgement at one node or a commit sync never delivers.
