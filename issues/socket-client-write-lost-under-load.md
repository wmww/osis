# A socket client's write fails OutcomeUnknown under load
> Summary: osis `port::a_socket_client_over_a_real_socket` failed in a gate at load 40 (passes alone): the client's commit over a real unix socket returned `OutcomeUnknown`, which the client gives when its connection is lost with the write in flight. Untraced: what dropped a local socket connection under load.
> Priority: normal
> Tags: osis, tests

Failing assertion: core/osis/tests/it/port.rs:551, `x.commit().unwrap()`: `Err(OutcomeUnknown)` (gate of test-arch-crdt, a change to osis-crdt's tests alone). Three runs of the test alone pass in 2-4 s. `port/client.rs` fails every call in flight with `OutcomeUnknown` when the connection goes down (`fail_all`); so the connection to the local node went down mid-test. Cause unchecked: a wall-clock stall or keepalive bound on the real socket reached while the box was loaded is the first guess (the test runs on real time, not the manual clock).
