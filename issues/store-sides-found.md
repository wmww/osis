# Store sides are enumerated, not found
> Summary: A node keeping units unread tries every assignment of trust over its fights up to `SIDES_MAX`, so the work is exponential in the fights and an honest side trusting many of them goes unserved; the alternative is rotations that state their side.
> Priority: normal
> Tags: engine, sync, keys, tess-call

notes/store-sides-design.md (`SIDES_MAX`; Questions, 2). With seven fights reaching one thing, the side trusting all seven is not among the 64 tried (fewest trusted first), though it is the own side of an admin that made all seven lowerings. The count is also taken across the whole store, so fights on unrelated things multiply; counting per group of fights that reach a common thing fixes that part with no design change.

The choice for Tess: keep enumeration with its cliff, or let a rotation state the trust set its rotator reads the thing by, so a store tries only the sides its held epochs state. The second puts a node's side on the wire for the thing's sync holders, needs one rotation duty, leaves a side with no rotator unserved at stores, and still needs a bound against a party stating many sides. It is not modelled.
