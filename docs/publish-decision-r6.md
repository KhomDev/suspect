# F2 decision memo: publish suspect 0.2.0? (R6)

For KhomDev. Do not publish from this memo.

## Options

1. **Publish suspect 0.2.0 to crates.io now** (map + confirm, generators off).
2. **Reserve the name only** (yank-free placeholder or docs-only crate).
3. **Wait**.

## Trade-offs

| | Publish 0.2.0 now | Reserve name | Wait |
|---|---|---|---|
| Name risk | Low if published | Low if reserved | The name `suspect` was free as of 2026-12-10; waiting keeps the risk |
| Honest product | Map is measured for body resolution; confirm is new and Route L covers one mechanism; generators still lose to a checklist | No product claim | Same |
| Held-out numbers | Still none (no V1/FINAL) | n/a | Still none |
| Human labels | Still none for confirm precision or map-cell accuracy | n/a | Still none |
| Support load | Users may expect confirm to work on real programs; today most DEV units are `no-checkable-effect` | Minimal | None |

## Recommendation [Likely]

**Wait**, or at most **reserve the name**, until:
- fixture polarity under Amendment 9 is green (insecure confirmed, secure refuted) with a realism-gate install;
- D_dev is reported under A9 (even as a miss);
- at least one human-reader precision sample exists for map cells or `confirmed` results;
- the README leads with a held-out or MAP-PUBLIC accuracy number, not only body-resolution.

Publish 0.2.0 only when those are true and KhomDev explicitly approves a release (tag + crates.io).
