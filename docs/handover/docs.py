import re,sys
from k import *
def at(f,pat):
    """file:line of the first line that has the text"""
    s=rd('src/'+f)[0].split('\n')
    for i,l in enumerate(s,1):
        if pat in l: return f'{f}:{i}'
    raise SystemExit(f'no {pat!r} in {f}')
P='docs/parity/07-keys.md'
s,crlf=rd(P); L=s.split('\n')
used=set()
def row(start, rust, status, miss='–', size='–', lay=None, ctx=None):
    hits=[i for i,l in enumerate(L) if l.startswith('| '+start) and (ctx is None or ctx in l)]
    if len(hits)!=1: raise SystemExit(f'{start!r} {ctx!r}: {len(hits)} rows')
    i=hits[0]
    if i in used: raise SystemExit('twice '+start)
    used.add(i)
    c=[x.strip() for x in L[i].strip().strip('|').split(' | ')]
    n=len(c)
    if n==9: c[4],c[5],c[7],c[8]=rust,status,miss,size; c[6]=lay if lay is not None else ('не зависит от раскладки' if c[6] in('—','') else c[6])
    elif n==8: c[4],c[5],c[6],c[7]=rust,status,miss,size
    else: raise SystemExit(f'{start!r}: {n} columns')
    L[i]='| '+' | '.join(c)+' |'
