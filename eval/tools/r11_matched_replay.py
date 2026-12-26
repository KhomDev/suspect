#!/usr/bin/env python3
import json
from pathlib import Path

ECOSYSTEMS = [
    ('foundry', 'eval/r9/map_packet_foundry.jsonl', 'eval/r9/labels_foundry_adjudicated.jsonl', 'eval/r11/map_population_foundry_r11.jsonl'),
    ('vyper', 'eval/r9/map_packet_vyper.jsonl', 'eval/r9/labels_vyper_adjudicated.jsonl', 'eval/r11/map_population_vyper_r11.jsonl'),
    ('move', 'eval/r10/map_packet_move.jsonl', 'eval/r10/labels_move_adjudicated.jsonl', 'eval/r11/map_population_move_r11.jsonl'),
    ('cosmwasm', 'eval/r10/map_packet_cosmwasm.jsonl', 'eval/r10/labels_cosmwasm_adjudicated.jsonl', 'eval/r11/map_population_cosmwasm_r11.jsonl'),
]

FIX_MAP = {
    'cross_file_helper_span_file_mismatch': 'Fix 2: preserve callee helper file path in cross-file CosmWasm inlining',
    'vm_callback_no_signer_fp': 'Fix 3: exclude VM-only callbacks (reply/sudo/ibc_*) from no_signer',
    'share_object_as_invoke_sink': 'Fix 4: exclude transfer::share_object/public_share_object from invoke sinks',
    'param_name_keyed_relation_split': 'Fix 5: normalize Move signer/capability relation keys by semantic role/type',
    'sui_tx_context_sender_not_signer': 'Fix 6: count tx_context::sender(ctx)/ctx.sender() as declared signer',
    'by_value_struct_marked_writable': 'Fix 7: mark only &mut T (not by-value T) as writable/mut',
    'unqualified_state_type_collision': 'Fix 8: qualify Move state types by module::Type',
    'variable_shadowing_unbound_fp': 'Fix 9: track local let shadowing and cross-module assert_* helpers',
    'cross_module_assert_helper_miss': 'Fix 9: track local let shadowing and cross-module assert_* helpers',
    'interface_stub_parsed_as_contract': 'Fix 10: skip ellipsis-only Vyper interface stubs',
    'staticcall_classified_as_invoke_sink': 'Fix 11: exclude read-only staticcall from mutating invoke sinks',
    'multiline_assert_truncation': 'Fix 12: join parenthesized/bracketed multi-line Vyper assert statements',
    'inherited_modifier_miss': 'Fix 13: recognize _msgSender(), 2-hop modifiers, and cross-file inherited modifiers',
    'context_msgsender_or_2hop_modifier_miss': 'Fix 13: recognize _msgSender(), 2-hop modifiers, and cross-file inherited modifiers',
    'context_msgsender_miss': 'Fix 13: recognize _msgSender(), 2-hop modifiers, and cross-file inherited modifiers',
    'local_alias_miss': 'Fix 14: track local storage pointer and value aliases',
    'storage_alias_miss': 'Fix 14: track local storage pointer and value aliases',
    'custom_revert_helper_miss': 'Fix 15: treat custom .revertWith(...) library calls as reverting guards',
    'super_call_miss': 'Fix 16: resolve super.<fn>(...) to parent contract implementations',
    'compound_condition_false_binding': 'Fix 17: restrict field-to-signer extraction to direct comparisons & path-qualify duplicate contracts',
    'duplicate_contract_name_collision': 'Fix 17: restrict field-to-signer extraction to direct comparisons & path-qualify duplicate contracts',
}


def load_jsonl(p):
    return [json.loads(l) for l in Path(p).read_text(encoding='utf-8').splitlines() if l.strip()]


def match_disagreement(c, r11_d):
    d = c['disagreement_json']
    st = d['state_type']
    cands = [
        r for r in r11_d
        if r['program'] == c['program'] and (
            r['disagreement_json']['state_type'] == st
            or r['disagreement_json']['state_type'].endswith('::' + st)
        )
    ]
    return cands


