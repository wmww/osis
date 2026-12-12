# A pairing by link costs about twice the work of the grant alone
> Summary: Since pairing waits on the offer's link join, one pairing in osis-account's tests costs 2.7 to 5.4 G more instructions (`pairing_and_removing_a_node` 3.0 G to 7.5 G; an offer accepted with no node coming 0.4 G to 1.3 G), so osis-account/it went 48 G to 75 G and osis-app/it 271 G to 331 G, and their lines in tools/test_cost.txt were raised. Where the work goes is untraced.
> Priority: low
> Tags: accounts, sync, tests, performance

**Measured** (`tools/icount BIN -q --exact TEST`, main d1af89c89a against the link pairing): the added steps are minting the offer's link thing and its link, the new node's join over sync, the grants watch, and ending the link.

**Cause**: untraced. An offer that no node joins already costs 0.9 G more, so part is minting and ending the link at the offering node alone, before any sync.

**Direction**: count deliveries and settle rounds per pairing step (notes/test-harnesses.md, Measuring) to tell sync rounds from local work, then lower the two lines to 1.5x what is left.
