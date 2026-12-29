# Chat
> Summary: Chat over the `osis` API (libs/chat, the tool `osis-chat`): one thing per chat, a message is one signed fire. Why, product choices, where its answers fall short of what people expect, costs, realms, rejected designs.

## Design
- A chat is one thing, minted with an actor (an account's, or a realm's) and held by that one's home. Participants are its grants. There is no thing per member or per message.
- **A message is a fire of `chat:msg~0`**, a signal (schema/chat.osis). Its author and time come from the signed header: nobody can speak as another. The name in each message is the sender's own word; what is verified is the tid beside it. Where several take part as one actor, that is the sender to everybody, and `Stamp::behind` tells who wrote it to those behind it alone.
- **History is kept for good**, and each message may be purged by its author or an admin. So no participant who is not an admin can destroy another's. An admin always can: no setting makes a message undeletable.

## Product choices
Defaults; most are settings.
- A revoked participant keeps its copy, and others keep its messages. New participants see the history.
- An edit is a whole new message replacing the old in place, and purges the old text. A deletion leaves a visible "message deleted".
- Blocking is local. Disappearing is a timer per chat, and changing it reaches only later messages.
- **Not promised**: forward secrecy for members, deniability, or that a hostile client forgets.

## As built
### Create
One commit: the record, the setting (before anyone is granted), name and options, and the reference to it from what is to hold it.
### Participants
Adding is a grant, or a link. Whoever joins by a link has a grant of their own. A kick of one ends the link they joined by, as they may have kept it: make a new one. Its other joiners stay.
### Message
An ID is the fire's `CommitId`; an edited one keeps its original's. A write that does not read as a message shows as unreadable.
### Read
A timeline watches `on_fire`. `since(cursor)` goes by arrival at this node, so a post made offline still comes after what was already read. It reads the whole history each call.
### Edit
`replace` of one's own message; a delete is a `purge` with every version held here.
### After a kick
A message written after its author was revoked is told to its author alone, who may send it again (`osis-chat resend`).

## The osis-chat crate
It holds only what every chat client must do alike, where a mistake would show wrong messages or leave a chat open to erasure: the schema's keys, creation, edit, send with the chat's purge rule, and the arrival cursor. A server carries a chat unread: its node's actor is granted sync (`osis-chat add NODE --role sync`) and it redeems the chat's locator as that one (`osis link redeem --in root`). Granted by its account, it is not found by its address (the whole recipe: notes/dogfood.md). Do not add wrappers over one call. `osis-chat` (`cli/chat`) is the command-line tool over it, with the flags, store, daemon, output and exit codes of `osis` (notes/cli.md).

## Where the answer is not what people want
Check a new arrangement against these.
- **Kick**: a message sent before it that the revoker had not received is lost, unless another writer had. If the participant is added again, what it posted meanwhile appears.
- **Leave**: a modified client can backdate a post before its own leave, until an admin revokes it explicitly.
- **Fake authors**: a hostile participant can make content under made-up accounts, until an admin revokes it. **Backdating**: a sender can place a message in the past.
- **New node of a kicked participant**: gets nothing, not even its own messages.
- **A blind store** learns the participants, sizes, times and expiries. It never learns what is said. It sees which participant's keys stamped an entry, never which of their nodes.
- **Deletion**: a modified client can tell that a purged message existed, from whom and when, as its header stays.
- **Forward secrecy**: someone who recorded a store and later copies one node's keys reads what was deleted.
- **Read-only participants** cannot react: use a second chat they may write.
- **1:1 chats**: either side may revoke the other. Two made at once are two chats, which the app may show as one.
- A new node cannot stop short of old messages (issues/partial-history-fetch.md). Closed apps are not woken (issues/push-wake-ups.md).

## Costs
- A message is about 4 KB sent and stored at every node, for good, nearly all of it signature (notes/thing-cost.md).
- **A kick** sends 2.9 KB per remaining participant, plus 34 B per message the revoked one ever sent (issues/revoke-list-cost.md).
- Opening reads every commit (issues/long-aspect-cost.md).

## Realms
Not designed; a sketch. An organization is a realm (notes/tags.md), a channel is a chat its actor has write on, and a moderator role is a realm whose actor has admin. Nothing in chat or core prevents that. What it would meet:
- One revoke replaces the realm's keys at once, and each channel changes its own when next written.
- To everybody outside, the members are one sender, and any of them may edit or delete what another sent as the realm.
- Roles only add up, so a mute or a ban from one channel is the app's to honour.
- A member's node takes every other member's evidence and keys once: about 13 MB at 1000 members, over 1 GB at 100,000. Larger realms need readers that place nothing under big units.
- A purge across channels shows private channels' tids.

## Rejected designs
- **A thing per member or per message**: whoever may edit the list of those things removes another's history. **Messages as map entries on a member's thing**: no admin can erase one message.
- **An hourly chain of content keys**: no forward secrecy, as the first seal is in the recording and opens under keys the node keeps.
- **A chat as a chain of chats** to leave out history.
