# spec/keys.md §12 Carried is not what the code does
> Summary: The spec says a rotation, grant or re-seal logs, under the same units, the rotation commits of the keysets its boxes name, and their causes. The code logs no such list; what it sends instead probably covers most cases.
> Priority: normal
> Tags: keys, engine, spec, keys-rethink

Instead, readers get each holder's public key record (spec/sync-judgement.md §2) and the evidence of the thing's role entries, which takes the lowerings and causes a commit's keysets carry (`Engine::carried_lowerings`).

Not obviously covered: the causes of a grant's left-out records, and a box naming a keyset that is no longer current at the logging node but may be at the reader.

To do: check these, then state Carried as what is sent, or build it. Two tests withhold the carried commit by hand and should check what the unit carries instead: `rotation::tests_members::lacking_carried_keyset`, `left_out_waits_for_a_withheld_cause`.
