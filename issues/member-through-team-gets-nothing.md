# A member granted through a team, holding the thing, never receives it
> Summary: By hand, three fresh CLI daemons on one LAN: Bob, write on team G, G write on D, holds D and G; he gets G within seconds but never D (role none, `not_held`), through restarts. Untraced.
> Priority: normal
> Tags: sync, osis

Steps (`osis` daemons `serve` for alice, bob, dave, LAN on; all made fresh): `alice contact add` Bob's and Dave's contact links; `D=create --in me`, `G=create --actor --in me`; `grant D G write`, `grant G BOB write`, `grant D DAVE read`; `bob hold D`, later `bob hold G`. Dave gets D at once; Bob gets G, never D: `bob role D` stays `none` for minutes, after `bob sync` and after restarting Bob's daemon. Alice's `actors D` lists Bob through G. In an earlier session with the same grants, where Bob and Alice already shared other things, `bob hold D` gave write within 5 s.

Cause not traced: whether Alice is ever asked for D by Bob's node, and whether she judges his membership through G when she serves it. Trace with `OSIS_NODE_TRACE=all` on both daemons.

Blocks checking by hand that D's readers are shown Bob's grant on G once he writes D (the sync test `hostile::a_member_is_shown_where_it_acts` checks it in the harness).
