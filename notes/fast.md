# Fast by construction
> Summary: How the easy way to write a view is also the fast one, in core, kit and app: a render depends on exactly what it read, results are shared memos, lists are windowed, and a harness checks every view.

## The rule
**A render depends on exactly what it read, and has no other way to read.** Without that, one chat message re-reads everything held and rebuilds every row of the page, and every view inherits it.

What made views slow, and must stay impossible:
1. Redrawing the whole tree as the only way to update.
2. Listening declared apart from reading: it is always too broad or too narrow.
3. Lists that build every row.
4. Helper calls that quietly walk everything held.
5. Dispatch that asks every listener about every change.
6. Listeners that keep a copy of each value they watch.
7. The same work done twice, such as a parent rendering a child to learn its shape.

## Core
`db.tracking(&set)` gives a read-only handle on which every read also subscribes, in a `ReadSet`, under the same lock, so no change falls between the two. `set.sweep()` drops what was not read since the last sweep.
- `role_on` and `actors` have no single address, since a role may come through any actor. They listen on every grants change and compare.
- Dispatch is indexed by thing and aspect, so it costs the listeners matched.

## Kit
A graph of one kind of node (`view/graph.rs`), with views as nodes (`view/tree.rs`).
- A change marks the nodes that read it. A node depending on another is only checked, and runs if that one's value really differs.
- **The only list is windowed** (`cx.list`, `view/paged.rs`). A page gives the keys around an anchor, and rows are made for those alone. The list keeps its place by key, so a row inserted above does not move the view. One following its end stays there until scrolled.
- Masonry's `VirtualScroll` is not used: its ids cannot shift when a row comes in above, and it cannot pin the last row to the bottom.

So one chat message wakes one listener, runs one node and builds one row.

## Holding it there
`osis_kit::testing::check_views` covers every registered view. A view has to give a `sample` thing, and say how what it lists can `grow`. All checks count work, never time.
- **Precision**: each address a view read is changed in turn, and exactly the nodes that read it run, once. A write elsewhere runs nothing.
- **Nothing stale**: after each write the screen equals a fresh render. This catches a read no listener covers.
- **No duplicates**: no node reads an address twice.
- **Scale**: with ten times as much listed, a window of rows is built, and one more item costs the same.
