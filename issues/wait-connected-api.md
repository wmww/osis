# `wait_connected` is a public call for one library flow
> Summary: `Osis::wait_connected(node)` (port row 47) exists only so osis-account's `Offering::accept` grants a new node once it has connected. It exposes a live connection, a transport fact with no meaning in the model, through a call no other flow uses (notes/api-design.md: No leaks, One way). Either the model gets a word for "a node is here now", or pairing gets another proof that the new node came.
> Priority: normal
> Tags: osis

**Why it is there**: pairing grants the new node only after it dials the offering node and proves its node thing, so an offer whose node never comes writes no grant (notes/accounts.md Pairing). osis-account uses the public API alone, so the wait had to be public.

**What is wrong**: a connection says nothing lasting: it may close a moment after the call returns, and "connected" appears in the API only as the status `NotConnected`. The call answers one flow's need, which is the shape notes/api-design.md rules out.

**Directions**:
- Keep it, as the API's word for presence, written into notes/api.md's vocabulary with what it promises (nothing past the moment).
- Have the proof come through data: the new node's redeem of the account's locator, seen by the offering node as something the model already names.
- Accept that an unfinished pairing grants a node, and make removing it cheap (the dead node this flow was built to avoid).

**Blocked**: "the wait moves inside `Offering::accept` and leaves the public API" cannot be built as stated. `accept` is osis-account's, which uses the `osis` API alone (notes/accounts.md, The account library: no `osis::internals`), so a wait it makes is a public call or a leak through internals. Each direction above changes the model or the pairing contract, so the choice is Tess's.

Decision (coordinator, second): no connection state in the public API. The pairing offer is a link (or locator) whose redemption the joiner writes, as any link join is written; `Offering::accept` waits, through the ordinary public read of that link, for the joiner's join and only then grants. `Osis::wait_connected` goes.
