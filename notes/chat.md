# Chat
> Summary: Chat over the `osis` API (libs/chat, the tool `osis-chat`): one thing per chat, a message is one signed fire. Why, product choices, how an agent uses the tool, where its answers fall short of what people expect, costs, realms, what was turned down.

## Design
- A chat is one thing, minted with an actor (an account's, or a realm's) and held by that one's home. Participants are its grants. There is no thing per member or per message.
- **A message is a fire of `chat:msg~0`**, a signal (schema/chat.osis). Its author and time come from the signed header: nobody can speak as another. The name in each message is the sender's own word; what is verified is the tid beside it. Where several take part as one actor, that is the sender to everybody, and `Commit::behind` tells who wrote it to those behind it alone.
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
Adding is a grant, or a link. `osis-chat join` ends once the chat's settings are here, so that the next command can read and post. Whoever joins by a link has a grant of their own. A kick of one, or a lowering below what the link gives, ends the link they joined by, as they may have kept it: make a new one. Its other joiners stay.
### Message
An ID is the fire's `CommitId`; an edited one keeps its original's. A write that does not read as a message shows as unreadable.
### Read
A timeline is a page of history through a watch. **What is new** is what was not shown yet (`unseen`, `seen`): when a message got here is this node's accident and nothing tells it, so the tool remembers what it has shown, in `chat:seen.0` on the node root, by each message's place and newest edit. So a post made offline comes as new whenever it arrives, and an edited message again; a deletion does not. It is bounded to the newest 512 shown of a chat: one that arrives behind all of those is not told as new. All who use one store share it.
### Edit
`replace` of one's own message; a delete is a `purge` with every version held here.
### After a kick
A message written after its author was revoked shows nowhere. A notification tells its author that a write counts no more; its text cannot be read again.

## The osis-chat crate
It holds only what every chat client must do alike, where a mistake would show wrong messages or leave a chat open to erasure: the schema's keys, creation, edit, send with the chat's purge rule, and what was shown. A server carries a chat unread: notes/accounts.md, A server. Do not add wrappers over one call. `osis-chat` (`cli/chat`) is the command-line tool over it, with the flags, store, daemon, output and exit codes of `osis` (notes/cli.md).

**For an agent**:
- **Post**: `OSIS_CHAT_NAME=me osis-chat post $C --subject 'subject' 'markdown, @FILE or -'`. The name is per post.
- **Read**: `osis-chat --json read $C --new` gives what it has not given yet, posts made offline too. With `more` on the last line, read again. One reader per store: what one was given is new to no other.
- **Listen**: `osis-chat --json --timeout 0 watch $C --new --count 1` waits for the next such message and gives it. Your own posts come too.

`tools/dogfood-member.sh` sets up a channel between machines over a shared node (its header has the steps). None runs now, and nothing tests the script as a whole. Builds are not compatible, so an update is new stores and a new channel. Keep addresses, links, locators and tids out of the repo: they are what somebody needs to join.

## Where the answer is not what people want
Check a new arrangement against these.
- **Kick**: a message sent before it that the revoker had not received is lost, unless another writer had. If the participant is added again, what it posted meanwhile does not come back: a new grant brings back nothing.
- **Leave**: a modified client can backdate a post before its own leave, until an admin revokes it explicitly.
- **Fake authors**: whoever has a link's text can let in any number of actors of their own, until the link is ended. A participant without a link lets in nobody. **Backdating**: a sender can place a message in the past.
- **New node of a kicked participant**: gets nothing, not even its own messages.
- **A blind store** learns the participants, sizes, times and expiries. It never learns what is said. It sees which participant's keys stamped an entry, never which of their nodes.
- **Deletion**: a modified client can tell that a purged message existed, from whom and when, as its header stays.
- **Forward secrecy**: someone who recorded a store and later copies one node's keys reads what was deleted.
- **Read-only participants** cannot react: use a second chat they may write.
- **1:1 chats**: either side may revoke the other. Two made at once are two chats, which the app may show as one.
- A new node fetches every old message; it cannot stop short. Closed apps are not woken (issues/push-wake-ups.md).

## Costs
- A message is about 8 KB sent and stored at every node, for good, nearly all of it two signatures (notes/thing-cost.md).
- **A kick** sends each remaining participant a seal for every other, over 1 KB each, plus 34 B per message the revoked one ever sent (issues/revoke-list-cost.md).
- Opening reads every commit (issues/memory-per-commit.md).

## Realms
An organization is a realm (notes/tags.md), a channel a chat its actor has write on, a moderator role a realm whose actor has admin. Not designed. What it would meet: to everybody outside the members are one sender, and any of them may edit or delete what another sent as the realm; a mute or a ban from one channel is the app's to honour; and a member's node takes the grant and the keys of every other member once, about 13 MB at 1000 members (an estimate).

## Rejected designs
- **A thing per member or per message**: whoever may edit the list of those things removes another's history. **Messages as map entries on a member's thing**: no admin can erase one message.
- **An hourly chain of content keys**: no forward secrecy, as the first seal is in the recording and opens under keys the node keeps.
- **A chat as a chain of chats** to leave out history.
