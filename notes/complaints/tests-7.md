# tests-7
> Summary: Heavy holds past their limit (epoch-model's TLC runs) kept a by-hand driver run waiting most of an hour, three times.

epoch-model's `./run.sh forkintake ...` holds ran 20+ minutes each, back to back, marked past their limit by `tools/heavy`; a 4-minute world-driver run at full size waited over 30 minutes each time. Would have helped: `tools/heavy` stopping (or refusing to queue a second) hold past its limit from the same branch, or TLC runs split so each fits the limit.
