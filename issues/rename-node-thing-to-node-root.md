# Rename node thing to node root
> Summary: Mechanical rename of node thing to node root across policy, spec, notes, issues, API and core to match vision/abstract-model.md and vision/crypto.md.
> Priority: low
> Tags: naming, spec, notes, api, tess-call

## Problem
Both `vision/abstract-model.md` and `vision/crypto.md` standardize on `node root`, while `spec/`, `notes/`, `core/`, `issues/deprecated-terms.md`, and `tools/policy.py` (`DEAD_WORDS`) use `node thing` and reject `node root`.

## Direction
Once Tess confirms `node root` is the intended canonical term across the repo (remove `tess-call` then), perform a mechanical rename:

1. **Policy and word lists**
   - `tools/policy.py`: move `node root` out of `DEAD_WORDS` / `DEAD_WORDS_OK`, and replace it with `node thing` if enforcing the retired term.
   - `issues/deprecated-terms.md` and `notes/terms.md`: flip `node thing` -> `node root`.
   - `issues/vision-inconsistencies.md`: drop the `Node root` entry.
2. **Spec, notes, issues, and code**
   - Rename `node thing` -> `node root` in `spec/*.md`, `notes/*.md`, open `issues/*.md`, and `core/` comments, docs, and identifiers where applicable.
3. **Verify**
   - Run `python3 tools/policy.py` and the merge gate.
