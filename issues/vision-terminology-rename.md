# Rename actor and key terms to match vision
> Summary: Update spec, notes, tools, API and code terminology to match the updated vision: owned/freestanding actor, data key, acting key, actor path, path key, and admin/write/read succession.
> Priority: normal
> Tags: naming, spec, api, notes

`vision/abstract-model.md`, `vision/permissions.md`, and `vision/crypto.md` introduce cleaner names for the opaque-actors model. Rename across `spec/`, `notes/`, `tools/old-words.toml`, `core/`, `libs/`, `cli/`, and `app/` so there is one vocabulary everywhere:

| Current | Vision |
|---|---|
| managed actor | **owned actor** |
| fixed actor | **freestanding actor** |
| read key (a thing's symmetric key) | **data key** |
| level key | **acting key** |
| inner author | **actor path** |
| whole / lower / read-only succession | **admin / write / read succession** |

Update `notes/terms.md` and `tools/old-words.toml` alongside the rename (and clean up items from issues/deprecated-terms.md where touched).
