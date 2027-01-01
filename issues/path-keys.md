# Path keys for content commits
> Summary: Add per-path `path keys` certified once by an onion-wrapped actor path and encrypted under the thing's data key, so content commits carry one signature instead of one per hop, with whole-path-key vouching across successions.
> Priority: normal
> Tags: crypto, commit, perm, engine, sync, spec

Currently every content commit through owned actors carries the full onion of ML-DSA-65 inner-author signatures (~3.4 KB per hop). That does not scale to millions of commits (especially accessible history) and leaks hop depth on every commit.

## Target (`vision/crypto.md`, Actor path & Path keys)
- **Path key:** a temporary signing key scoped per path (including the end thing; typically per node and thing).
- **Certification:** created once with an onion-wrapped **actor path** (chain of signatures from the freestanding actor through each intermediate owned actor to the author actor granted on the thing), encrypted per hop under each owning thing's data key.
- **Storage and scope:** attached to the end thing and encrypted under the end thing's **data key**, so blind stores never see path keys. Used for **content commits only**.
- **Direct signing stays for:** role commits, successions, blind-store stamps and deletes, length-1 paths (freestanding actors directly), and optional one-off writes where a path key adds overhead.
- **Lifetime:** valid while the certifying acting key (and path) remains valid; rotating the certifying acting key stops new commits under the old path key.
- **Whole-path-key vouching:** across a succession, vouching for a surviving writer's whole path key (instead of listing every commit ID it signed) is allowed, accepting the minor privacy trade-off that readers of the thing can see which path key survived vs was revoked. Pre-revoke commits under the revoked party's path key still use per-commit vouches.
- **Cleanup and padding:** drop a path key cert once no held commit references it; consider padding the one-time cert to hide hop depth.

## What to build
- Wire and commit format for path-key certs and path-key-signed content commits (`osis-commit`, `osis-wire`, `spec/commits.md`, `spec/crypto.md`).
- Sync and waiting when a commit arrives before its path-key cert (`osis-sync`, `osis-engine`).
- Verification and whole-path-key vouching in `osis-perm` and `roles-model`.
- Security tests: revoked party reusing an old path key after rotation, blind store seeing no path keys, surviving vs revoked path keys across successions.
