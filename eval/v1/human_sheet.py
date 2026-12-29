import argparse
import html
import json
import re
from pathlib import Path

from candidates import HERE
from sample import rank

AROUND = 9
MOST_MENTIONS = 14
CHOICES = (("correct", "Correct"), ("wrong", "Wrong"), ("ambiguous", "Cannot tell"))
QUESTION = {
    "binding": "Does the source tie these two accounts in the way stated, under the stated condition?",
    "unbound": "Is it true that this program's own source does not check this account (or checks it only as stated)?",
    "disagreement": "Do the first instructions enforce the relation, and does the last one not enforce it?",
    "no_signer": "Can this instruction move tokens or lamports without any account having signed?",
    "unknown": "Does the cited line hold what is described, so that a check there cannot be read from that line alone?",
}
READING_RULES = (
    "\"No check was found\" is about this program's own source. A check made only inside another program that it calls does not make it false.",
    "\"By cpi-callee\" means that the program it calls enforces the tie. SPL Token's transfer, for example, fails unless both token accounts have the same mint and the authority may spend from the source.",
    "<code>mut</code> says that an account is writable. It is not a check of which account it is.",
    '"Always" means on every path that succeeds. "Sometimes" needs the stated condition to be right.',
    "<code>x.owner</code> is the <code>owner</code> field stored in account x. \"Program that owns x\" is the program that owns the account.",
    "A disagreement claim stays true when another, different check makes the gap harmless.",
    "The yellow lines are the ones the claim cites. The link opens the whole file at the same commit.",
)
STYLE = """
:root{color-scheme:light dark;--line:#8884;--mark:#f5c51855}
body{font:16px/1.5 system-ui,sans-serif;max-width:60rem;margin:0 auto;padding:1rem 1rem 6rem}
section{border-top:1px solid var(--line);padding:1.5rem 0}
h2{font-size:1.1rem;margin:0 0 .5rem}
pre{font:13px/1.45 ui-monospace,Consolas,monospace;overflow-x:auto;border:1px solid var(--line);border-radius:6px;padding:.5rem;margin:.3rem 0 1rem}
pre mark{background:var(--mark);color:inherit}
fieldset{border:0;padding:0;margin:0;display:flex;gap:.5rem;flex-wrap:wrap}
label{border:1px solid var(--line);border-radius:6px;padding:.5rem 1rem;cursor:pointer}
label:has(:checked){outline:2px solid currentColor}
textarea{width:100%;box-sizing:border-box;margin-top:.5rem;font:inherit}
footer{position:fixed;inset:auto 0 0 0;background:Canvas;border-top:1px solid var(--line);padding:.7rem 1rem;display:flex;gap:1rem;align-items:center;justify-content:center}
button{font:inherit;padding:.5rem 1rem}
"""
SCRIPT = """
const key='suspect-g3-'+document.body.dataset.round,ids=[...document.querySelectorAll('section')].map(s=>s.id);
const saved=JSON.parse(localStorage.getItem(key)||'{}');
const show=()=>{const n=ids.filter(i=>saved[i]&&saved[i].label).length;count.textContent=n+' of '+ids.length+' answered';save.disabled=n<ids.length};
for(const s of document.querySelectorAll('section')){const now=saved[s.id]||{};
 for(const r of s.querySelectorAll('input')){r.checked=now.label===r.value;r.onchange=()=>{saved[s.id]={...saved[s.id],label:r.value};keep()}}
 const t=s.querySelector('textarea');t.value=now.note||'';t.oninput=()=>{saved[s.id]={...saved[s.id],note:t.value};keep()}}
const keep=()=>{localStorage.setItem(key,JSON.stringify(saved));show()};
save.onclick=()=>{const rows=ids.map(id=>({id,label:saved[id].label,note:saved[id].note||''}));
 const a=document.createElement('a');a.href=URL.createObjectURL(new Blob([JSON.stringify({round:+document.body.dataset.round,scored_by:'human',answers:rows},null,1)]));a.download='g3_answers.json';a.click()};
show();
"""


