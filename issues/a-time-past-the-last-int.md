# A time past the last int is stored as the last
> Summary: `Time` is a public `u64` of milliseconds, and its `Codec` writes one above `i64::MAX` as `i64::MAX`, unsaid. Both mean never, but what is read back is not what was written.
> Priority: low
> Tags: schema, api

An int is an i64 (spec/data-model.md). No other `Codec` writes another value than it was given: `u64` has none, and core's counts are `Uint`. It meets an app that writes an `Aspect<Time>`, a `codec_struct!` with a `Time`, or a client's `until`. An expiry and a link's `until` that late are refused, but not through a node elsewhere (core/osis/src/port/codec.rs): `Form` of `Time` and of `Duration` cuts them to `i64::MAX`, which passes.

Direction: a `Time` that is none past `i64::MAX`, by a private field and a constructor that can say no, as `Uint` has. Then the `Codec` and the `Form` are exact, and the checks of it go. It is mechanical and wide: about 220 constructions and as many reads of its field, in some 80 files, the app and the CLI among them.
