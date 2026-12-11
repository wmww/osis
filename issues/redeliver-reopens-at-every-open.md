# Redelivery reopens every owed commit at every open
> Summary: `sync::redeliver` keeps what a commit was named for in memory (`Indexes::redeliver_found`), so every open names every commit still owed something and sync opens all its entries again, though the last reopening already brought what it could; a commit whose reopening brings nothing (a bad commit, an unchecked blob whose lists never resolve) costs that at every open for as long as entries name its blobs, and keeps its openings.
> Priority: low
> Tags: engine, sync

What stays owed after a reopening: a commit thrown out as bad again whose blob opened a part on a thing held whole (`Ground::Thing`), a blob that opens unchecked again (`Ground::Unchecked`: lists still away, commit not pending), a held commit's missing part the blob gives nothing for (`Ground::Part`). Each is bounded by the blobs entries name here (their rows go with `Engine::unnamed_blob`), so a peer writing such entries into units this node holds buys one reopening (open, examine) per blob per open, and their openings (`per_unit::opened`) stay while owed.

Direction: what the last reopening covered is durable (a row written by `Engine::redelivered`, the owed set it opened for), and the table names a commit where its verdict owes more than that row covers; the name itself stays memory (a lost name is found again since the row was not written). Then an open names only commits whose reopening never completed.
