# Opening costs grow with every epoch both sides hold
> Summary: Each side of a connection shows and tests a proof for every sync and read epoch of a thing it holds, so two holders of e epochs exchange 4e hits at first contact, keep 2e proofs, and scan them at every judgement of the open. Older proofs may decide nothing.
> Priority: normal
> Tags: sync

Counted with two scripted readers (core/sync/tests/it/opens.rs): 4, 20, 68 and 260 hits with 0, 4, 16 and 64 older epochs. Epochs grow by one per removal, and holders keep them.

To check: what supersedes a newer epoch is among what supersedes an older one of the same line. So with a newer one of its class proven, an older proof would add only the rotations between, which a holder of the newer can get anyway.

If so: a credential is owed a hit only while no proven one of its class supersedes it, and only the newest proofs are kept. Classes stay apart (a reader lowered to sync), as do the sides of a fork and claim keys. Check against every rule in notes/sync-opens.md, with a holder that dropped its newest epoch. Short of that, index `Adm::holds` by credential.
