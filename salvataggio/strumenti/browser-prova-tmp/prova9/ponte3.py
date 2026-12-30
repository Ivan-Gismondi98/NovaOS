import socket,sys,threading,time
T=time.time(); L=threading.Lock(); act=0
def log(*a):
    with L: print('%.2f'%(time.time()-T),*a,flush=True)
def pipe(a,b,c,k,who):
    try:
        while (d:=a.recv(65536)): c[k]+=len(d); b.sendall(d)
        c.setdefault('end',who)
    except OSError as e: c.setdefault('end',who+':'+type(e).__name__)
    finally:
        for s in (a,b):
            try: s.shutdown(socket.SHUT_RDWR)
            except OSError: pass
def serve(c):
    h=b""
    while b"\r\n\r\n" not in h:
        d=c.recv(4096)
        if not d: return c.close()
        h+=d
    host,port=h.split()[1].decode().rsplit(":",1); t=time.time()
    try: s=socket.create_connection((host.strip("[]"),int(port)),15)
    except OSError as e:
        log('FALLITA',host,type(e).__name__); c.sendall(b"HTTP/1.1 502 Bad Gateway\r\n\r\n"); return c.close()
    s.settimeout(None); c.sendall(b"HTTP/1.1 200 OK\r\n\r\n"); n={'su':0,'giu':0}
    x=threading.Thread(target=pipe,args=(c,s,n,'su','browser'),daemon=True); x.start(); pipe(s,c,n,'giu','sito')
    log('chiusa',host,'durata %.2f'%(time.time()-t),'su',n['su'],'giu',n['giu'],'da',n.get('end'))
l=socket.create_server(("127.0.0.1",int(sys.argv[1])),backlog=256)
while True: threading.Thread(target=serve,args=(l.accept()[0],),daemon=True).start()
