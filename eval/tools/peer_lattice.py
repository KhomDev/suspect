#!/usr/bin/env python3
"""PROTOTYPE (R5, measurement only; not a generator and not shipped in the binary).

Peer-consistency lattice over `suspect map --json` (the E6 corroboration signal).
For accounts sharing `name` across instructions, a feature held by >= MINPEER
peers and >= FRAC of them, but missing here, is a deviation."""
import json, subprocess, sys, shutil, os
from pathlib import Path
from collections import defaultdict, Counter
from concurrent.futures import ThreadPoolExecutor
import plant

BIN=os.environ.get('SUSPECT_BIN','target/release/suspect')
MINPEER=int(os.environ.get('MINPEER','2')); FRAC=float(os.environ.get('FRAC','0.6'))
SKIP={'mut','init','other','close'}

def run_map(target):
    out=subprocess.check_output([BIN,'map',str(target),'--json'],text=True,stderr=subprocess.DEVNULL)
    return json.loads(out)

def feats(a):
    f={c['kind'] for c in a['constraints'] if c['kind'] not in SKIP}
    f|={'guard:'+g['kind'] for g in a['guards'] if g.get('kind')}
    if a['bound_to']: f.add('bound')
    if a['signer']: f.add('signer')
    t=a['kind'].split('<')[0]
    f.add('type:'+t)   # typed-account wrapper itself is a feature (owner check)
    return f

def deviations(m):
    groups=defaultdict(list)
    for ii,i in enumerate(m['instructions']):
        for a in i['accounts']:
            groups[a['name']].append((ii,a))
    out=set()
    for key,items in groups.items():
        if len(items)<MINPEER+1: continue
        fl=[(ii,a,feats(a)) for ii,a in items]
        for ii,a,f in fl:
            peers=[g for jj,b,g in fl if not (jj==ii)]
            cnt=Counter(x for g in peers for x in g)
            for feat,n in cnt.items():
                if feat not in f and n>=MINPEER and n/len(peers)>=FRAC:
                    out.add((m['instructions'][ii]['name'],a['name'],feat,a['span']['file'],a['span']['start']))
    return out



def main():
    import plant_scale  # noqa: E402
    from pathlib import Path
    from collections import Counter, defaultdict
    from concurrent.futures import ThreadPoolExecutor
    E=json.load(open(os.environ.get('ENTRIES','.corpus/plant-entries-e2.json')))
    roles=json.load(open('eval/repo_roles.json'))
    # re-materialize: need the private manifests: plant_repo writes under .corpus/plant-<repo>
    orig={}
    for rid,url,path in plant_scale.REPOS:
        if rid in {e['repo_id'] for e in E}:
            orig[rid]=deviations(run_map(path))
    priv={}
    for rid,url,path in plant_scale.REPOS:
        if rid in orig:
            p,_=plant.plant_repo(Path(path),rid,url,roles,Path('.corpus')/f'plant-{rid}')
            for m in p: priv[m['mutant_id']]=m
    HANDLER={'drop_require_keys_eq','drop_require_cmp','cpi_authority_swap','reverse_mul_div'}
    def one(item):
        i,e=item
        m=priv[e['mutant_id']]
        tree=Path(os.environ.get('PLANT_WORK','.corpus/plant-lattice'))/f'lt-{i}'
        shutil.rmtree(tree,ignore_errors=True)
        plant.materialize({'mutants':[m]},m['mutant_id'],tree)
        d=deviations(run_map(tree))
        shutil.rmtree(tree,ignore_errors=True)
        new=d-orig[e['repo_id']]
        hit=[x for x in new if x[3]==e['file'] and e['line_start']<=x[4]<=e['line_end']]
        hit_any=[x for x in new if x[3]==e['file']]
        return e['operator'],e['class'],bool(hit),len(new),bool(hit_any)
    with ThreadPoolExecutor(4) as ex:
        res=list(ex.map(one,list(enumerate(E))))
    by=defaultdict(lambda:[0,0,0,0])
    for op,cl,h,n,ha in res:
        by[op][0]+=1; by[op][1]+=h; by[op][2]+=(n==0); by[op][3]+=ha
    print('operator n detected(at account line) no_new new_in_same_file')
    tot=[0,0]
    for op,v in sorted(by.items()):
        print(op,*v, '(handler-level)' if op in HANDLER else '')
    att=[r for r in res if r[0] not in HANDLER]
    print('attribute-level', len(att), sum(r[2] for r in att))
    print('all', len(res), sum(r[2] for r in res))
    print('any new deviation in the same file:', sum(r[4] for r in res), 'any new anywhere:', sum(1 for r in res if r[3]>0))



if __name__ == '__main__':
    main()
