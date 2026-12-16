# Replace may_grant with three-way deputize
> Summary: Replace the boolean may_grant flag with a three-way Deputize enum (none, limited, viral) across spec, schema, core, API, CLI, links and tests, matching vision/abstract-model.md.
> Priority: normal
> Tags: perm, engine, api, spec, cli

## Problem
`vision/abstract-model.md` replaces `may_grant` with a three-way deputize level on every grant: `none`, `limited`, or `viral`.
- `none`: cannot grant.
- `limited`: may grant actors up to the grant's own role, with `deputize: none` only.
- `viral`: may grant actors up to the grant's own role, with `deputize: none`, `limited`, or `viral`.

Today `spec/`, `core/`, `osis` API, port wire format, `cli/`, and tests still implement a boolean `may_grant` flag (equivalent to `none` vs `viral` only). In particular, share links (`spec/links.md`) currently have to give the link's key actor `may_grant: true`, which allows a redeemer to grant themselves `may_grant` on the link's thing instead of being capped at `none`.

## Direction

### 1. Model and spec
- **`spec/permissions.md`**:
  - Replace `may_grant` with `deputize` (`none < limited < viral`, default `none`).
  - An `admin` grant always grants up to `admin` with any `deputize` level (and acts as `viral` as a path hop).
  - **Path's deputize**: a path allows a deputized grant of `(role, dep)` on `T` iff every hop (including the key hop and record grants) gives at least `role` and satisfies the needed deputize level:
    - `dep == none`: every hop gives `admin` or `deputize >= limited`.
    - `dep == limited` or `viral`: every hop gives `admin` or `deputize == viral`.
    Equivalently, a path's effective deputize is the minimum across hops (with `admin` counting as `viral`).
  - Deputized non-admin grants still only add grants for actors with no current grant on `T`, carry no list, and cannot change or revoke existing grants.
  - Self-lowering allows lowering `deputize` along `none < limited < viral` (`new.deputize <= old.deputize`).
  - Retain-copy removal sentinel (`until: 0`) carries `deputize: none`.
- **`spec/validity.md`**:
  - Split `lets grant` into two ceilings per hop: the highest role the hop lets grant with `deputize: none` (`limited` ceiling: role where `admin` or `deputize >= limited`) and with `deputize: limited | viral` (`viral` ceiling: role where `admin` or `deputize == viral`).
  - **Grant as restored** tracks both ceilings independently (e.g., an explicit `(write, limited, until)` followed after expiry by a deputized `(read, viral)` restores `gives = write`, `limited = write`, `viral = read`, not `(write, viral)`).
  - A deputized grant's **need** at each hop is `(role, limited)` when writing `deputize: none`, or `(role, viral)` when writing `deputize: limited | viral`. Lowering `viral -> limited` takes the hop down and puts in question grants that needed `viral`, while leaving grants that only needed `limited` untouched.
- **`spec/links.md`**:
  - Grant the link's key actor `L` **`limited`** (not `viral`) on the link's thing `K`, so redeemers can only grant joiners `deputize: none` on `K`.
- **`spec/data-model.md`**, **`spec/wire.md`**, **`spec/sync-judgement.md`**, **`spec/sync-store.md`**:
  - Update `roles.0` grant schema, port RPC `grants` / `grant` wire encoding, and replace `may-grant` phrasing (`plain reader` = `role == read` and `deputize == none`).
- **`notes/terms.md`**, **`notes/api.md`**, **`notes/path-form.md`**, **`tools/policy.py`**:
  - Update terminology from `may_grant` / `may-grant` to `deputize` / deputized grant; check `issues/deprecated-terms.md` if retiring `may-grant`.

### 2. Core and schema
- **`core/base`**: define a `deputize` enum (`none`, `limited`, `viral`; default `none`, ordered `none < limited < viral`).
- **`core/schema/src/core_types.rs`**: replace `may_grant: bool` on `Grant` with the deputize enum (change format in place; no legacy shim).
- **`core/perm`**:
  - Replace `may_grant: bool` on `Grant` with the deputize enum.
  - Generalize `Need` (replacing `Need::MayGrant` so it distinguishes limited vs viral), `View` path walks (`may_grant_from` / `ways_to`), `walk.rs` (`lets`, grant as restored, lowering and self-lowering checks), and `timeline.rs`.
- **`core/engine`**:
  - `flows/grants.rs`: check the writer's path gives both the target grant's role and its required deputize level (and keep `Actor::PUBLIC` check consistent with `issues/public-as-normal-actor.md` if still in force).
  - `flows/links.rs`: grant `L` limited deputize on `K`; update link key-actor detection (deputize != none).
  - Update `apply/validity.rs`, `closure/units.rs`, `sync/peers.rs`, `engine/rec.rs`, `engine/roles.rs`.

### 3. API, CLI and app
- **`core/osis`**: export the deputize enum, replace `may_grant: bool` with `deputize` on `GrantOpts` and `Grant`, update `Osis::grant` / `Osis::set_role` / docs, and update `core/osis/src/port/` codec.
- **`cli`**: replace `--may-grant` on `grant` with `--deputize <none|limited|viral>` (default `none`), and update `grants` text and JSON output.
- **`app`**: update `GrantOpts` call sites (e.g. `app/tests/it/share.rs`).

### 4. Tests and model
- **`core/test/roles-model`**: model all three deputize levels, including mixed `limited`/`viral` paths, `viral -> limited` lowerings dropping only `limited`/`viral` grants, and grant as restored combining a higher-role `limited` grant with a lower-role `viral` grant.
- **`core/test/vectors`**, **`core/perm`**, **`core/engine`**, **`core/sync`**, **`core/osis`**: update existing `may_grant` tests and add focused tests for `limited` rejecting `limited`/`viral` child grants, `viral` permitting all three, link redeemers unable to grant `limited`/`viral` on `K`, self-lowering `viral -> limited -> none`, and `viral -> limited` explicit lowerings.
