import collections,glob,os,re,subprocess,time
D=os.path.expanduser('~/novaos-browser-auto/target/nova/'); LOG=D+'nova-browser-siti.log'
def pid(n):
    r=subprocess.run(['pgrep','-x',n],capture_output=True,text=True).stdout.split(); return r[-1] if r else None
def fds(p):
    try: return len(os.listdir(f'/proc/{p}/fd'))
    except (OSError,TypeError): return None
def lim(p): return next((l.split()[3:5] for l in open(f'/proc/{p}/limits') if l.startswith('Max open files')),None)
def curl():
    for v in ('-4','-6'):
        r=subprocess.run(['curl',v,'-sS','-m','10','-o','/dev/null','-w','%{http_code} %{remote_ip}','https://it.wikipedia.org/'],capture_output=True,text=True)
        print(time.strftime('%T'),'curl',v,r.stdout,r.stderr.strip()[:200],flush=True)
ph=-1; best={}; t0=time.time(); seen=False; done=False; base=0; count=0; last=[0]
def show():
    if ph>=0: print(f'fase {ph}: Closed={count-base}',{k:v for k,v in best.items()},flush=True)
while time.time()-t0<900:
    q=pid('qemu-system-x86') or pid('qemu-system-x86_64'); n=pid('nova-dev')
    if not q:
        if seen: break
        time.sleep(.5); continue
    if not seen:
        seen=True; print('limiti: qemu',lim(q),'nova-dev',lim(n) if n else None,flush=True)
    try: count=open(LOG,errors='replace').read().count('nessuna connessione: Closed')
    except OSError: pass
    k=len(glob.glob(D+'nova-browser-siti-prima-*.ppm'))-1
    if k!=ph: show(); ph=k; best={}; base=count
    ss=subprocess.run(['ss','-tanp'],capture_output=True,text=True).stdout.splitlines()
    for name,p in (('qemu',q),('nova-dev',n)):
        f=fds(p)
        if f is not None: best[name+' fd max']=max(best.get(name+' fd max',0),f)
        c=collections.Counter(l.split()[0] for l in ss if p and f'pid={p},' in l)
        for s,v in c.items(): best[f'{name} {s} max']=max(best.get(f'{name} {s} max',0),v)
        best[name+' fd ora']=f; best[name+' ora']=dict(c)
        if name=='nova-dev':
            t=sum(1 for l in ss if p and f'pid={p},' in l and len(l.split())>4 and l.split()[4].endswith(':443'))
            best['porta443 insieme max']=max(best.get('porta443 insieme max',0),t); best['campioni']=best.get('campioni',0)+1
            best['campioni a 12+']=best.get('campioni a 12+',0)+(t>=12)
            if count!=last[0]: print(time.strftime('%T'),f'+{count-last[0]} Closed, 443 insieme={t}',dict(c),flush=True); last[0]=count
    if not done and os.path.exists(D+'nova-browser-siti-sito-1-1.ppm'): done=True; curl()
    time.sleep(.3)
show()
