# The app has no way to share
> Summary: Sharing works only from the command line, with the app closed: the app makes no link, no contact link and no chat, changes no role and removes nobody. It can join by a pasted link, and says who can see a thing, by ids.
> Priority: normal
> Tags: app, kit, accounts

Seen by hand with two people. What the app lacks, by how much it was missed:
- **Make a link** to the open thing, end it, change what it gives, remove someone, leave. The commands need a closed app (issues/app-attach-daemon.md) or a second node of the account.
- **Names**: "who can see it" says `someone (pnk5Tv)` for everyone. Pasting a contact link joins its profile (`Data::redeem`) and records no contact, as `Realm::add_contact` does, so the name stays unknown even with the profile open beside it. A link says nothing of what it gives, so a redemption has to look at what came: a profile whose realm admins it.
- **One's own name**: the tile "You" opens raw fields. The title there cannot be typed in until Add, Name is pressed, and then does not take the focus (`UseOffer` sets `TYPE_IN` only for a new thing).
- **What was taken away**: the notice is "This device can no longer read a thing", at the foot of the rail, without the name the thing had. The page open at that moment goes to home. A page turned read-only only loses its fields.
- **Start a chat**: New offers none.

A shared tag is unbuilt too (notes/tags.md, Sharing a tag).
