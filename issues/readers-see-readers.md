# A thing's readers always see its other readers
> Summary: Proposal, not built or modelled: a setting an admin turns on per thing, after which readers see writers and admins but not each other. Costs: readers stop granting each other there, and a follower's log must hide more. For Tess: yes or no.
> Priority: low
> Tags: tess-call, security, perm, sync

Asked of Tess in issues/blind-store-learns-past-promise.md.

**The option.** An admin-only setting on the thing. Turning it on hides nothing already shown; turning it off shows what it hid.

**Who would learn what**
- **Writers and admins**: the whole roster, as today. A writer rotates and a rotation boxes every reading actor, so it must see them all. The only way out is rotation by admins alone, which leaves a thing unrotated while no admin is online.
- **Readers and blind stores**: actors that ever held write or above, the public, and their own grant. An actor's log already hides its plain readers from followers in this way (spec/sync-judgement.md §2 The log), so the split exists; here it would be between readers of the thing itself.
- Whoever holds the thing reads whom its keys are boxed for by the grants it holds (spec/keys.md §3 Box names): a reader shown fewer grants reads fewer, with no change to boxes; but it would take the rest for boxes not asked for. Two readers that sync together learn of each other whatever is hidden.

**What it costs**: a peer is served by the roster its server holds, so a reader that cannot see readers cannot serve them, and they depend on writers being online. A reader with may-grant could not see whom it grants beside.
