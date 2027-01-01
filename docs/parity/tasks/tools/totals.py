import re,subprocess,sys,os
sys.stdout.reconfigure(encoding='utf-8')
p='docs/PARITY.md'
s=open(p,encoding='utf-8',newline='').read()
nl='\r\n' if '\r\n' in s else '\n'
s=s.replace(nl,'\n')
out=subprocess.run([sys.executable,os.path.join(os.path.dirname(__file__),'stats.py'),'docs/parity'],capture_output=True,env={**os.environ,'PYTHONIOENCODING':'utf-8'}).stdout.decode('utf-8')
tot=[0]*6
for name,n,d in re.findall(r"^(0\d-[\w-]+)\.md (\d+) (\{.*?\})",out,re.M):
    d=eval(d); v=[int(n)]+[d[k] for k in ('есть','частично','нет','не применимо','невозможно')]
    tot=[a+b for a,b in zip(tot,v)]
    s,c=re.subn(r"\| %s \|( \d+ \|){6}"%re.escape(name),"| %s | %s |"%(name," | ".join(map(str,v))),s,count=1); assert c==1,name
s,c=re.subn(r"\| \*\*Всего\*\* \|( \*\*\d+\*\* \|){6}","| **Всего** | "+" | ".join(f"**{x}**" for x in tot)+" |",s,count=1); assert c==1
s,c=re.subn(r"Открытых строк \(«нет» и «частично»\) \d+","Открытых строк («нет» и «частично») %d"%(tot[2]+tot[3]),s,count=1); assert c==1
open(p,'w',encoding='utf-8',newline='').write(s.replace('\n',nl)); print(tot)
