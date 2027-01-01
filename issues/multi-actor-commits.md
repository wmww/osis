# Several authors in one commit
> Summary: A commit has one author, and `Osis::write` refuses a write that needs several actors, where vision lets each delta have its own. Designed on paper with path keys, not built.
> Priority: normal
> Tags: commit, perm, engine, sync, api, spec

vision/abstract-model.md and vision/crypto.md (Commit) ask for it. The format, how each signature is judged, and what joins two actors: notes/studies/path-keys.md, Several authors. The header changes once, with path keys (issues/path-keys.md).

osis-perm judges each part by itself already. To build: the header and signatures, whose signature was checked kept per commit and author with a good copy fetched for a bad one, blobs per author at blind stores, and the write API, which should not mix a person's identities unless told to.
