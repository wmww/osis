# Make the public a fixed actor with well-known keys
> Summary: Replace the keyless special case for the public with a fixed actor whose level keys are well-known constants, plus one rule forbidding self-revoke and self-lower on it.
> Priority: normal
> Tags: perm, engine, keys, sync, api, spec

The public is currently a keyless special case capped at read without may-grant, refused as mint admin, and exposing a reader's own actor on connections (issues/sync-on-actors-unfinished.md).

## Direction
Define **the public** as a **fixed actor** (issues/actors-not-things.md) whose level keys (read, write and admin) are well-known constants built into the protocol:

- **One rule:** grants to the public cannot be self-revoked or self-lowered. Without this, anyone holding its well-known admin key could self-revoke the public's read or write grant on any thing.
- **No key unit on the wire:** fixed, never rotates, and known to every node already.
- **All roles work natively:** `read`, `write`, `admin`, `may_grant`, and mint admin work through the ordinary actor rules, with no special-case author, evidence, or blind-store rules.
- **Signing:** writes made through the public's role are signed as the public (anonymous, like any shared actor).
- **Connections:** a node reading a thing by the public's grant proves the public on the connection instead of showing its own actor, closing the leak in issues/sync-on-actors-unfinished.md.
- **Keys:** seals and derived read keys work through the public's read level key (an optional plaintext seal optimization may stay or go).

## What to check
Model first in `roles-model`: grants of write, admin and may-grant to the public; lowering and revoking its grant (including by its own admin grant); forks around backdated lowerings by it; and refusing self-revokes and self-lowers of it. Remove the public-specific caps and special cases in `osis-perm`, `osis-keys`, `osis-engine`, `osis-sync`, `osis`, and `spec/`.
