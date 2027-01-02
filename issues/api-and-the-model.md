# What the API has and the model does not
> Summary: Seven acts or nouns of the public API that vision/abstract-model.md lacks or has otherwise, met while deriving the API from it (notes/api.md, The listing). Each is a question for Tess.
> Priority: normal
> Tags: api, tess-call

1. **Replacing a message.** The model has edits of values and fires of signals, and no edit of a fire. `replace` lets a sender correct a message, and everybody then sees the new text in the old one's place. Without it each app links a correction to its original by itself, and must search for corrections to show one old message. Should the model have it?
2. **Destroying a thing.** In the model a thing goes from a node when nothing there holds it. `destroy` lets an admin end it for everybody, for good. A thing with an expiry ends so too, and that the model lacks as well.
3. **Clients.** A program that uses a node from elsewhere, holds no data, and is an actor of its own. The model speaks of nodes alone.
4. **Keeping a copy after a revoke.** A thing's setting, or its revoker, may let somebody put out keep what they could read, read-only. The model only says that osis cannot stop an altered node from doing so.
5. **Giving a role to an actor by its ID alone.** Vision asks for no more than that: a grant needs no role on the actor, and anybody who has the ID may sync its keys (vision/permissions.md, Privacy). As built the actor has to be met first, by a link or by a thing both read (`UnknownActor`, `knows`), since a peer asked for an actor it does not share answers as if it held none: else it would show whom it deals with (spec/sync-opens.md §4). Which of the two gives way?
6. **A new address for a node** (`rotate_peer_address`). Whoever has a node's address can look for it on the network until the node changes its key. A user may want that after a falling-out. Should it stay a call, or be something the node root holds, so that writing it is how it changes? Or should it go?
7. **Who is behind an actor.** A thing's grants name actors. An actor may be a team, and whoever may read the team's thing may see who is in it. But nothing leads from the actor to that thing, so to answer "who can see this?" the app asks every tag it holds which actors it has, and says "someone" for a team kept elsewhere. Should a node that reads the thing be able to go from the actor to it? It would tell nobody anything new.

A user's own write that counts nowhere: issues/unsent-writes-of-one-put-back.md.
