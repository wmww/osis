# A signed proof's evidence shows an actor's role history to every peer
> Summary: A node with sync and no more on an actor sends the role commits that judge its path with its proofs, to any peer it connects to: a stranger learns the actor's roster as a follower of its log would.
> Priority: normal
> Tags: security, sync, spec

`Engine::provers` hands `Engine::shown` the grants of each path it proves, and that takes every role commit they name after them. Prove goes before anything is known of the peer. So a blind store's node tells each stranger which devices an account has, whom it removed and when, which spec/sync-opens.md (What a stranger learns) says it does not.

Direction: no evidence in Prove or Proved. A verifier behind on a grant refuses the thing and is then shown what gives the role (§6 Show), by a peer it gives one. With `provers` returning no evidence all of osis-sync's tests pass. What goes with it: the two fields of both messages, `MAX_PROOF_COPIES`, and their lines in spec/sync-opens.md §2 and spec/wire.md §11.2.
