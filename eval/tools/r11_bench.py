#!/usr/bin/env python3
import argparse
import json
import platform
import statistics
import subprocess
import sys
from pathlib import Path

SOLANA = [
    ('light-protocol-v1', 'github.com/Lightprotocol/light-protocol-v1', '9230a38975f6c6c279781c756f62572bfcfa847c'),
    ('squads-mpl', 'github.com/Squads-Protocol/squads-mpl', '3440b7435bd3a57b473b69477e42aa51455e48ad'),
    ('clockwork', 'github.com/open-clockwork/clockwork', '84f200aa089a0b1ac95223cb78d96482a9127e23'),
    ('token-vesting', 'github.com/Bonfida/token-vesting', '6234f98229196d1c785dfd2198bb58afc60bca10'),
    ('perpetuals', 'github.com/solana-labs/perpetuals', 'ebfb4972ea5d1cde8580a7e8c7b9dbd1fdb2b002'),
    ('multisig', 'github.com/coral-xyz/multisig', '435d6eb15f10c9e99d81323890bc042cfcaa402f'),
    ('quarry', 'github.com/QuarryProtocol/quarry', 'df6a75aa7fe53236cf41fa8ba7f87657bd9ec7ae'),
]
SKIP_DIRS = {'.git', 'target', 'lib', 'node_modules', 'out', 'cache', 'cache_forge'}

CHILD = '\n'.join([
    'import json, resource, subprocess, sys, time',
    't0 = time.perf_counter()',
    'p = subprocess.run(sys.argv[1:], stdout=subprocess.PIPE, stderr=subprocess.PIPE)',
    'ms = (time.perf_counter() - t0) * 1000.0',
    'rss = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss',
    "sys.stderr.write(json.dumps({'ms': ms, 'rss_kb': rss, 'rc': p.returncode, 'err': p.stderr.decode(errors='replace')[-400:]}))",
    'sys.stdout.buffer.write(p.stdout)',
])


def source_loc(root, extensions):
    files = 0
    lines = 0
    nonblank = 0
    for p in sorted(root.rglob('*')):
        if not p.is_file() or p.suffix not in extensions:
            continue
        if SKIP_DIRS & set(p.relative_to(root).parts[:-1]):
            continue
        files += 1
        for line in p.open(encoding='utf-8', errors='replace'):
            lines += 1
            if line.strip():
                nonblank += 1
    return files, lines, nonblank


def git_head(root):
    return subprocess.check_output(['git', '-C', str(root), 'rev-parse', 'HEAD'], text=True).strip()


def timed_run(binary, cwd, extra_args=(), target='.'):
    cmd = [sys.executable, '-c', CHILD, binary, 'map', '--json'] + list(extra_args) + [target]
    proc = subprocess.run(cmd, cwd=cwd, capture_output=True)
    meta = json.loads(proc.stderr.decode())
    if meta['rc'] != 0:
        return meta, None
    return meta, json.loads(proc.stdout)


def bench_repo(binary, root, runs, extra_args=(), target='.'):
    timed_run(binary, root, extra_args=extra_args, target=target)
    times = []
    peaks = []
    doc = None
    error = None
    for _ in range(runs):
        meta, doc = timed_run(binary, root, extra_args=extra_args, target=target)
        if meta['rc'] != 0:
            error = f"rc {meta['rc']}: {meta['err'].strip()}"
            break
        times.append(meta['ms'])
        peaks.append(meta['rss_kb'])
    if error:
        return {'map_ok': False, 'error': error}
    median_ms = statistics.median(times)
    peak_kb = max(peaks)
    return {
        'map_ok': True,
        'framework': doc.get('framework'),
        'map_reported_loc': doc.get('loc'),
        'instructions': doc.get('summary', {}).get('instructions'),
        'accounts': doc.get('summary', {}).get('accounts'),
        'unsupported': any('not supported' in b for b in doc.get('blind_spots', [])),
        'runs_wall_ms': [round(t, 2) for t in times],
        'runs_peak_rss_kb': peaks,
        'median_wall_ms': round(median_ms, 2),
        'peak_rss_kb': peak_kb,
        'peak_rss_mb': round(peak_kb / 1024.0, 2),
        '_median_ms': median_ms,
        '_peak_mb': peak_kb / 1024.0,
    }


