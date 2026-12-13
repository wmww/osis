# untested-3
> Summary: mutate.py's rows do not come in SITES.json order, and a sweep read by position misattributed 40 memo plants.

- `tools/mutate.py --sites` printed rows in another order than SITES.json (after a mutation that did not build its batch was rebuilt and printed first; a 256-site memo run with none that failed to build was out of order too). Matching rows to sites by position, I read 40 caught memo plants as surviving; the issue's earlier "98 survive" may share the cause. Rows in site order, or each row naming its site's FILE:N, would have prevented it.
