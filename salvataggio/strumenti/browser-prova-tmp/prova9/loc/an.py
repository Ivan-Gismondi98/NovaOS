import re,sys,collections
f=sys.argv[1]; L=open(f,errors='replace').read().split('\n'); i=[k for k,l in enumerate(L) if re.search(r'https://www.ansa.it/[^ ]*: ',l)]
a,b=i[0]+1,i[1]; M=L[a:b]
t=lambda x: re.sub(r'\d+|[0-9a-f]{8}','',re.sub(r'PendingImageId.*','',x.split('DIS',1)[1])).strip()
print('pagina principale, seconda apertura fino alla foto:',collections.Counter(m[1] for x in M if (m:=re.search(r'DIS \(1,2\) ([a-z-]+|[A-Z]+)',x))).most_common(), 'elemento',sum('DIS elemento' in x for x in M))
w=[k for k,x in enumerate(M) if ' chiavi ' in x]
last={}
for x in M:
    if m:=re.search(r'elemento ([0-9a-f]{8}) ',x): last[m[1]]=x
dr={m[1]:(x.split()[0],m[2]) for x in M if (m:=re.search(r'\(1,2\) disegnata PendingImageId\((\d+)\) (\S+)',x))}
later={m[1]:(x.split()[0],m[2]) for x in L[b:] if (m:=re.search(r'\(1,2\) disegnata PendingImageId\((\d+)\) (\S+)',x))}
rq={m[1]:x.split()[0] for x in L[a-300:b] if (m:=re.search(r'\(1,2\) richiesta PendingImageId\((\d+)\)',x))}
sp=[(e,l,m[1]) for e,l in last.items() if (m:=re.search(r'PendingImageId\((\d+)',l)) and m[1] in later]
print('spariti con disegno arrivato dopo la foto:',len(sp),'elementi,',len({p for _,_,p in sp}),'disegni')
for e,l,p in sp[:5]: print('  ',l.strip()[:150],'| richiesta',rq.get(p),'disegnata',later[p])
if sp:
    e,l,p=next((s for s in sp if 'Some(194' in s[1]),sp[0]); print('STORIA',e,p)
    h=[(k,x) for k,x in enumerate(L[a-300:]) if e in x or (f'PendingImageId({p})' in x and 'elemento' not in x)]
    for k,x in h[:14]+[('…','')]+h[-6:] if len(h)>20 else h: print('  ',k,x[:170])