def main():
    by_eco = {}
    totals = {
        'total_cells': 0,
        'baseline_correct': 0,
        'baseline_ambiguous': 0,
        'baseline_incorrect': 0,
        'correct_preserved': 0,
        'correct_regressed': 0,
        'incorrect_eliminated_or_fixed': 0,
        'incorrect_remaining': 0,
        'ambiguous_resolved_or_eliminated': 0,
        'ambiguous_unchanged': 0,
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
            if r.get('instruction') and r.get('source_span'):
                pop_by_inst_span.setdefault((r['program'], r.get('instruction'), r.get('source_span')), []).append(r)
            if r.get('source_span'):
                pop_by_span_acc.setdefault((r['program'], r.get('source_span'), r.get('account')), []).append(r)
        eco_stats = {
            'total_cells': len(pkt),
            'baseline_correct': 0,
            'baseline_ambiguous': 0,
            'baseline_incorrect': 0,
            'correct_preserved': 0,
            'correct_regressed': 0,
            'incorrect_eliminated_or_fixed': 0,
            'incorrect_remaining': 0,
            'ambiguous_resolved_or_eliminated': 0,
            'ambiguous_unchanged': 0,
        }
        cell_rows = []
        for c in pkt:
            a = adj[c['cell_id']]
            bv = a['verdict']
            rc = a.get('root_cause')
            eco_stats[f'baseline_{bv}'] += 1
            r11 = pop_by_id.get(c['cell_id'])
            outcome = None
            after_claim = None
            after_type = None
            if c['claim_type'] == 'disagreement':
                if r11 and r11['claim_text'] == c['claim_text']:
                    outcome = 'unchanged'
                    after_claim = r11['claim_text']
                    after_type = 'disagreement'
                else:
                    cands = match_disagreement(c, r11_d)
                    if not cands:
                        outcome = 'eliminated'
                    else:
                        outcome = 'updated_disagreement'
                        after_claim = ' || '.join(x['claim_text'] for x in cands[:3])
                        after_type = 'disagreement'
            elif r11:
                outcome = 'unchanged' if r11['claim_text'] == c['claim_text'] else 'updated_same_stratum'
                after_claim = r11['claim_text']
                after_type = r11['claim_type']
            else:
                cands = pop_by_inst_acc.get((c['program'], c.get('instruction'), c.get('account')), [])
                if not cands and c.get('source_span'):
                    cands = pop_by_span_acc.get((c['program'], c.get('source_span'), c.get('account')), [])
                if not cands and c.get('instruction') and c.get('source_span'):
                    cands = pop_by_inst_span.get((c['program'], c.get('instruction'), c.get('source_span')), [])
                if not cands:
                    outcome = 'eliminated'
                else:
                    m = cands[0]
                    after_claim = m['claim_text']
                    after_type = m['claim_type']
                    if m['claim_type'] != c['claim_type']:
                        outcome = f"reclassified_{c['claim_type']}_to_{m['claim_type']}"
                    elif m['claim_text'] == c['claim_text']:
                        outcome = 'renamed_same_claim'
                    else:
                        outcome = 'updated_same_stratum'
            if bv == 'correct':
                if outcome == 'eliminated':
                    eco_stats['correct_regressed'] += 1
                else:
                    eco_stats['correct_preserved'] += 1
            elif bv == 'incorrect':
                if outcome == 'unchanged':
                    eco_stats['incorrect_remaining'] += 1
                else:
                    eco_stats['incorrect_eliminated_or_fixed'] += 1
            elif bv == 'ambiguous':
                if outcome == 'unchanged':
                    eco_stats['ambiguous_unchanged'] += 1
                else:
                    eco_stats['ambiguous_resolved_or_eliminated'] += 1
            cell_rows.append({
                'cell_id': c['cell_id'],
                'program': c['program'],
                'claim_type': c['claim_type'],
                'instruction': c.get('instruction'),
                'account': c.get('account'),
                'source_span': c.get('source_span'),
                'baseline_verdict': bv,
                'baseline_root_cause': rc,
                'r11_outcome': outcome,
                'after_claim_type': after_type,
                'fix_attribution': FIX_MAP.get(rc) if bv != 'correct' and outcome != 'unchanged' else None,
                'before_claim': c['claim_text'],
                'after_claim': after_claim,
            })
        by_eco[eco] = {'summary': eco_stats, 'cells': cell_rows}
        for k in totals:
            totals[k] += eco_stats[k]
    report = {
        'schema': 'suspect.eval.r11-matched-replay/v1',
        'binary': '/workspace/suspect-r11/r11-suspect',
        'totals': totals,
        'ecosystems': by_eco,
    }
    out = Path('eval/r11/matched_replay_r11.json')
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(report, indent=2) + '\n', encoding='utf-8')
    print(json.dumps({'totals': totals, 'by_eco': {k: v['summary'] for k, v in by_eco.items()}}, indent=2))


if __name__ == '__main__':
    main()
