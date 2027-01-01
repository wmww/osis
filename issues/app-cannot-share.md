# The app has no way to share
> Summary: Sharing works only from the command line: the app makes no link, no contact link and no chat, changes no role and revokes nobody. It can join by a pasted link, and says who can see a thing, by ids.
> Priority: normal
> Tags: app, kit, accounts

Seen by hand with two people. What the app lacks, by how much it was missed:
- **Make a link** to the open thing, end it, change what it gives, revoke someone, leave. The commands work beside an open app, but the app opens its store itself (`Osis::open` in libs/kit/src/store.rs), so it cannot run beside a daemon. Connecting to one by `Login::Store` would lose nothing the app uses.
- **Take up what one was given**: a grant tells nobody. Bob's app never shows T, which Alice granted his account, until he holds T by its tid, carried some other way. Not core's: the app needs a way. `osis grant` meanwhile says that no node that may hold it is connected, where it should say that the grantee does not hold the thing yet.
- **Names**: "who can see it" says `someone (pnk5Tv)` for everyone. Pasting a contact link joins its profile (`redeem` in libs/kit/src/store.rs) and records no contact, as `Realm::add_contact` does, so the name stays unknown even with the profile open beside it. A link says nothing of what it gives, so a redemption has to look at what came: a profile whose realm admins it.
- **One's own name**: the tile "You" opens raw fields. The title there cannot be typed in until Add, Name is pressed, and then does not take the focus (`UseOffer` sets `TYPE_IN` only for a new thing).
- **What was taken away**: the notice is "This device can no longer read a thing", at the foot of the rail, without the name the thing had, also where a copy is kept and read on. The page open at that moment goes to home, and what was being typed in it is lost: the notice hides the word that it was not saved. A page turned read-only only loses its fields, without a word.
- **Start a chat**: New offers none.

A shared tag is unbuilt too (notes/tags.md, Sharing a tag).
