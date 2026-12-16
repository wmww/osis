# Make the public a normal actor
> Summary: Allow the public to hold any role (including write, admin and may_grant), be acted through in commit paths, and be a mint admin, while keeping nobody admin of it (so no self-revoke or self-lower).
> Priority: normal
> Tags: perm, engine, keys, sync, api, spec

## Problem
`vision/abstract-model.md` defines `the public` as a normal actor that anyone may act through (at whatever role it holds, including `write`, `admin`, and `may_grant`), and that nobody is admin of. Things may also be minted with any actor as mint admin.

Today `spec/` and `core/` restrict `the public` in several places:
- `spec/permissions.md` §1.1 says no path lists `the public`, and §2.4 caps grants to `the public` at `read` without `may_grant`.
- `core/engine/src/flows/grants.rs` refuses grants to `Actor::PUBLIC` above `Role::Read` or with `may_grant`.
- `core/engine/src/engine/roles.rs` (`node_role`) caps roles obtained through `Actor::PUBLIC` at `Role::Read`.
- `core/engine/src/engine/write.rs` (`check_mint_admin`) rejects `Tid::PUBLIC` as mint admin (`Error::NotActor`).
- `core/perm/src/paths/path.rs` (`shape`) treats any grant write whose path ends at the grant's actor as a self-removal, and does not allow stepping into `Tid::PUBLIC` without a grant on it.
- `core/engine/src/keys/read.rs` (`derives_from`) does not exclude `Tid::PUBLIC` as a non-deriving mint admin.

Core must not restrict sound, consistent actor behavior just because some grants (like public `admin` or `may_grant`) are easy to misuse; apps can guard against accidental grants at the app layer if wanted.

## Direction

### 1. Spec updates
- **`spec/permissions.md`**:
  - §1.1: `the public` may hold any role (`sync`, `read`, `write`, `admin`, with or without `may_grant`). Anyone may act through it; nobody is admin of it, so it has no roster, cannot be closed, and its grants cannot be self-removed/self-lowered.
  - §1.3 (Mint admin): allow `the public` (`Tid::PUBLIC`) as mint admin in `created.0`. The record chain stops at `the public` (as it does at a key actor).
  - §1.4 (Paths): allow a path to step through `Tid::PUBLIC`. The commit is still signed by a real key actor `k` as author `S` (so `k` is verified by `S`'s record or grant via key hop `(k, S)`). Entering `Tid::PUBLIC` requires no grant on `Tid::PUBLIC` and does not cap the role or `may_grant`; the outgoing hop `(Actor::PUBLIC, next)` is judged like any grant (including record-grant descents when `next` is minted with `Tid::PUBLIC` directly or transitively). A grant write on `(Actor::PUBLIC, T)` is never a self-removal even when its path lists `Tid::PUBLIC` last (for instance when an admin acts through `the public`'s own `admin` grant on `T` to lower or end `the public`'s grant).
  - §2.4 (Granting): remove the cap limiting grants to `the public` to `read` without `may_grant`.
- **`spec/keys.md` §2**: a thing minted with `the public` has no derived read key; like a thing minted with a key actor, it starts with a sealed read key from its first commit (with the read key stored in the clear for `the public`).
- **`spec/validity.md` §3**: evidence for a path through `Tid::PUBLIC` requires no creation record or closing parts for `Tid::PUBLIC`, while still carrying `S`'s creation record (and key grant if any) and the grant writes on `(Actor::PUBLIC, next)`.
- **`spec/sync-opens.md` and `spec/sync-store.md`**: confirm how writers acting through `the public` stamp and delete at blind stores (signing with their own key actor and a path through `Tid::PUBLIC`, with the evidence needed to verify the author's signing key).

### 2. Core implementation
- **`core/perm/src/paths/path.rs`**:
  - In `shape`: skip emitting an incoming hop `(a, Tid::PUBLIC)` when stepping into `Tid::PUBLIC`; keep `(Actor::PUBLIC, b)` (or `joins(mint, Tid::PUBLIC, b)` for descents) for the outgoing hop. Guard `leave` so `actor == Some(Actor::PUBLIC)` is never treated as a self-removal (`leave = false`).
- **`core/perm/src/graph.rs`**:
  - In path search (`View::ways_to`, `roles_from`, `may_grant`): allow stepping from the starting actor into `Actor::PUBLIC` uncapped (giving full role and `may_grant`), while never giving anyone `admin` *on* `Tid::PUBLIC`.
- **`core/engine/src/flows/grants.rs`**:
  - Remove the `actor == Actor::PUBLIC && (grant.role > Role::Read || grant.may_grant)` refusal.
- **`core/engine/src/apply/validity.rs`**:
  - Ensure `self_removal` always returns `false` when `actor == &Actor::PUBLIC`.
- **`core/engine/src/engine/roles.rs`**:
  - Update `node_role` so roles coming through `Actor::PUBLIC` are not capped at `Role::Read` (keep link key actors capped if links still only join).
- **`core/engine/src/engine/write.rs`**:
  - Update `check_mint_admin` to accept `Tid::PUBLIC`.
  - Update `role_with`, `path_with`, `role_path`, and minting flows to support paths stepping through `Tid::PUBLIC` and minting things with `Tid::PUBLIC` as mint admin (creating an initial key record with the read key in the clear for `Actor::PUBLIC`).
  - Ensure evidence collection skips creation-record lookup for `Tid::PUBLIC` and still includes `S`'s creation record/key grant.
- **`core/engine/src/keys/read.rs`**:
  - Update `derives_from` to return `None` when `mint_admin` is `Tid::PUBLIC` (sealed read key from first commit, like a key-actor mint admin).
- **`core/engine/src/sync/peers.rs` and `core/sync/`**:
  - Verify `path_role`, `stamps`, `deletes`, and `along_key` for writers acting through `Tid::PUBLIC`, including ensuring blind stores can verify the signing key of an author acting through `the public` even when that author is not on the target's roster.
- **`core/osis/src/share.rs`**:
  - Update doc comments on `HolderKind::Public` and `Osis::grant` (remove the read-only / no-`may_grant` restriction).

### 3. Tests and model
- **`core/perm` and `core/test/roles-model`**: test paths through `the public` at `write`, `admin`, and `may_grant`; transitive paths `the public -> M -> T`; explicit lowering/removal of `(Actor::PUBLIC, T)` (including via `the public`'s own `admin` grant); forks around backdated public-admin lowerings; refusal of self-removal on `Actor::PUBLIC`.
- **`core/engine`, `core/sync`, `core/osis`**: replace the refusal assertions in `core/osis/tests/it/sync.rs` with end-to-end tests for public `write`, `admin`, `may_grant`, minting with `Tid::PUBLIC` as mint admin, blind-store stamping/deleting through `the public`, and refusing `leave` on `Tid::PUBLIC`.
