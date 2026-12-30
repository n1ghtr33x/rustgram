import re,sys,io,json,glob,os
sys.stdout=io.TextIOWrapper(sys.stdout.buffer,encoding='utf-8')
src=sys.argv[1]
ST=['есть','частично','нет','не применимо','невозможно']
tot={}
bad=[]
for f in sorted(glob.glob(os.path.join(src,'0[1-8]-*.md'))):
    name=os.path.basename(f)
    c={s:0 for s in ST}; sz={}; grp={}; noref=0; noetalon=0; rows=0; sec=''
    for ln,line in enumerate(open(f,encoding='utf-8'),1):
        if line.startswith('#'): sec=line.strip('# \n'); continue
        if not line.startswith('|') or re.match(r'^\|\s*-',line): continue
        cells=[x.strip() for x in line.strip().strip('|').split('|')]
        st=[x for x in cells if x.strip('*` ').lower() in ST]
        if not st: 
            if cells and cells[0] not in('Функция','Сочетание','Жест','Элемент','Анимация','Эффект') and len(cells)>4: bad.append((name,ln,line[:80]))
            continue
        s=st[0].strip('*` ').lower(); rows+=1; c[s]+=1
        size=[x for x in cells if re.fullmatch(r'[SML]',x.strip('*` '))]
        if s in('нет','частично'):
            k=size[-1].strip('*` ') if size else '?'
            sz[(s,k)]=sz.get((s,k),0)+1
            g=[x for x in cells if x in('вид','повседневное','платное','редкое')]
            gk=g[-1] if g else ('вид' if name[:2] in('07','08') else '?')
            grp[(gk,k)]=grp.get((gk,k),0)+1
        if s in('есть','частично') and not re.search(r'\.rs:\d+',line): noref+=1
    tot[name]=dict(rows=rows,c=c,sz={f'{a} {b}':v for (a,b),v in sorted(sz.items())},grp={f'{a} {b}':v for (a,b),v in sorted(grp.items())},noref=noref)
    print(name,rows,c,'без ссылки .rs:',noref)
    print('   объём:',tot[name]['sz'])
    print('   группы:',tot[name]['grp'])
allc={s:sum(t['c'][s] for t in tot.values()) for s in ST}
print('ИТОГО',sum(t['rows'] for t in tot.values()),allc)
agg={}
for t in tot.values():
    for k,v in t['grp'].items(): agg[k]=agg.get(k,0)+v
print('группа×объём (нет+частично):',dict(sorted(agg.items())))
print('нераспознанные строки таблиц:',len(bad)); 
for b in bad[:15]: print('  ',b)
