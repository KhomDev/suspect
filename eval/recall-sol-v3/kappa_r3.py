"""Recompute both R3 kappa tables from the committed packet and the private label files.

    python eval/recall-sol-v3/kappa_r3.py           # print the tables
    python eval/recall-sol-v3/kappa_r3.py --check   # also assert the stored numbers match

Offline: reads eval/recall-sol-v3/relabel-packet/packet.json and
_orchestration/private/suspect-labels/{relabel-r3.json,kappa-r3-d10.json}. No network.
"""
from __future__ import annotations

import json
import pathlib
import sys

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parents[1]
PRIV = ROOT.parents[1] / "_orchestration" / "private" / "suspect-labels"


def kappa(pairs: list[tuple[str, str]]) -> tuple[float, float, float, int]:
    n = len(pairs)
    po = sum(1 for a, b in pairs if a == b) / n
    cats = sorted({a for a, _ in pairs} | {b for _, b in pairs})
    pe = sum((sum(1 for a, _ in pairs if a == c) / n) * (sum(1 for _, b in pairs if b == c) / n)
             for c in cats)
    k = (po - pe) / (1 - pe) if pe < 1 else 0.0
    return po, pe, k, sum(1 for a, b in pairs if a == b)


def main() -> int:
    ok = True

    res = json.loads((PRIV / "relabel-r3.json").read_text(encoding="utf-8"))
    packet = json.loads((HERE / "relabel-packet" / "packet.json").read_text(encoding="utf-8"))
    assert len(packet["units"]) == len(res["units"]), "packet and private result disagree on n"
    pairs = [(u["reader_a"], u["reader_b"]) for u in res["units"].values()]
    po, pe, k, agree = kappa(pairs)
    print(f"D1 relabel: n={len(pairs)} agree={agree} po={po:.3f} pe={pe:.3f} kappa={k:.3f}")
    if abs(round(k, 4) - res["kappa"]) > 1e-9:
        print(f"  MISMATCH: stored kappa {res['kappa']} != recomputed {round(k, 4)}")
        ok = False

    d10 = json.loads((PRIV / "kappa-r3-d10.json").read_text(encoding="utf-8"))
    p3 = [(r["reader_a"], r["reader_b"]) for r in d10["rows"]]
    po3, pe3, k3, a3 = kappa(p3)
    yn = [(a, b) for a, b in p3 if a != "unclear" and b != "unclear"]
    po2, pe2, k2, a2 = kappa(yn) if yn else (0.0, 0.0, 0.0, 0)
    print(f"D10 3-way: n={len(p3)} agree={a3} po={po3:.3f} pe={pe3:.3f} kappa={k3:.3f}")
    print(f"D10 committed-only: n={len(yn)} agree={a2} po={po2:.3f} pe={pe2:.3f} kappa={k2:.3f}")
    for name, got, want in (("kappa_3way", k3, d10["kappa_3way"]),
                            ("kappa_yes_no_only", k2, d10["kappa_yes_no_only"])):
        if abs(round(got, 4) - want) > 1e-9:
            print(f"  MISMATCH {name}: stored {want} != recomputed {round(got, 4)}")
            ok = False

    print("CHECK OK" if ok else "CHECK FAILED")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
