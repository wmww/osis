# A shrink's failure class ignores where the panic was
> Summary: `osis_base::testenv::failure_class` reads the panic message alone, so every bare `.unwrap()` (and every assert sharing a message) of one run is one class: a shrink from one unwrap's failure may settle on another's (`shrinking`, used by the order harness and engine `seq_cold_seed`).
> Priority: low
> Tags: tests, base

The message of `called \`Result::unwrap()\` on an \`Err\` value: ...` collapses to one class wherever it was raised; engine `seq_cold_edits` has a dozen such unwraps in its step loop. A fix: count the panic's location (file:line, recorded by testenv's panic hook) in the class, with the message.
