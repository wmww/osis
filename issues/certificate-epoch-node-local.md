# A record's certificate epoch is each node's own newest sync epoch
> Summary: A record that no evidence names is filed under the newest sync epoch the node knows (spec/crypto.md §4). Two nodes that disagree on it each keep the record blob the other drops, and waits on the unit never end. Whether honest nodes holding the same commits can disagree is open.
> Priority: low
> Tags: sync, security, keys-rethink

Seen once, with a role part missing at a blind store (fixed). With the same commits held, the two nodes agreed.

Sync's current epochs come from the thing's held role commits, which every node on the unit has at quiet. But two inputs come from elsewhere: whether the rotator's path counts (§9), and its holders' keysets (§5). If those can differ, the epoch needs a rule that reads the thing's own role commits only, modelled first.