def finish_row(row, loc):
    if not row.get('map_ok'):
        return row
    median_ms = row.pop('_median_ms')
    peak_mb = row.pop('_peak_mb')
    kloc = loc / 1000.0
    row['ms_per_kloc'] = round(median_ms / kloc, 2) if kloc else None
    row['mb_per_kloc'] = round(peak_mb / kloc, 2) if kloc else None
    return row


def totals(rows, loc_key):
    ok = [r for r in rows if r.get('map_ok')]
    loc = sum(r[loc_key] for r in rows)
    ms = sum(r['median_wall_ms'] for r in ok)
    peak = max((r['peak_rss_mb'] for r in ok), default=0.0)
    return {
        'repos': len(rows),
        'repos_map_ok': len(ok),
        'source_loc_line_count': loc,
        'sum_median_wall_ms': round(ms, 2),
        'ms_per_kloc': round(ms / (loc / 1000.0), 2) if loc else None,
        'max_peak_rss_mb': round(peak, 2),
    }


def main():
    ap = argparse.ArgumentParser(description='R11 5-ecosystem runtime and peak RSS benchmark with R10 delta comparison')
    ap.add_argument('--solana-corpora', default='/workspace/suspect-r7/corpora')
    ap.add_argument('--evm-corpora', default='/workspace/suspect-r9/corpora')
    ap.add_argument('--r10-corpora', default='/workspace/suspect-r10/corpora')
    ap.add_argument('--pins', default='data/public_map_pins.json')
    ap.add_argument('--binary', default='/workspace/suspect-r11/r11-suspect')
    ap.add_argument('--r10-baseline', default='eval/r10/runtime_r10.json')
    ap.add_argument('--runs', type=int, default=3)
    ap.add_argument('--out', default='eval/r11/runtime_r11.json')
    a = ap.parse_args()

    binary = str(Path(a.binary).resolve())
    pins = json.loads(Path(a.pins).read_text(encoding='utf-8'))
    groups = {}

    sol_rows = []
    for name, repo, pinned in SOLANA:
        root = Path(a.solana_corpora) / name
        head = git_head(root)
        if head != pinned:
            raise SystemExit(f'solana/{name}: HEAD {head} != pinned {pinned}')
        files, loc, _ = source_loc(root, {'.rs'})
        row = {'ecosystem': 'solana', 'program': name, 'repo': repo, 'commit': head, 'source_files': files, 'source_loc_line_count': loc}
        row.update(bench_repo(binary, root, a.runs))
        sol_rows.append(finish_row(row, loc))
    groups['solana'] = sol_rows

    for eco, extensions in (('foundry', {'.sol'}), ('vyper', {'.vy'})):
        rows = []
        for pin in pins['evm_corpora'][eco]:
            root = Path(a.evm_corpora) / eco / pin['name']
            head = git_head(root)
            if head != pin['commit']:
                raise SystemExit(f'{eco}/{pin["name"]}: HEAD {head} != pinned {pin["commit"]}')
            files, loc, nonblank = source_loc(root, extensions)
            src_files, src_loc, _ = source_loc(root / pin['source_root'], extensions)
            row = {
                'ecosystem': eco, 'program': pin['name'], 'repo': pin['url'], 'commit': head,
                'source_files': files, 'source_loc_line_count': loc, 'source_nonblank_line_count': nonblank,
                'source_root': pin['source_root'], 'source_root_files': src_files, 'source_root_loc_line_count': src_loc,
            }
            row.update(bench_repo(binary, root, a.runs))
            rows.append(finish_row(row, loc))
        groups[eco] = rows

    move_rows = []
    for pin in list(pins['move_corpora']['sui']) + list(pins['move_corpora']['aptos']):
        root = Path(a.r10_corpora) / 'move' / pin['name']
        head = git_head(root)
        if head != pin['commit']:
            raise SystemExit(f'move/{pin["name"]}: HEAD {head} != pinned {pin["commit"]}')
        files, loc, nonblank = source_loc(root, {'.move'})
        src_files, src_loc, _ = source_loc(root / pin['source_root'], {'.move'})
        target = pin['source_root'] if pin['name'] == 'deepbookv3' else '.'
        row = {
            'ecosystem': 'move', 'dialect': pin['dialect'], 'program': pin['name'], 'repo': pin['url'],
            'commit': head, 'scan_target': target, 'source_files': files, 'source_loc_line_count': loc,
            'source_nonblank_line_count': nonblank, 'source_root': pin['source_root'],
            'source_root_files': src_files, 'source_root_loc_line_count': src_loc,
        }
        row.update(bench_repo(binary, root, a.runs, target=target))
        move_rows.append(finish_row(row, loc))
    groups['move'] = move_rows

    cw_rows = []
    for pin in pins['cosmwasm_corpora']['repos']:
        root = Path(a.r10_corpora) / 'cosmwasm' / pin['name']
        head = git_head(root)
        if head != pin['commit']:
            raise SystemExit(f'cosmwasm/{pin["name"]}: HEAD {head} != pinned {pin["commit"]}')
        files, loc, nonblank = source_loc(root, {'.rs'})
        src_files, src_loc, _ = source_loc(root / pin['source_root'], {'.rs'})
        row = {
            'ecosystem': 'cosmwasm', 'program': pin['name'], 'repo': pin['url'], 'commit': head,
            'source_files': files, 'source_loc_line_count': loc, 'source_nonblank_line_count': nonblank,
            'source_root': pin['source_root'], 'source_root_files': src_files, 'source_root_loc_line_count': src_loc,
        }
        row.update(bench_repo(binary, root, a.runs))
        cw_rows.append(finish_row(row, loc))
    groups['cosmwasm'] = cw_rows

    r11_totals = {eco: totals(rows, 'source_loc_line_count') for eco, rows in groups.items()}
    delta_vs_r10 = {}
    r10_path = Path(a.r10_baseline)
    if r10_path.exists():
        r10_doc = json.loads(r10_path.read_text(encoding='utf-8'))
        for eco, t11 in r11_totals.items():
            t10 = r10_doc.get('totals', {}).get(eco, {})
            if t10:
                ms10 = t10['sum_median_wall_ms']
                ms11 = t11['sum_median_wall_ms']
                rss10 = t10['max_peak_rss_mb']
                rss11 = t11['max_peak_rss_mb']
                delta_vs_r10[eco] = {
                    'r10_sum_median_wall_ms': ms10,
                    'r11_sum_median_wall_ms': ms11,
                    'wall_ms_delta': round(ms11 - ms10, 2),
                    'wall_ms_pct': round(((ms11 - ms10) / ms10) * 100.0, 2) if ms10 else None,
                    'r10_ms_per_kloc': t10['ms_per_kloc'],
                    'r11_ms_per_kloc': t11['ms_per_kloc'],
                    'r10_max_peak_rss_mb': rss10,
                    'r11_max_peak_rss_mb': rss11,
                    'peak_rss_mb_delta': round(rss11 - rss10, 2),
                }

    version = subprocess.run([binary, '--version'], capture_output=True, text=True).stdout.strip()
    result = {
        'schema': 'suspect.eval.r11-runtime/v1',
        'binary': binary,
        'binary_version': version,
        'command': ' '.join(['python3', 'eval/tools/r11_bench.py'] + sys.argv[1:]),
        'map_command': '<binary> map --json <target>',
        'runs': a.runs,
        'warmup_runs': 1,
        'timing': 'wall clock inside a fresh Python child around subprocess.run of the binary, perf_counter; excludes Python child startup',
        'rss': 'resource.getrusage(RUSAGE_CHILDREN).ru_maxrss in KiB inside a dedicated child per run',
        'host': {'platform': platform.platform(), 'python': platform.python_version()},
        'totals': r11_totals,
        'delta_vs_r10': delta_vs_r10,
        'ecosystems': groups,
    }
    out = Path(a.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(result, indent=2) + '\n', encoding='utf-8')
    print(json.dumps({'totals': r11_totals, 'delta_vs_r10': delta_vs_r10}, indent=2))


if __name__ == '__main__':
    main()
