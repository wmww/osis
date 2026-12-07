# davit-spec-keys
- tools/spec_remap.py reads a parenthesis anchor by any phrase anywhere in it, longest wins: `(covers: a rotation commit counts ...)` went to the section of "rotation commit", not of "covers". Matching the piece before `:` (as spec_map's anchors are read) would have placed most of them.
- About 550 bare citations of crypto §4 and permissions §3 had to be named by hand; a scored suggestion (spec_map's terms weights) was wrong too often to trust, keyword rules plus a per-line read worked.
- Renumbering a file makes its TABLE rows unsafe to rerun; the tool has no guard (rows had to be deleted after the run).
