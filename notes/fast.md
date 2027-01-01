# Fast by construction
> Summary: How the easy way to write a view is also the fast one, in core, kit and app: a render depends on exactly what it read, results are shared memos, lists are windowed, and a harness checks every view.

## The rule
**A render depends on exactly what it read, and has no other way to read.** Without that, one chat message re-reads everything held and rebuilds every row of the page, and every view inherits it.

Must stay impossible: redrawing the whole tree as the only way to update; listening declared apart from reading (always too broad or too narrow); a list that builds every row; a helper that quietly walks everything held; asking every listener about every change; a listener that keeps a copy of what it watches; doing the same work twice, as a parent rendering a child to learn its shape.

## Core
A watch listens to exactly what its last `read` read (notes/committed-views.md, What listens). A write costs the reads that something in it moved.

## Kit
A graph of one kind of node (`view/graph.rs`), each with a watch, with views as nodes (`view/tree.rs`).
- osis's thread marks nodes and wakes the UI thread once for all that is marked; renders run there and wait for no writer. What the user's own act wrote shows the same way, and nothing waits for it: a wish about what it will show (`TYPE_IN`) lasts until that is there.
- A change marks the nodes that read it. A node depending on another is only checked, and runs if that one's value really differs.
- **The only list is windowed** (`cx.list`, `view/paged.rs`). A page gives the keys around an anchor, and rows are made for those alone. The list keeps its place by key, so a row inserted above does not move the view. One following its end stays there until scrolled.
- Masonry's `VirtualScroll` is not used: its ids cannot shift when a row comes in above, and it cannot pin the last row to the bottom.

So one chat message calls one watch, runs one node and builds one row.

## Holding it there
`osis_kit::testing::check_views` covers every registered view. A view has to give a `sample` thing, and say how what it lists can `grow`. All checks count work, never time.
- **Precision**: each address a view read is changed in turn, and exactly the nodes that read it run, once. A write elsewhere runs nothing.
- **Nothing stale**: after each write the screen equals a fresh render. This catches a read that is not listened to.
- **No duplicates**: no node reads an address twice.
- **Scale**: with ten times as much listed, a window of rows is built, and one more item costs the same.
