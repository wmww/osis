# A write asks of every role commit of its thing whether its keys went
> Summary: Each content write on a thing makes the drop verdict of every held role commit there a candidate, all unchanged, so a write costs a little for each role change and actor the thing ever had.
> Priority: normal
> Tags: engine, keys, performance

Test: engine `counts::many_actors_on_one_thing`, listed in `KNOWN` there ("drops <- keys: unspent": 20 at 8 actors, 164 at 80, for the second write in a row with no role change between).

Read, not traced: `State::keys_spent` (keys/read.rs) is read by the drop verdict of each role commit, through the cutoff `keys: unspent`, which something in a write makes due again; it comes out unchanged and nothing is judged, but each reader is looked at. Find what a write moves that `read_unspent` reads, and read less, or ask `keys_spent` once a thing.
