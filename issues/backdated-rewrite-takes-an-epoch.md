# A backdated re-write takes over an epoch
> Summary: An admin can copy an honest epoch's keyset into a commit dated before the rotation that made it. Where that admin's own path does not count for keys, the epoch then waits, and what was written under it is unread there. Read from code and spec, not modelled.
> Priority: normal
> Tags: keys, engine, security, keys-rethink

An epoch's rotation commit is the earliest held role commit that wrote its record (spec/keys.md §1; `apply::keys::refresh_intro`), and writing a keyset needs only admin at the commit's time (§4). So Q, whose grant crosses a fork or is not taken in at some nodes, dates a copy between its own grant and the rotation. There the copy becomes the rotation commit, its path does not hold, and the epoch waits. Q can do this to every new epoch until it is removed.

Direction: let something only the rotator can make decide which commit is the rotation, such as a history box that opens under the epoch's secret, or a field committing to the secret. Or never let a re-write come before the write it copies. Model it first (`ForkIntake`, with a backdating Q).
