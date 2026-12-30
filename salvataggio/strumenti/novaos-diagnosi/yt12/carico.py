# carico.py <pid> <file>: ogni 5 s il carico di ogni thread, in % di un processore
import os,sys,time
p,out=sys.argv[1:3]; H=os.sysconf('SC_CLK_TCK')
def leggi():
    r={}
    for t in os.listdir(f'/proc/{p}/task'):
        try: s=open(f'/proc/{p}/task/{t}/stat').read()
        except OSError: continue
        n=s[s.index('(')+1:s.rindex(')')]; f=s[s.rindex(')')+2:].split(); r[t]=(n,int(f[11])+int(f[12]))
    return r
a=leggi(); ta=time.monotonic(); o=open(out,'a',buffering=1)
while True:
    time.sleep(5)
    try: b=leggi()
    except OSError: break
    tb=time.monotonic(); v=[]
    for t,(n,c) in b.items():
        q=(c-a.get(t,(n,0))[1])/H/(tb-ta)*100
        if q>=1: v.append((q,n,t))
    rss=int(open(f'/proc/{p}/statm').read().split()[1])*4//1024
    v.sort(reverse=True); w=open('/proc/stat').readline().split()[1:]
    o.write(time.strftime('%H:%M:%S ')+f'totale {sum(x[0] for x in v):.0f}% mem {rss}MB carico {open("/proc/loadavg").read().split()[0]} | '+'  '.join(f'{n}/{t} {q:.0f}' for q,n,t in v[:12])+'\n')
    a,ta=b,tb
