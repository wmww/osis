# davit-silent-peer-review
- `tools/merge-branch land` printed `not landed: origin/main is not HEAD 3f00d3191` after `tools/land` had rebased onto a moved main and pushed 144628d26e: it compared origin/main to the pre-rebase HEAD. The push had landed; the message said otherwise. Comparing against the HEAD tools/land left would prevent it.
