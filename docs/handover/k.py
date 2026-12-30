# sub(path, old, new): replaces the only place of `old`, keeping the line ends of the file.
import io,os
R=''  # run from the root of the repository
def rd(p):
    b=open(R+p,'rb').read(); s=b.decode('utf-8'); return s.replace('\r\n','\n'), '\r\n' in s
def wr(p,s,crlf):
    open(R+p,'wb').write((s.replace('\n','\r\n') if crlf else s).encode('utf-8'))
def sub(p,old,new,n=1):
    s,cr=rd(p); c=s.count(old)
    if c!=n: raise SystemExit('%s: %d places of %r'%(p,c,old[:80]))
    wr(p,s.replace(old,new),cr)
def new(p,s):
    wr(p,s,True)
