# Panel construction precision

Review prompt §4.0. Construction precision asks: did the generator read the
code correctly? It does **not** ask whether there is a bug.

- Population: every hypothesis the three implemented generators emit on the
  eight-program Anchor panel (32 at the R1 freeze: SX01 19, SX02 7, SX06 6;
  fewer than 30 per generator).
- Draw: all items, ordered by a shuffle with the committed seed `20261201`.
- Readers: two independent AI readers, each blinded to the other and to the
  rank. Each reads the pinned program source and labels the item:
  - `real`: the generator's factual premise (instructions, accounts, fields,
    relations, write sets, co-update counts) is literally true in the code;
  - `false`: the code contradicts the premise;
  - `unclear`: the source is insufficient.
- This is AI labelling, not human labelling. No number here is a human label.
- A generator is enabled by default only if the Wilson lower bound of its
  `real` share is >= 50% (operator to confirm). A generator with n<5 is
  reported as counts only and is not enabled by default.

The packet and per-item mapping are private (`_orchestration/private/suspect/
panel-precision/`) because they quote code slices; only the aggregate numbers
are published here.

## Result

See the appended result section after the two readers return.
