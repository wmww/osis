# Several authors in one commit
> Summary: A commit has one author, and `Osis::write` refuses a write that needs several actors, where vision lets each delta have its own. Designed on paper with path keys, not built.
> Priority: normal
> Tags: commit, perm, engine, sync, api, spec

vision/abstract-model.md and vision/crypto.md (Commit) ask for it. The format, how each signature is judged, and what joins two actors: notes/studies/path-keys.md, Several authors. The header changes once, with path keys (issues/path-keys.md).

osis-perm judges each part by itself already. To build: the header and signatures, whose signature was checked kept per commit and author with a good copy fetched for a bad one, blobs per author at blind stores, and the write API, which should not mix a person's identities unless told to.

**What it costs an app today.** A thing minted with a team's actor has to be held in the same write by something that actor writes, and it writes nothing at first. So whoever shares several things under one actor makes the team's thing, its actor, a second thing minted with that actor and held from a node root, and the hold of that from the team, in four commits (the `osis` crate's documentation, Sharing; `osis_account::Realm::make`). With several authors in one commit an item is minted for the team and held from the list itself, in one write.
