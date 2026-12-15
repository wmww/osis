# Arbitrary values
osis is an extremely general system, so any arbitrary threshold, grace period, etc is suspect.

There are exceptions. For example if two strategies are equally correct, but both have unacceptable performance characteristics in some situations, an arbitrary cutoff may switch between them. And in some rare cases there's no clear "correct" solution, so an arbitrary value gets selected as reasonable.

A useful razor when reaching for an arbitrary value is: what happens if the value is changed to 0 or infinity? If both would be incorrect, why is the arbitrary value always correct? If  one or both would be correct, why is the arbitrary value needed? Remember being correct most of the time is no better (and in some cases worse) than being incorrect all of the time.