def excerpt(lines: list[str], first: int, last: int) -> str:
    start, stop = max(1, first - AROUND), min(len(lines), last + AROUND)
    out = []
    for number in range(start, stop + 1):
        text = html.escape(f"{number:5} {lines[number - 1]}")
        out.append(f"<mark>{text}</mark>" if first <= number <= last else text)
    return "<pre>" + "\n".join(out) + "</pre>"


def mentions(root: Path, claim: dict) -> str:
    names = re.findall(r"account `(\w+)`", claim["claim"])[:1]
    if not names or claim["type"] not in ("unbound", "binding"):
        return ""
    found = []
    for path in sorted((root / "src").rglob("*.rs")):
        for number, line in enumerate(path.read_text(encoding="utf-8", errors="replace").splitlines(), 1):
            if re.search(rf"\b{names[0]}\b", line):
                found.append(f"{path.relative_to(root).as_posix()}:{number}  {line.strip()[:140]}")
    shown = "\n".join(found[:MOST_MENTIONS])
    more = f"\n... and {len(found) - MOST_MENTIONS} more" if len(found) > MOST_MENTIONS else ""
    return f"<details><summary>Every line with `{names[0]}` ({len(found)})</summary><pre>{html.escape(shown + more)}</pre></details>"


def section(number: int, claim: dict, clones: Path) -> str:
    root = clones / claim["repo"].replace("/", "__") / claim["root"]
    places = []
    for place in claim["places"][:4]:
        file, _, span = place.rpartition(":")
        first, _, last = span.partition("-")
        first, last = int(first), int(last or first)
        lines = (root / file).read_text(encoding="utf-8", errors="replace").splitlines()
        inside = f"{claim['root']}/{file}".removeprefix("./")
        link = f"https://github.com/{claim['repo']}/blob/{claim['commit']}/{inside}#L{first}-L{last}"
        places.append(f'<a href="{html.escape(link)}" target="_blank" rel="noreferrer">{html.escape(place)}</a>{excerpt(lines, first, min(last, first + 45))}')
    options = "".join(f'<label><input type="radio" name="{claim["id"]}" value="{value}"> {text}</label>' for value, text in CHOICES)
    text = re.sub(r"`([^`]+)`", r"<code>\1</code>", html.escape(claim["claim"]))
    return (
        f'<section id="{claim["id"]}"><h2>{number}. {html.escape(claim["repo"])}</h2><p>{text}</p>{"".join(places)}{mentions(root, claim)}'
        f'<p><b>{QUESTION[claim["type"]]}</b></p><fieldset>{options}</fieldset><textarea rows="1" placeholder="Note (optional)"></textarea></section>'
    )


def main() -> None:
    parser = argparse.ArgumentParser(description="Write the G3 sheet that a person scores without seeing any AI label.")
    parser.add_argument("--round", required=True, type=int)
    parser.add_argument("--clones", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path)
    args = parser.parse_args()
    claims = json.loads((HERE / f"g2_round{args.round}_sample.json").read_text(encoding="utf-8"))["claims"]
    count = json.loads((HERE / "gates.json").read_text(encoding="utf-8"))["g3"]["claims"]
    drawn = sorted(claims, key=lambda claim: rank(f"G3|{claim['id']}"))[:count]
    body = "".join(section(number, claim, args.clones) for number, claim in enumerate(drawn, 1))
    args.out.write_text(
        f'<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>suspect G3</title><style>{STYLE}</style>'
        f'<body data-round="{args.round}"><h1>{count} claims to check</h1><p>Each claim was made by <code>suspect</code> about a public program. '
        "Read the source, not the claim's confidence. If any part is false, choose Wrong. If the source does not settle it, choose Cannot tell. "
        "About two minutes each. Answers are kept in this browser. When all are answered, save the file and give it to the session.</p>"
        f"<details open><summary>How to read a claim</summary><ul>{''.join(f'<li>{rule}</li>' for rule in READING_RULES)}</ul></details>"
        f'{body}<footer><span id="count"></span><button id="save">Save answers</button></footer><script>{SCRIPT}</script></body></html>',
        encoding="utf-8",
        newline="\n",
    )
    print(args.out, len(drawn), "claims")


if __name__ == "__main__":
    main()
