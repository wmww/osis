# Behaviour depends on whether a thing is independent
> Summary: Whether a thing derives its keys from its mint admin (dependent) or has its own (independent) may change cost, never behaviour; promotion is implicit, and once independent the mint admin is an admin like any other. Open: sharing what a tag holds, and two ways the mint admin stays special.
> Priority: normal
> Tags: api, cli, perm, engine

The rule: no API behaviour depends on it. Docs may state the cost difference where it matters, hedged and without the internal terms (notes/api-design.md, Public docs); notes/api.md and notes/chat.md quote byte figures for app-facing choices. The mint admin of an independent thing has no significance: any trick treating it specially must be unobservable.

- **Sharing what a tag holds**: a strong grants nothing, so an app sharing a tag of n things makes n grants itself (issues/many-sync-ids-cost.md). To check whether that counts.
- **Depth** (to study): a delta on a thing more than `MAX_CHAIN_DEPTH` (64) links down its record chain is invalid (spec/permissions.md §1), however many of the things between are independent or have removed their mint admins.
- **A thing written while dependent**: a weak to a dependent thing its independent's unit does not hold; a commit writing a mint admin's grant on X beside other grants on X shows those grants to the unit's readers (the record grant's writes go as whole grant-class parts; a lone `lower` shows nothing more); what X was written while dependent stays openable under its mint admin's epochs in the bodies under that admin's sync ID, its readers losing it only by their judgement of X's role entries.
- **The record names the mint admin for good** (to study): the tid commits to it, so every holder of the record learns which admin the thing was minted with after that admin is gone.
