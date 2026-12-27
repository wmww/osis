# A purge made before hearing of a grant without history does not reach the grantee
> Summary: A writer that has not heard of a grant without history purges a value. The grantee holds that value in the state it was given, but the request is sealed under the key from before its grant and is passed on to it by nobody. It reads the purged value for good.
> Priority: normal
> Tags: security, engine, keys, purge, tess-call

Test: osis-sync `retention::repro_a_purge_reaches_one_granted_without_history` (ignored on this). Node 0 grants node 2 read without history; node 1, a writer cut off, purges "secret"; all meet. Nodes 0 and 1 read the value before it, node 2 "secret".

Cause, checked by reading: `State::passes_on` hands on no content part opened only under a key of a lower floor (spec/keys.md §10 Passing on), and `purge.0` counts as content (`is_content`). The snapshot node 2 was given carries the value. The writers write another without it, but that takes nothing from node 2's own copy: only the request does. `addenda.0` is no content there, so goes on.

Directions:
- **Pass `purge.0` on whatever the floor**, as `addenda.0`: one word in `is_content`. The grantee then sees that commit's header: its author, time, the aspects it wrote and the stamps it purged, though it was made before its writer heard of the grant. spec/keys.md §10 says a header reaches nobody its parts may not.
- **A writer that may purge the value asks again** under the new key. Nothing from before the grant shows, but where nobody left may purge it, it stays.

For Tess: whether a grantee without history may see such a request.
