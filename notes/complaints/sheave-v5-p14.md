# sheave-v5-p14
- `tools/mutate.py` lists tests that fail without any mutation (here two `growth::releasing_*` lines of tools/known_failures.txt) as catching each mutant, so two untested sites read as tested until a plain run showed the same failures. It should run the filter once unmutated and drop tests failing there (or mark rows matching known_failures).
