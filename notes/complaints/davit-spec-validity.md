# davit-spec-validity
> Summary: spec_remap.py misreads a note path wrapped at line end, and skips TLA citations.

- tools/spec_remap.py: a `notes/x.md` path ending a comment line, its `§1` on the next line, is read as a bare spec citation of the paragraph's last spec file; the run rewrote `/// §1 Cutoff and Carrying` (notes/accounts.md) in core/test/roles-model/src/paths/tests.rs into `spec/permissions.md §1`. doc_refs caught it. Fix: treat a TAIL-wrapped note path as OUTSIDE, as on one line.
- TLA comments cite as `spec/x.md \S 5.1`, which the remap does not read: two had to be found by grep. Fix: read `\S` as `§`, or write TLA citations with `§`.
