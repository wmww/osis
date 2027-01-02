# A u64 past the largest int is stored as another number
> Summary: `Codec` writes a `u64` above `i64::MAX` as `i64::MAX`, and says nothing. An app keeping a random 64-bit number in one loses half of them.
> Priority: low
> Tags: schema, api

`Codec::to_value` of `u64` (core/schema/src/codec.rs), and `Value::uint`, which cannot fail: an osis int is an i64 (spec/data-model.md). Generated types have `i64` alone, so this meets only a `Codec` written by hand, or a `BTreeMap<u64, _>` given as it is. Core's own numbers stay below, and its times mean "never" there (`FOREVER`).

Direction: no `Codec` for `u64` in the public API, a type of its own for core's numbers; or a write that refuses it, which takes a `to_value` that can fail.
