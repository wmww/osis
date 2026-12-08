# davit-imbl
> Summary: tools/memprof's report step globs `OUT.*`, so a log redirected to `OUT.log` is read as a dump and the report crashes.

`tools/memprof $D/x50 ... > $D/x50.log` crashed in memprof_report.py (`invalid literal for int(): 'running'`) after the run, and `--report $D/x50.* ...` did the same. The dump itself was fine. Matching only `OUT.<digits>` would prevent it.
