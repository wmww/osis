# A row damaged on disk can close the node at every open
> Summary: A store read that fails in the work after a commit closes the node. A row damaged for good that this work reads each time closes it again after each open. Read from code; no peer can cause it.
> Priority: low
> Tags: engine, store

`Engine::after_commit`; notes/local-store.md, Failed reads. Direction: say first what a node does with a damaged row (tell it, and refuse what reads it).

Also owed: no test fails a read under the client port (`clients` in core/osis/src/port/serve.rs): the store's cache answers before the disk does.
