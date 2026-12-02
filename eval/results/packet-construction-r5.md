# R5 construction check (labeller packets r5g-*)

24 blind packets: for each of 12 units, one packet cut from the vulnerable commit (`side: vuln`) and one from the fix
commit (`side: fix`), same assumption, same function. One labeller read each with the `construction/v2` rubric
(`real-shape` or `false-by-construction`). Slot ids only; the key is private.

| expected | read as real-shape | read as false-by-construction |
|---|---|---|
| vuln side (12) | 10 | 2 |
| fix side (12) | 0 | 12 |

Agreement with construction: **22 / 24 = 91.7 %**. The fix side is read as false in 12 of 12 packets. The two vuln-side
misses are units `sol-metadao-proposal-settle` and `sol-mango3-orderbook-sides`; both are DEV units and both are
`gt-unmapped` or `gt-shared-helper` strata in `eval/results/dev-r5-v5.json` (the ground-truth span is a helper or maps to no
instruction), which is consistent with a reader who cannot find the flaw in the slice. One reader only: no kappa. Not used for
tuning.
