import sys,statistics as S
B=192; q=lambda v,p:sorted(v)[min(len(v)-1,int(p*len(v)))]
r=lambda n,v:print(f'   {n}: mediana {S.median(v):.1f} 95% {q(v,.95):.1f} max {max(v):.1f} min {min(v):.1f} (n={len(v)})')
W=[];Z=[]
for l in open(sys.argv[1]):
    a=l.split()
    if a[0]=='W' and int(a[3]): W.append((float(a[1]),int(a[3])/B))
    if a[0]=='S': Z.append((float(a[1]),int(a[3])/B))
seg=[]
for w in W:
    if seg and w[0]-seg[-1][-1][0]<400: seg[-1].append(w)
    else: seg.append([w])
D=[];G=[]
for s in seg:
    g=[]
    for t,n in s:
        if g and t-g[-1][0]<2: g[-1][1]+=n
        else: g.append([t,n])
    d=[b[0]-a[0] for a,b in zip(g,g[1:])]; D+=d; G+=[x[1] for x in g]
    T=s[-1][0]-s[0][0]; A=sum(x[1] for x in s[1:])
    if T>300: print(f'tratto {(s[0][0]-W[0][0])/1000:.2f}s: durata {T:.0f} ms, accettati {A:.0f} ms = {A/T*100:.0f}%  pause>50: {sum(x>50 for x in d)} max {max(d):.0f}')
r('blocco ms',G); r('distanza ms',D); print('   pause>50ms',sum(x>50 for x in D),'>100ms',sum(x>100 for x in D))
s=max(seg,key=len); print('esempio (ms accettati@distanza):',' '.join(f'{b[1]:.0f}@{b[0]-a[0]:.0f}' for a,b in list(zip(s,s[1:]))[60:100]))
t0=s[60][0]; print('spazio libero visto:',' '.join(f'{(t-t0):.0f}:{n:.0f}' for t,n in Z if t0<=t<t0+400)[:700])
