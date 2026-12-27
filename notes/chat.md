# Chat
> Summary: Chat over the `osis` API (libs/chat, the tool `osis-chat`): one thing per chat, a message is one signed fire, the fires are the chat. Why, what is built, where its answers fall short of what people expect, costs, realms, rejected designs.

## Design
- A chat is one thing, with the creating account's home (or whatever the caller names) as mint admin. Participants are its grants. There is no thing per member or per message.
- **A message is a fire of `chat:msg~0`**, a signal (schema/chat.osis). Its author and time come from the signed header. A thing is named on every path a commit states, so the sender is checked: nobody can speak as another.
- **History is kept for good**, and each message may be purged by its author or an admin. So compaction never drops one, and no participant who is not an admin can destroy another's. An admin always can: no setting makes a message undeletable.
- The chat's history setting is written at creation, before anyone is granted.
- A message as its own thing would need a thing per sender that only the sender writes, and a list every participant may edit.

## Product choices
Defaults; most are settings.
- A revoked participant keeps its copy, and others keep its messages.
- New participants see the history. Without it (`Reads::FromNow`) is possible in core and not offered by `osis-chat`.
- An edit is a whole new message replacing the old in place, and purges the old text.
- A deletion leaves a visible "message deleted".
- Blocking is local. Disappearing is a timer per chat, and changing it reaches only later messages.
- **Not promised**: forward secrecy for members, deniability, or that a hostile client forgets.

## As built
### Create
One commit: the record, the setting, name and options, and the reference to it from what is to hold it.
### Participants
Adding is a grant, or a link. Joiners of a link hold through the link's thing, so a kick of one ends the link for those who have not used it: make a new one. Giving joiners grants of their own would not help, as a joiner may keep the secret.
### Message
An id is the fire's `CommitId`; an edited one keeps its original's. A write that does not read as a message shows as unreadable.
### Name
The sender's own word, in each message. What is verified is the tid beside it.
### Read
A timeline watches `on_fire`. `since(cursor)` goes by arrival at this node, so a post made offline still comes after what was already read. It reads the whole history each call.
### Edit
`replace` of one's own message. Under the purge setting the same commit purges the older versions.
### Delete
`purge` of the message, with every version held here.
### After a kick
A message written after its author was revoked is told to its author alone, who may send it again (`osis-chat resend`).

## The osis-chat crate
It holds only what every chat client must do alike, where a mistake would show wrong messages or leave a chat open to erasure: the schema's keys, creation, edit, send with the chat's purge rule, the arrival cursor, and `relay` (a node of another account keeps a chat only with sync on both the chat and each link's thing). Everything else is a plain `osis` call. Do not add wrappers over one call.

`osis-chat` (`cli/chat`, `osis-chat --help`) is the command-line tool over it, with the flags, store, daemon, output and exit codes of `osis` (notes/cli.md). `osis` reads and writes a chat as any other thing.

## Where the answer is not what people want
Check a new arrangement against these.
- **Kick**: a message sent before it that the revoker had not received is lost, unless another writer had. If the participant is added again, what it posted meanwhile appears.
- **Leave**: a modified client can backdate a post before its own leave, until an admin revokes it explicitly.
- **Fake authors**: a hostile participant can make content under made-up accounts. It costs everyone storage until an admin revokes it.
- **Backdating**: a sender can place a message in the past.
- **New node of a kicked participant**: gets nothing, not even its own messages.
- **A blind store** learns the participants (the grants; spec/sync-store.md §2), sizes, times and expiries. It never learns what is said or who wrote it.
- **Deletion**: a modified client can tell that a purged message existed, from whom and when, as its header stays. A disappeared one leaves a header until it is forgotten.
- **Forward secrecy**: someone who recorded a store and later copies one node's keys reads what was deleted. A remedy needs erasable keys per node, against spec/crypto.md §3.
- **Read-only participants** cannot react: use a second chat they may write.
- **1:1 chats**: either side may revoke the other. Two made at once are two chats, which the app may show as one.
- **A new node** cannot stop short of old messages (issues/partial-history-fetch.md).
- **Closed apps** are not woken (issues/push-wake-ups.md).

## Costs
- A message is about 0.5 KB sent and 1.2 KB stored at every node, for good.
- **A kick** sends 2.9 KB per remaining participant, plus 34 B per message the revoked one ever sent. Past about 2 million messages from one participant it cannot be written (issues/removal-list-cost.md). It rebuilds nothing.
- Opening reads every commit (issues/long-aspect-cost.md).
- A flood of ten million messages costs everyone about 5 GB until an admin purges them.

## Left out
Reactions, read markers, typing, attachments, a list of chats. Rejected: a chat as a chain of chats to leave out history.

## Realms
Not designed; a sketch. An organization is a realm (notes/tags.md), a channel is a chat the realm holds write on, and a moderator role is a realm holding admin. Nothing in chat or core prevents that. What it would meet:
- One revoke protects all new content, and each channel changes its keys when next synced. Until that reaches a store, the revoked member can still write junk there.
- Roles only add up, so a mute or a ban from one channel is the app's to honour.
- A member's node takes every other member's evidence and keys once: about 13 MB at 1000 members, over 1 GB at 100,000. Larger realms need readers that place nothing under big units.
- A purge across channels shows private channels' tids.

## Rejected designs
- **Messages held by a thing per member**: any member can edit the list of those things and so remove another's history, and a revoked member's writes there stay valid.
- **Every message added to the chat's list as well**: any member can take any message off it.
- **Messages as map entries on a member's thing**: no admin can erase one message.
- **An hourly chain of content keys**: it gives no forward secrecy, as the first sealed key is in the recording and opens under keys the node keeps.
