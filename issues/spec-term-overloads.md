# Spec term overloads
> Summary: "end" and "standing"/"stands" each carry several unrelated defined senses across the spec; a reader cannot tell them apart without the glossary at hand.
> Priority: low
> Tags: spec, naming

- **end**: a timed admin write that is no lowering (spec/validity.md §1.1); a minting's end, which dates a destruction (spec/history.md §11 Witness); a sync epoch's end, the rotation superseding it (spec/sync-store.md §3); and the ended open, ending entries and readable end of the sync files. The first two are bold definitions of one word in two files.
- **standing / stands**: a standing admin (spec/permissions.md §1.6); a holder's standing for key access (spec/keys.md §2); a minting's standing (spec/history.md §11 Witness); a delta that stands (spec/validity.md §2.1); a grant write that stands (spec/keys.md §6); a cause that stands (spec/keys.md §11); standing judgements (spec/commits.md §4 Apply).
- Each needs one word per concept; renaming touches code comments, notes and tests citing them, so it is a job of its own.
