# Acting through a grant made on the other side
> Summary: On the side that defeats it, a grant made on one side gives its holder X the role and no keys, yet X's role still lets it rotate (forcing a rotation) and grant a third party Z, whom that side's re-sealers then seal with history. The transitive keys rule closing both is to model and build.
> Priority: normal
> Tags: engine, keys, security

The two cases, the candidate rule (a grant write is taken in for keys only where the grant writes along its stated path are; a rotation, box or re-seal through a grant with none taken in waits) and what it needs first (a ForkGrant run of a grant through the forked holder's grant on the other side): notes/forks-principle.md, Build plan. Next: model it with ForkGrant, then build. Nothing is built for it; the code today is `members::seal_role` and `write_taken`.
