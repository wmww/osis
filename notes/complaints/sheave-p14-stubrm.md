# sheave-p14-stubrm
- `World::view` / `why_role` say nothing of pending commits: the cause here (the removal pending at the reader on `MissingChain`) took a full trace, an entries-per-node probe and a blob-to-commit map to find, when `Engine::pending()` printed it at once. `view` should list the thing's pending commits with their reasons.
- The issue's guess (proof serving, stub logging) pointed away from the cause (the evidence's wrap); its repro was a stub case of a bug any reader removed by a signer new to it hits. A two-node direct case is worth trying first.
