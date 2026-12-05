# Drop the salt field from LINK
> Summary: A piece's prefix salt is its piece salt, derived from its thing's dedup secret and its blob key (spec/crypto.md §6), so a LINK's 16-byte salt field repeats what its key and thing give: dropping it saves 17 B per link. Optional.
> Priority: low
> Tags: crypto, engine

- Readers of a link's salt: reuse (`Framing::keeps`, a link carried verbatim bears its prefix's salt) and nothing else since delete keys went; both can derive it.
- What it takes: the LINK format and its vectors (spec/data-model.md §5-§6, spec/crypto.md §6), the sites reading `Link::salt`.
