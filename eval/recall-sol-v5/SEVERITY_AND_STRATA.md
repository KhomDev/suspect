# Severity and strata (R5)

New units by severity at source: {'critical': 7, 'high': 9, 'medium': 12}. None below Medium, so the `below-threshold` stratum is empty.

| stratum | count | note |
|---|---|---|
| below-threshold | 0 | |
| judged-unconfirmed | 0 | no tier J units this round |
| gt-shared-helper | 0 listed in the inventory | **candidates, if the build session adopts the stratum:** 7: `sol-phx-limit-crosses-book`, `sol-phx-seat-market-binding`, `sol-mango3-orderbook-sides`, `sol-mango3-perp-overflow`, `sol-gamma-freq-swap-dos`, `sol-gamma-vol-index`, `sol-gamma-vol-bypass` (`instruction_level = false`: the GT is a helper or library function reached from several entry points) |

Primary set (pooled v1-v5): 103 units total, 4 non-primary (the four v1 judged-unconfirmed units), **99 primary**; 92 if the gt-shared-helper stratum is adopted and the candidates above are excluded.

Targets: primary >= 110 (short by 11); production DEV >= 15 from >= 5 clusters (**met: 28 from 14 clusters**, of which 13 from 6 clusters are new in R5; excluding judged-contest tier J units 26 from 12 clusters); new production share >= 50% (**100%**); FINAL counted >= 50 (**28, short by 22**; 22 of them production).
