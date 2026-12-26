#!/usr/bin/env python3
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

ECOSYSTEMS = [
    ('foundry', 'eval/r9/map_packet_foundry.jsonl', 'eval/r9/labels_foundry_adjudicated.jsonl', 'eval/r11/map_population_foundry_r11.jsonl'),
    ('vyper', 'eval/r9/map_packet_vyper.jsonl', 'eval/r9/labels_vyper_adjudicated.jsonl', 'eval/r11/map_population_vyper_r11.jsonl'),
    ('move', 'eval/r10/map_packet_move.jsonl', 'eval/r10/labels_move_adjudicated.jsonl', 'eval/r11/map_population_move_r11.jsonl'),
    ('cosmwasm', 'eval/r10/map_packet_cosmwasm.jsonl', 'eval/r10/labels_cosmwasm_adjudicated.jsonl', 'eval/r11/map_population_cosmwasm_r11.jsonl'),
]


def load_jsonl(p):
    return [json.loads(l) for l in (ROOT / p).read_text(encoding='utf-8').splitlines() if l.strip()]


def match_disagreement(c, r11_d):
    d = c['disagreement_json']
    st = d['state_type']
    return [
        r for r in r11_d
        if r['program'] == c['program'] and (
            r['disagreement_json']['state_type'] == st
            or r['disagreement_json']['state_type'].endswith('::' + st)
        )
    ]


def main():
    by_eco = {}
    totals = {
        'total_cells': 0,
        'unchanged': 0,
        'changed': 0,
        'disappeared': 0,
        'by_baseline_verdict': {
            'correct': {'unchanged': 0, 'changed': 0, 'disappeared': 0},
            'incorrect': {'unchanged': 0, 'changed': 0, 'disappeared': 0},
            'ambiguous': {'unchanged': 0, 'changed': 0, 'disappeared': 0},
        },
    }
    for eco, pkt_p, adj_p, pop_p in ECOSYSTEMS:
        pkt = load_jsonl(pkt_p)
        adj = {r['cell_id']: r for r in load_jsonl(adj_p)}
        pop = load_jsonl(pop_p)
        pop_by_id = {r['cell_id']: r for r in pop}
        pop_by_inst_acc = {}
        pop_by_inst_span = {}
        pop_by_span_acc = {}
        r11_d = [r for r in pop if r['claim_type'] == 'disagreement']
        for r in pop:
            pop_by_inst_acc.setdefault((r['program'], r.get('instruction'), r.get('account')), []).append(r)
            pop_by_inst_span.setdefault((r['program'], r.get('instruction'), r.get('source_span')), []).append(r)
            pop_by_span_acc.setdefault((r['program'], r.get('source_span'), r.get('account')), []).append(r)

        eco_stats = {
            'total_cells': 0,
            'unchanged': 0,
            'changed': 0,
            'disappeared': 0,
            'by_baseline_verdict': {
                'correct': {'unchanged': 0, 'changed': 0, 'disappeared': 0},
                'incorrect': {'unchanged': 0, 'changed': 0, 'disappeared': 0},
                'ambiguous': {'unchanged': 0, 'changed': 0, 'disappeared': 0},
            },
        }
        cell_rows = []
        for c in pkt:
            lb = adj[c['cell_id']]
            bv = lb['verdict']
            rc = lb.get('root_cause', 'none')
            status = 'disappeared'
            after_claim = None
            after_type = None
            match_kind = None

            if c['cell_id'] in pop_by_id:
                r = pop_by_id[c['cell_id']]
                after_claim = r['claim_text']
                after_type = r['claim_type']
                status = 'unchanged' if after_claim == c['claim_text'] else 'changed'
                match_kind = 'exact_id'
            elif c['claim_type'] == 'disagreement':
                cands = match_disagreement(c, r11_d)
                if cands:
                    exact = [r for r in cands if r['claim_text'] == c['claim_text']]
                    if exact:
                        status = 'unchanged'
                        after_claim = exact[0]['claim_text']
                    else:
                        status = 'changed'
                        after_claim = ' || '.join(r['claim_text'] for r in cands)
                    after_type = 'disagreement'
                    match_kind = 'disagreement_state_type'
            else:
                k1 = (c['program'], c.get('instruction'), c.get('account'))
                k2 = (c['program'], c.get('instruction'), c.get('source_span'))
                k3 = (c['program'], c.get('source_span'), c.get('account'))
                cands = pop_by_inst_acc.get(k1) or pop_by_inst_span.get(k2) or pop_by_span_acc.get(k3) or []
                same_type = [r for r in cands if r['claim_type'] == c['claim_type']]
                if same_type:
                    r = same_type[0]
                    after_claim = r['claim_text']
                    after_type = r['claim_type']
                    status = 'unchanged' if after_claim == c['claim_text'] else 'changed'
                    match_kind = 'same_stratum'
                elif c['claim_type'] == 'unbound':
                    bindings = [r for r in cands if r['claim_type'] == 'binding']
                    if bindings:
                        r = bindings[0]
                        after_claim = r['claim_text']
                        after_type = 'binding'
                        status = 'changed'
                        match_kind = 'reclassified_unbound_to_binding'

            eco_stats['total_cells'] += 1
            eco_stats[status] += 1
            eco_stats['by_baseline_verdict'][bv][status] += 1
            totals['total_cells'] += 1
            totals[status] += 1
            totals['by_baseline_verdict'][bv][status] += 1
            cell_rows.append({
                'cell_id': c['cell_id'],
                'program': c['program'],
                'claim_type': c['claim_type'],
                'instruction': c.get('instruction'),
                'account': c.get('account'),
                'source_span': c.get('source_span'),
                'baseline_verdict': bv,
                'baseline_root_cause': rc,
                'status': status,
                'match_kind': match_kind,
                'after_claim_type': after_type,
                'before_claim': c['claim_text'],
                'after_claim': after_claim,
            })
        by_eco[eco] = {'summary': eco_stats, 'cells': cell_rows}

    report = {
        'schema': 'suspect.eval.r11-matched-replay/v2',
        'note': 'Reports unchanged, changed, and disappeared separately. No changed or disappeared cell is automatically called fixed or preserved without source verification.',
        'totals': totals,
        'ecosystems': by_eco,
    }
    out = ROOT / 'eval/r11/matched_replay_r11.json'
    out.write_text(json.dumps(report, indent=2) + '\n', encoding='utf-8')
    print(json.dumps({'totals': totals, 'by_eco': {k: v['summary'] for k, v in by_eco.items()}}, indent=2))


if __name__ == '__main__':
    main()
