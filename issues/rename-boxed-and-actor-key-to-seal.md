# Rename actor key and boxed keys to sealing key and sealed
> Summary: Mechanical rename of actor key to sealing key and boxed/box to sealed/seal across spec, notes, issues, schema and core to match vision/crypto.md.
> Priority: low
> Tags: naming, keys, crypto, spec, notes

## Problem
`vision/crypto.md` replaces `actor key` with `sealing key` (removing the `key actor` / `actor key` confusion) and unifies `boxed` / `box` onto `sealed` / `seal` (`sealed read key`, `sealed to actors`).

Today `spec/` and `core/` mix `box`/`boxed` and `seal`/`sealed` (`spec/keys.md`, `spec/crypto.md`, `spec/wire.md`, `spec/overview.md`, `core/crypto/src/boxes.rs` `seal_box`, `core/crypto/src/keys.rs` `ReadKey::actor_key`, `core/schema/src/core_types.rs` `BoxKey`/`Secrets::boxes`/`HistoryBox`, `core/keys/`, `core/engine/src/keys/`).

## Direction
Mechanical rename job only (no behavior changes):

1. **Spec, notes and issues**
   - `spec/keys.md`, `spec/crypto.md`, `spec/wire.md`, `spec/permissions.md`, `spec/overview.md`, `spec/validity.md`, `spec/commits.md`, `spec/links.md`, `spec/history.md`, `spec/sync-*.md`: replace `actor key` with `sealing key`, and `boxed` (for read keys / actors) and `box`/`boxes` (for sealed keys) with `sealed` / `seal`/`seals`.
   - `notes/terms.md`, `issues/deprecated-terms.md`, `notes/*.md`, and open `issues/*.md`: align prose and record `actor key` and `boxed` (in the key sense) as retired.
   - `tools/policy.py`: add `actor key` to `DEAD_WORDS` once clean (do not ban Rust's `Box` or unrelated uses of `box`).
2. **Code and schema**
   - `core/crypto`: rename `ReadKey::actor_key` -> `sealing_key`, `boxes.rs` (`seal_box`, `open_box`, `public_box`, `open_public_box`, `BoxSlot`), comments and error strings (`"boxed key length"`). Keep wire format / KDF domain labels unchanged unless intentionally revving format version.
   - `core/schema` (`core_types.rs`, `schema/core.osis`), `core/keys`, `core/engine/src/keys/`, `core/test/vectors`: rename `BoxKey`, `HistoryBox`, `Secrets::boxes`, `boxed` helpers, comments, and tests to `seal`/`sealed` terms (leaving unrelated Rust `Box<T>` untouched).
3. **Verify**
   - Run `python3 tools/policy.py` and the merge gate after renaming.
