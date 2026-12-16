# Rename grant removal to revoke
> Summary: Mechanical rename of grant removal and self-removal to revoke, self-revoke and self-lower across policy, spec, notes, issues, API and core to match vision/abstract-model.md.
> Priority: normal
> Tags: naming, spec, notes, api

## Problem
`vision/abstract-model.md` now uses `revoke` / `lower` and `self-revoke` / `self-lower` for taking away or reducing grants, replacing `removal` / `self-removal` (which collided with CRDT, aspect and reference removal).

Today `tools/policy.py` still rejects `revoke` / `revocation` in `ROLE_WORDS`, `issues/deprecated-terms.md` lists `revoke` as retired, and `spec/`, `notes/`, `issues/`, and `core/` use `removal` and `self-removal` throughout.

## Direction
Mechanical rename job only (no behavior changes):

1. **Policy and word lists**
   - `tools/policy.py`: remove `revoke` and `revocation` from `ROLE_WORDS`. Do not ban plain `remove` / `removal` globally (still used for CRDT elements, references and aspects); if adding a policy guard for retired grant phrasing, scope it to unambiguous grant terms (`self-removal`, `self_removal`, etc.).
   - `issues/deprecated-terms.md`: remove `revoke` from `Gone` and record grant `removal` / `self-removal` as retired.
   - `notes/terms.md`: define `revoke`, `revocation`, `self-revoke` and `self-lower` as the canonical permission terms.
2. **Spec, notes and issues**
   - Update `spec/*.md` (especially `spec/permissions.md`, `spec/validity.md`, `spec/keys.md`, `spec/commits.md`, `spec/links.md`, `spec/sync-*.md`, `spec/overview.md`), `notes/*.md`, and open `issues/*.md` to use `revoke` / `revocation` and `self-revoke` / `self-lower` for grant operations.
   - Leave CRDT, aspect, and reference `remove` / `removal` untouched.
3. **Code, API and tests**
   - Rename grant-revocation identifiers, comments, docstrings, error messages, and test names in `core/` (for example `flows::Removal`, `self_removal`, `may_remove`, `remove_joiner`, `removal()` in `core/engine/src/flows/grants.rs`, `osis` API docs/comments, and `core/test/roles-model`).
   - Leave collection/CRDT/reference `remove` APIs untouched.
4. **Verify**
   - Run `python3 tools/policy.py` and the merge gate after renaming.
