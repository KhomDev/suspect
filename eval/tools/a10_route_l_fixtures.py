#!/usr/bin/env python3
"""Amendment 10 fixture measurement for Route L (suspect confirm).

Runs the insecure SX08 twin through `suspect confirm`, records the secure twin's
scan-level outcome, and cross-runs the insecure harness against the secure
binary (A10.3). Builds come from eval/tools/route_l_fixture_build.sh.

usage: a10_route_l_fixtures.py --build <fxbuild> --suspect <bin> --out <json>
"""
import argparse, json, os, re, shutil, subprocess, sys, tempfile


def sh(cmd, cwd=None, env=None):
    p = subprocess.run(cmd, cwd=cwd, env=env, capture_output=True, text=True)
    return p.returncode, p.stdout, p.stderr


def declare_id(prog):
    src = open(os.path.join(prog, "programs/pool/src/lib.rs")).read()
    return re.search(r'declare_id!\("([^"]+)"\)', src).group(1)


def scan(suspect, prog):
    rc, out, err = sh([suspect, "scan", prog, "--json", "--experimental", "--budget", "50"])
    if rc != 0:
        sys.exit("scan failed: " + err)
    return json.loads(out)["hypotheses"]


def line_val(stdout, key):
    for l in stdout.splitlines():
        if l.startswith(key):
            return l[len(key):].strip()
    return ""


def classify(stdout, gate_state):
    """A9.2 as amended by A10.2; same order as interpret_initialisation."""
    control, attack = line_val(stdout, "control="), line_val(stdout, "attack=")
    setup = lambda v: v.startswith(("err:load", "err:airdrop", "err:prefund"))
    if setup(control) or setup(attack):
        return "unconfirmed", "inconclusive-effect"
    if control.startswith("err"):
        return "unconfirmed", "control-failed"
    if attack.startswith("ok") or "lamport" in attack.lower() or "Constraint" in attack:
        return "refuted", None
    if attack.startswith("err"):
        if gate_state != "passed":
            return "unconfirmed", "harness-gate-failed"
        return "confirmed", None
    return "unconfirmed", "inconclusive-effect"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--build", required=True)
    ap.add_argument("--suspect", required=True)
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    ins = os.path.join(a.build, "sx08-lifecycle")
    sec = os.path.join(a.build, "sx08-lifecycle-fixed")
    work = tempfile.mkdtemp(prefix="a10-")
    env = dict(os.environ)
    env.setdefault("CARGO_TARGET_DIR", os.path.join(work, "runner-target"))

    # Insecure twin: the real suspect confirm path.
    hyps = scan(a.suspect, ins)
    init = [h for h in hyps if h["mechanism"] == "initialisation"]
    hid = init[0]["id"]
    emit_ins = os.path.join(work, "insecure")
    rc, out, err = sh([a.suspect, "confirm", hid, "--program", ins, "--emit", emit_ins,
                       "--location", "local"], env=env)
    if rc != 0:
        sys.exit("confirm failed: " + err)
    rin = json.loads(out)

    # Secure twin, scan level.
    shyps = scan(a.suspect, sec)
    sec_init = [h for h in shyps if h["mechanism"] == "initialisation"]

    # Secure twin, cross-run of the insecure harness (A10.3.2).
    emit_sec = os.path.join(work, "secure")
    shutil.copytree(emit_ins, emit_sec, ignore=shutil.ignore_patterns("confirm.json"))
    hp = os.path.join(emit_sec, "route_l_initialisation.rs")
    h = open(hp).read()
    ins_id, sec_id = declare_id(ins), declare_id(sec)
    ins_so = os.path.join(ins, "target/deploy/pool.so")
    sec_so = os.path.join(sec, "target/deploy/pool.so")
    assert h.count(ins_id) == 2 and h.count(ins_so) == 2, "harness shape changed"
    h = h.replace(ins_id, sec_id).replace(ins_so, sec_so)
    open(hp, "w").write(h)
    grc, gout, gerr = sh(["realism-gate", "check", emit_sec])
    gate_state = "passed" if grc == 0 else "failed"
    shutil.copy(hp, os.path.join(emit_sec, "runner/src/main.rs"))
    rrc, rout, rerr = sh(["cargo", "run", "--quiet"], cwd=os.path.join(emit_sec, "runner"), env=env)
    if "control=" in rout:
        xs, xr = classify(rout, gate_state)
    else:
        xs, xr = "unconfirmed", "toolchain-unavailable"

    decided = lambda s: s in ("confirmed", "refuted")
    ins_ok = rin["status"] == "confirmed"
    # A10.3: secure must be not confirmed at scan level (no hypothesis counts) and in the cross-run.
    sec_ok = xs != "confirmed"
    polarity = ins_ok and sec_ok
    res = {
        "schema": "suspect.eval.confirm-a10-fixtures/v1",
        "amendment": "eval/PREREGISTRATION_AMENDMENT_10_ROUTE_L_FIXTURES.md",
        "toolchain": {"solana_cli": "2.1.21", "anchor_lang": "=0.31.1", "litesvm": "=0.6.1",
                      "solana_sdk_runner": "=2.2.1", "realism_gate": sh(["realism-gate", "--version"])[1].strip()},
        "insecure": {
            "fixture": "examples/sx08-lifecycle",
            "hypothesis_id": hid,
            "status": rin["status"], "reason": rin.get("reason"),
            "observed": rin.get("observed"), "gate_state": rin["gate"]["state"],
            "note": rin.get("note"),
        },
        "secure": {
            "fixture": "examples/sx08-lifecycle-fixed",
            "scan_level": "no addressable hypothesis" if not sec_init else "has initialisation hypothesis",
            "scan_mechanisms": sorted({x["mechanism"] for x in shyps}),
            "cross_run": {"status": xs, "reason": xr,
                          "observed": "control=%s; attack=%s" % (line_val(rout, "control="), line_val(rout, "attack=")),
                          "gate_state": gate_state},
        },
        "D_fix": "%d/2" % (decided(rin["status"]) + decided(xs)),
        "polarity_holds": bool(polarity),
        "dev_runs": "not run: polarity failed (A9.6.1, A10.5)" if not polarity else "allowed (A9.6)",
    }
    with open(a.out, "w") as f:
        json.dump(res, f, indent=2, sort_keys=True)
        f.write("\n")
    print(json.dumps(res, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
