# osis-perm and roles-model read two random worlds apart
> Summary: Of 400,000 worlds of `live::kept_as_the_model_reads_it_large`, seeds from 1,000,000 on, two differ: one in which things a hidden commit matters on, one in whether acts that hold each other up are undecided or stand. The property's own 200,000 pass.
> Priority: normal
> Tags: perm, tests

Untraced; which side is right is not known. Neither is about sets of keys: each actor in them has one succession, or a closing one, on its first set, and both differ just so before sets were named by successions (`5db449b75f`, given the same worlds).
- `WORLD=1388068 cargo test -p osis-perm --test it -- --ignored kept_in_world`: `matters: the model {}, perm {50}`. A revoke of itself and a grant by actor 2 with replaced keys, words naming it by actors 1 and 3, actor 1 closed.
- `WORLD=1356389`: with one succession of actor 1 (5) and a vouch (8) come in one batch, the model has the first grants, a revoke of actor 2 (13) and one of actor 1 (10) undecided in the node's own reading, perm has the grants and 13 stand and 10 fall. The node trusted 13 before.
