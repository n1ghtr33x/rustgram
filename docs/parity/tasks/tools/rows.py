import re,sys,glob
sys.stdout.reconfigure(encoding='utf-8')
f,pat=sys.argv[1],sys.argv[2]; n=int(sys.argv[3]) if len(sys.argv)>3 else 170
sec=''
for i,l in enumerate(open(glob.glob('docs/parity/%s*.md'%f)[0],encoding='utf-8'),1):
    if l.startswith('#'): sec=l.strip('# \n'); show=re.search(pat,sec); 
    if l.startswith('#') and show: print('##',sec)
    c=[x.strip() for x in re.split(r'(?<!\\)\|',l)[1:-1]]
    if len(c)>=7 and c[3] in('частично','нет') and show: print(i,c[0][:70],'|',c[3],'|',c[4][:n],'|',c[5],c[6])
