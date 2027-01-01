# What a node writes as the public on two things may be tied by its stamps
> Summary: An actor's stamps rise over all it wrote. The public is everybody, so whoever writes as it ahead of time on one thing may see by a write on another that its writer holds the first.
> Priority: low
> Tags: security, engine, spec, tess-call

By reading, not run. A node writes as the public where nobody else of its actors may (`State::writer`). Its next commit as the public is above all the public wrote that it holds, on whatever thing (spec/crdt.md §2.2 Next stamp). For any other actor that says nothing, as its writes show who it is. But:
- M writes as the public on X, some minutes ahead of time (up to `MAX_DRIFT`). N reads X, and then writes as the public on Y. The stamp there is one above M's, so who reads Y knows that its writer holds X.

**What the rule is for**: a succession has to beat all its actor wrote, and the public has none. An actor's ephemeral signals have to rise, as who forgot which it delivered drops those stamped no later than one it forgot (spec/sync-compaction.md §2 Delivered once); nothing holds such a signal, so its thing alone does not say. And what one node writes as one actor is in the order written over all things.

**Choice**: give up the last, so that a commit beats what is held on its things and the signals its node fired on them, and a succession alone all its actor's. Or leave it, and say that writes as the public can be tied.
