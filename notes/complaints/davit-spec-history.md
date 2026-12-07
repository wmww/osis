# davit-spec-history
> Summary: spec rewrite piece 4: about 370 citations of a split section carried no anchor phrase, so tools/spec_remap.py could not place them.

- Splitting spec/commits.md §5 into 12 history sections: about 370 citations were a bare `spec/commits.md §5` with no phrase after it. The tool lists them as not placed; a default target sends them all to one section, which is wrong for most. Placed by a one-off script scoring keywords in the surrounding text, then a second reading checked by hand where they disagreed; some pointers may still name a neighbouring section. Would have helped: citations written with their rule's name (a `§N Name` habit, or a policy check asking for one on sections larger than some size).
- The tool split a range `§a-§b` whose far end moved (`§5-§6` became `§5-spec/history.md §2`); it now lists such a range as not placed.
