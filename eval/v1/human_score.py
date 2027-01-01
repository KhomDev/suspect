import argparse
import json
from collections import Counter
from pathlib import Path

from candidates import HERE
from sample import rank


def main() -> None:
    parser = argparse.ArgumentParser(description="Score the G3 answers that a person saved from the sheet.")
    parser.add_argument("--answers", required=True, type=Path)
    args = parser.parse_args()
    saved = json.loads(args.answers.read_text(encoding="utf-8"))
    gate = json.loads((HERE / "gates.json").read_text(encoding="utf-8"))["g3"]
    claims = json.loads((HERE / f"g2_round{saved['round']}_sample.json").read_text(encoding="utf-8"))["claims"]
    drawn = sorted((claim["id"] for claim in claims), key=lambda claim: rank(f"G3|{claim}"))[: gate["claims"]]
    labels = {answer["id"]: answer["label"] for answer in saved["answers"]}
    if saved["scored_by"] != "human" or sorted(labels) != sorted(drawn):
        raise SystemExit("these are not a person's answers to exactly the claims on the sheet")
    if not set(labels.values()) <= {"correct", "wrong", "ambiguous"}:
        raise SystemExit("an answer is not one of the three choices")
    correct = Counter(labels.values())["correct"]
    result = {
        "scored_by": "human",
        "round": saved["round"],
        "claims": len(drawn),
        "correct": correct,
        "passed": correct >= gate["min_correct"],
        "answers": saved["answers"],
    }
    (HERE / "g3_result.json").write_text(json.dumps(result, indent=1) + "\n", encoding="utf-8", newline="\n")
    print({key: value for key, value in result.items() if key != "answers"})


if __name__ == "__main__":
    main()
