# Silenzio a PulseAudio con libpulse già presente: quando e quanti byte chiede. suono.py <cartella>
import ctypes as C,time,sys,json,statistics as S
P=C.CDLL('libpulse.so.0'); V=C.c_void_p; U=C.c_uint32; Z=C.c_size_t
class SS(C.Structure): _fields_=[('f',C.c_int),('r',U),('c',C.c_uint8)]
class BA(C.Structure): _fields_=[(n,U) for n in('maxlength','tlength','prebuf','minreq','fragsize')]
class CM(C.Structure): _fields_=[('c',C.c_uint8),('m',C.c_int*32)]
class CV(C.Structure): _fields_=[('c',C.c_uint8),('v',U*32)]
class SI(C.Structure): _fields_=[('name',C.c_char_p),('i',U),('d',C.c_char_p),('ss',SS),('cm',CM),('om',U),('vol',CV),('mute',C.c_int),('mon',U),('monn',C.c_char_p),('latency',C.c_uint64),('driver',C.c_char_p),('flags',C.c_int),('pl',V),('conf',C.c_uint64)]
class SV(C.Structure): _fields_=[('user',C.c_char_p),('host',C.c_char_p),('ver',C.c_char_p),('name',C.c_char_p),('ss',SS),('sink',C.c_char_p),('src',C.c_char_p)]
def F(n,r,*a):
    f=getattr(P,n); f.restype=r; f.argtypes=a; return f
ICB=C.CFUNCTYPE(None,V,C.POINTER(SI),C.c_int,V); VCB=C.CFUNCTYPE(None,V,C.POINTER(SV),V); WCB=C.CFUNCTYPE(None,V,Z,V); NCB=C.CFUNCTYPE(None,V,V)
new=F('pa_mainloop_new',V); api=F('pa_mainloop_get_api',V,V); it=F('pa_mainloop_iterate',C.c_int,V,C.c_int,V)
cn=F('pa_context_new',V,V,C.c_char_p); cc=F('pa_context_connect',C.c_int,V,C.c_char_p,C.c_int,V); cs=F('pa_context_get_state',C.c_int,V)
sn=F('pa_stream_new',V,V,C.c_char_p,C.POINTER(SS),V); st=F('pa_stream_get_state',C.c_int,V)
con=F('pa_stream_connect_playback',C.c_int,V,C.c_char_p,C.POINTER(BA),C.c_int,V,V); wr=F('pa_stream_write',C.c_int,V,V,Z,V,C.c_int64,C.c_int)
ws=F('pa_stream_writable_size',Z,V); gb=F('pa_stream_get_buffer_attr',C.POINTER(BA),V); lat=F('pa_stream_get_latency',C.c_int,V,C.POINTER(C.c_uint64),C.POINTER(C.c_int))
swc=F('pa_stream_set_write_callback',None,V,WCB,V); suc=F('pa_stream_set_underflow_callback',None,V,NCB,V); dis=F('pa_stream_disconnect',C.c_int,V)
sil=F('pa_context_get_sink_info_list',V,V,ICB,V); siv=F('pa_context_get_server_info',V,V,VCB,V)
m=new(); c=cn(api(m),b'misura-suono'); cc(c,None,1,None)
while cs(c)!=4:
    it(m,1,None)
    if cs(c)>4: sys.exit('nessun collegamento')
fine=[0]
@VCB
def srv(_,i,u): i=i[0]; print('server',i.name.decode(),i.ver.decode(),'formato',i.ss.f,i.ss.r,i.ss.c,'uscita',i.sink.decode()); fine[0]+=1
@ICB
def sinks(_,i,e,u):
    if e: fine[0]+=1; return
    i=i[0]; print(f'uscita {i.name.decode()} driver {i.driver.decode()} formato {i.ss.f} {i.ss.r}Hz {i.ss.c}ch latenza {i.latency/1000:.1f}ms configurata {i.conf/1000:.1f}ms flags {i.flags:#x} muta {i.mute}')
def info():
    fine[0]=0; sil(c,sinks,None)
    while fine[0]<1: it(m,1,None)
siv(c,srv,None)
while fine[0]<1: it(m,1,None)
info()
B=192 # byte per ms
def q(v,p): v=sorted(v); return v[min(len(v)-1,int(p*len(v)))]
def riga(n,v): print(f'   {n}: mediana {S.median(v):.1f} 95% {q(v,.95):.1f} max {max(v):.1f} min {min(v):.1f} (n={len(v)})')
zeri=bytes(1<<20); ris={}
def prova(nome,ba,flags,ogni=0,sec=20):
    ss=SS(3,48000,2); s=sn(c,b'silenzio',C.byref(ss),None); ev=[]; under=[0]; ls=[]
    def scrivi(n):
        n-=n%4
        if n>0: ev.append((time.monotonic_ns()/1e6,n/B)); wr(s,zeri,n,None,0,0)
    w=WCB(lambda _,n,u: scrivi(n)); un=NCB(lambda *_: under.__setitem__(0,under[0]+1)); suc(s,un,None)
    if not ogni: swc(s,w,None)
    con(s,None,C.byref(ba) if ba else None,flags|2|8,None,None)
    while st(s)!=2: it(m,1,None)
    a=gb(s)[0]; t0=time.monotonic(); tl=t0; tp=t0
    while (t:=time.monotonic())<t0+sec:
        if ogni:
            while it(m,0,None)>0: pass
            scrivi(ws(s)); tp+=ogni; time.sleep(max(0,tp-time.monotonic()))
        else: it(m,1,None)
        if t-tl>.1:
            tl=t; x=C.c_uint64(); g=C.c_int()
            if lat(s,C.byref(x),C.byref(g))==0: ls.append(x.value/1000)
    print(f'\n== {nome}: ottenuti tlength {a.tlength/B:.1f} minreq {a.minreq/B:.1f} prebuf {a.prebuf/B:.1f} ms'); info()
    e=[x for x in ev if x[0]>ev[0][0]+1000]; d=[b[0]-a_[0] for a_,b in zip(e,e[1:])]
    # richieste a meno di 2 ms sono lo stesso prelievo
    g=[]
    for t,n in e:
        if g and t-g[-1][2]<2: g[-1][1]+=n; g[-1][2]=t
        else: g.append([t,n,t])
    dg=[b[0]-a_[0] for a_,b in zip(g,g[1:])]
    riga('blocco ms',[x[1] for x in e]); riga('distanza ms',d); riga('prelievo unito ms',[x[1] for x in g]); riga('distanza prelievi ms',dg)
    print(f'   pause >50ms: {sum(x>50 for x in dg)}  >100ms: {sum(x>100 for x in dg)}  vuoti: {under[0]}  accettati {sum(x[1] for x in e)/(e[-1][0]-e[0][0])*100:.1f}% del tempo reale')
    if ls: riga('latenza flusso ms',ls)
    print('   esempio:',' '.join(f'{x[1]:.0f}@{y:.0f}' for x,y in list(zip(g[1:],dg))[:24])); ris[nome]=ev
    dis(s)
    for _ in range(20): it(m,0,None); time.sleep(.02)
N=0xffffffff
prova('pacat 15ms (ADJUST_LATENCY)',BA(N,15*B,N,N,N),0x2000)
prova('predefinito',None,0)
prova('come QEMU: 15ms, minreq 3.75, EARLY_REQUESTS',BA(N,15*B,N,int(3.75*B),N),0x4000)
prova('come QEMU, controllo ogni 10 ms',BA(N,15*B,N,int(3.75*B),N),0x4000,.01)
json.dump(ris,open(sys.argv[1]+'/eventi.json','w'))
