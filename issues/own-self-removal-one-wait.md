# An own self-removal waits under four rules with two bars
> Summary: How a node's own self-removal holds off its effects at that node is stated four times (an Encrypting-under Exception, a Current clause, No secret taken back, Lost access), with two different bars; one rule ("an own self-removal binds its author's node once out") would replace them.
> Priority: low
> Tags: crypto, perm, spec

Guessed (spec reading; no model run).

What it patches: a node whose own thing, or a thing its own things administer, removes itself must still log that commit under the thing's units, though the departure it makes blocks its encrypting and ends its role. The spec states this four times:
- spec/crypto.md §4 Encrypting under, the second Exception: the departure holds back none of a non-rotator's encrypting until the commit is held elsewhere (spec/sync-status.md §2).
- spec/crypto.md §4 Current: a derived epoch stays current while D's newest write is such a self-removal, until held elsewhere.
- spec/permissions.md §3 No secret taken back: deriving goes on while an own self-removal has yet to reach its peers.
- spec/permissions.md §3 Lost access: the drop waits until the commit is held elsewhere (or nobody is to be waited for) and every leaving peer (the account's other nodes, a group's members) holds it.

Two bars for one event: between "held elsewhere" and "every leaver holds it" the node keeps the secrets but may no longer encrypt.

Proposed rule (in spec/permissions.md §2, beside self-removal): an own self-removal binds its author's node (blocking, current epochs, taking, deriving and dropping secrets) once it is **out**, defined once: Lost access's bar. Before that the node judges keys as though the commit were not yet applied. A node that may rotate rotates in the commit itself (§3), so nothing waits there.

Deletes: the Exception and the Current clause in spec/crypto.md, the self-removal clause of No secret taken back, and Lost access's self-removal paragraph shrinks to a pointer. Costs: the node may encrypt under the thing until leavers hold the commit, not only until one peer does. In that window it writes nothing valid there but the removal and its certificates, and only fellow leavers gain. Model first (roles-model) as for any new rule.
