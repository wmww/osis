# Store sides are enumerated, not found
> Summary: A node keeping a thing unread tries every assignment of trust over the fights reaching it up to `SIDES_MAX`, so the work is exponential in those fights and an honest side trusting seven or more of them goes unserved; the alternative is rotations that state their side.
> Priority: normal
> Tags: engine, sync, keys, tess-call

notes/store-sides-design.md (`SIDES_MAX`; Questions). With seven fights reaching one thing, the side trusting all seven is not among the 64 tried (fewest trusted first), though it is the own side of an admin that made all seven lowerings. Fights on unrelated things add (sides are counted per thing's fights).

The choice for Tess: keep enumeration with its cliff, or let a rotation state the trust set its rotator reads the thing by, so a store tries only the sides its held epochs state. The second puts a node's side on the wire for the thing's sync holders, needs one rotation duty, leaves a side with no rotator unserved at stores, and still needs a bound against a party stating many sides. It is not modelled.
