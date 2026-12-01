# Schema validity limits are not in the spec
> Summary: osis-schema refuses schemas past `MAX_EXPAND` 64, `MAX_TYPE_DEPTH` 256, `MAX_INSTANCES` 10 000, `MAX_CHECK_WORK` 100 000, `MAX_NEST` 64 and `MAX_CHECK_DEPTH` (core/schema/src/schema.rs), but no spec states them, so another implementation could accept a schema osis refuses.
> Priority: normal
> Tags: spec, schema

Whether a schema is valid must be the same everywhere. State the limits (or a work bound that replaces them) in the spec section defining schemas (spec/data-model.md), checked against notes/arbitrary-values.md (what 0 and infinity do), and update notes/arbitrary-values-table.md's row.
