# addresses_histories_large: a control fails nothing
> Summary: held-model `spec_addresses::addresses_histories_large` asserts each control rule fails some random history; `public_through_holders: false` fails none of seeds 0..300 (deterministic), so the property fails on main.
> Priority: normal
> Tags: tests, held-model

- Seen: `Rule { public_through_holders: false, ..Rule::FIX }: 0 of 300 seeds fail` (`cover: Independent` fails 27).
- The histories never reach the case the control breaks (the hand worlds may). Either the generator should reach it, or the control belongs only to a hand world and leaves the large list.
