# come ponte.py, ma elenca server, orario e byte (mai il contenuto)
import socket,sys,threading,time
T=time.time()
def pipe(a,b,n,k):
    try:
        while (d:=a.recv(65536)): b.sendall(d); n[k]+=len(d)
    except OSError: pass
    finally:
        for s in (a,b):
            try: s.shutdown(socket.SHUT_RDWR)
            except OSError: pass
def serve(c):
    h=b''
    while b'\r\n\r\n' not in h:
        d=c.recv(4096)
        if not d: return c.close()
        h+=d
    host,port=h.split()[1].decode().rsplit(':',1); t=time.time()-T
    try: s=socket.create_connection((host.strip('[]'),int(port)),15)
    except OSError as e: print(f'{t:.1f} {host} FALLITO {e}',flush=True); c.sendall(b'HTTP/1.1 502 Bad Gateway\r\n\r\n'); return c.close()
    s.settimeout(None); c.sendall(b'HTTP/1.1 200 OK\r\n\r\n'); n=[0,0]
    x=threading.Thread(target=pipe,args=(c,s,n,0),daemon=True); x.start(); pipe(s,c,n,1); x.join(2)
    print(f'{t:.1f}-{time.time()-T:.1f} {host} inviati {n[0]} ricevuti {n[1]}',flush=True)
l=socket.create_server(('127.0.0.1',int(sys.argv[1])),backlog=256)
while True: threading.Thread(target=serve,args=(l.accept()[0],),daemon=True).start()
