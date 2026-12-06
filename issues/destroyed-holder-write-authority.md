# Code owes a holder's close
> Summary: spec/permissions.md §1 Close (a destroyed or un-made thing holds no role from its close, for validity, the roster and keys, for good; closing parts judged in the walk) is in the spec and roles-model `paths-close`, but osis-perm and the engine still count a closed holder's grants for validity and the roster, judge a destruction's right as content, and let `actor.0` true make an un-made thing an actor again.
> Priority: normal
> Tags: perm, engine, security

Finding 5 of notes/adversarial-review-1.md. Design: notes/write-path.md (Closes); model: core/test/roles-model/src/paths/close.rs.

Owed:
- osis-perm walk: a closing part kind (`PartKind`), grant-class, applying by admin along its path, falling as any grant-class part; from it every hop held by its thing gives nothing at a later `ts` (`at`, `lets`, `role_before`, finals); records' `expires` as closes. Parts resting on a hop held by G must share a component with G's closing parts (a pseudo-grant per closed thing that they rest on is one way). A destruction's right (`Names::Destroy`) is whether the walk applies it, not content's.
- osis-perm differential: run `paths-close` worlds against roles-model.
- Engine: give the walk an `actor.0` false part and a request on `created.0` as closing parts, and each record's `expires`; `is_actor` false once closed whatever `actor.0` says; the roster and effective roles from the walk's finals; evidence of a commit carries the closing parts of its path's holders (spec/permissions.md §4).
