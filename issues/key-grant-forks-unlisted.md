# Forks over a key's grant are not listed
> Summary: `osis` `Fork::of` drops a fork whose holder is a key (a key's grant, osis_base `Holder::Key`): the API names holders as things only, so such a fork shows nowhere and its side cannot be chosen. Its engine side is built (`Engine::forks`, `choose` take any `Holder`).
> Priority: normal
> Tags: osis, keys-rethink

- Reached by: no product path writes a key's grant but a thing's own record key (`Engine::grant_key` has only test callers; link keys are things minted with a key), so only a hand-written or hostile removal of a key's grant makes one.
- Fix: a holder type in the API naming a key beside a thing (notes/api-design.md), used by `Fork` and `Osis::choose_side`. Dropping key holders but record keys is no option: spec/permissions.md, Who holds roles has roles held by signing keys.
