# Notifications are not built
> Summary: Core reports through `on_diagnostic` and `on_fork`, two channels of their own, unkept and untyped past a string. Design: notes/notifications-design.md (fires of `notification~0` on the node thing; deletes both channels and the port's filters for them). Not built; four questions for Tess in the note.
> Priority: normal
> Tags: osis, engine, tess-call

Build after Tess answers the note's open questions. Model the coalescing bound first (a flood of k reports from s sources gives commits bounded by the rate, independent of k and s), and add N's notifications to notes/growth.md.

## Recommended decision (coordinator to confirm)
For notes/notifications-design.md's open questions 1-3: (1) lost access and release edit out notifications naming the thing (a tid kept past access is data nothing promises to keep); (2) N stays unreadable by others, and another device sees a node's notifications only through an app copying them into an account thing; (3) yes, a client acting as its own thing gets the notifications about its own writes on that thing.

## Question for Tess
Question 4: your direction is one channel for everything a node reports. Connection events (connects, drops, retries) are frequent, and as notifications each is a commit on the node thing. (1) Everything is a notification, the coalescing bound keeping it cheap; or (2) connection chatter goes only to the debug log (`tracing`), a second channel no app reads?
