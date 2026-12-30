import os
# run from the root of the repository
def sub(path, *pairs):
    s=open(path,encoding='utf-8',newline='').read()
    crlf='\r\n' in s
    s=s.replace('\r\n','\n')
    for a,b in pairs:
        n=s.count(a)
        assert n==1,(path,n,a[:120])
        s=s.replace(a,b)
    if crlf: s=s.replace('\n','\r\n')
    open(path,'w',encoding='utf-8',newline='').write(s)
def new(path, text):
    open(path,'w',encoding='utf-8',newline='').write(text.replace('\r\n','\n').replace('\n','\r\n'))
