# A removal by an author new to the reader pends
> Summary: Alice, told of T0 by Bob's node 1, is removed by Bob's sibling node 2; the removal pends at her for good (`MissingChain(node 2)`): nothing T0's sync ID serves her carries node 2's authority (its grant on Bob's account), though spec/crypto.md §5 has a certificate blob go as the commit giving the newest read epoch does.
> Priority: normal
> Tags: sync, engine

osis-sync `holding::a_reader_judges_its_removal_by_a_signer_new_to_it_spec_crypto_5` (ignored) fails `nothing pends at Alice: [(c8e8.., MissingChain(node 2's tid))]`, also after an hour's run. It passed while a fire announced each grant to her (its evidence carried Bob's account's role entries). Probed after the run: Alice holds node 2's record, and Bob's account's roster at her names node 1 alone (at nodes 1 and 2 it names both): the grant on Bob's account to node 2, which the removal's judgement needs, never reaches her. Open: whether the removal's evidence names that grant's commit and no reader logs it under T0's sync ID, or the evidence leaves it out.
