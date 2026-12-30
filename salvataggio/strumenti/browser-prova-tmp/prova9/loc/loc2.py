"""Server HTTPS locale + intermediario. Uso: loc.py porta cartella_pagina ; risponde solo da 127.0.0.1"""
import time,http.server,ssl,socket,sys,threading,os,hashlib,subprocess
B=os.path.expanduser('~/browser-prova-tmp/prova9/loc/'); port=int(sys.argv[1]); page=sys.argv[2]; ONLINE=len(sys.argv)>3
UA='Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0'; KEEP=('content-type','cache-control','expires','access-control-allow-origin','x-content-type-options','content-security-policy')
def asset(p):
    k=B+'c/'+hashlib.sha1(p.encode()).hexdigest()
    if not os.path.exists(k+'.b'):
        if not ONLINE: return None
        r=subprocess.run(['curl','-4','-sS','-A',UA,'-m','15','-D',k+f'.h{port}','-o',k+f'.t{port}','https://www.ansa.it'+p],stdin=subprocess.DEVNULL)
        if r.returncode or not os.path.exists(k+f'.t{port}'): return None
        os.replace(k+f'.h{port}',k+'.h'); os.replace(k+f'.t{port}',k+'.b')
    h=open(k+'.h',errors='replace').read().splitlines(); st=int(h[0].split()[1])
    return st,[(a.split(':',1)[0],a.split(':',1)[1].strip()) for a in h[1:] if a.split(':',1)[0].lower() in KEEP],open(k+'.b','rb').read()
class H(http.server.BaseHTTPRequestHandler):
    protocol_version='HTTP/1.1'
    def log_message(s,*a): pass
    def do_GET(s):
        time.sleep(float(os.environ.get('RIT','0')))
        if s.path.startswith('/resta'): s.send_response(204); s.end_headers(); return
        if s.path.startswith('/attesa'): time.sleep(14); s.send_response(404); s.send_header('Content-Length','0'); s.end_headers(); return
        host=s.headers.get('Host','').split(':')[0]; r=None
        if host=='www.ansa.it': r=(200,[('content-type','text/html; charset=utf-8'),('cache-control','max-age=60')],open(page,'rb').read()) if s.path=='/' else asset(s.path)
        print(host,s.path[:120],r[0] if r else 404,flush=True)
        st,h,b=r or (404,[],b'')
        s.send_response(st); [s.send_header(*x) for x in h]; s.send_header('Content-Length',str(len(b))); s.end_headers(); s.wfile.write(b)
    do_POST=do_GET
class S(http.server.ThreadingHTTPServer): daemon_threads=True; request_queue_size=256
def ctx():
    c=ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER); c.load_cert_chain(B+'s.pem',B+'s.key'); return c
C=ctx()
srv=S(('127.0.0.1',0),H,bind_and_activate=True)
_get=srv.get_request
def handle(sock,addr):
    try: t=C.wrap_socket(sock,server_side=True); H(t,addr,srv)
    except (OSError,ssl.SSLError): pass
def pipe(a,b):
    try:
        while (d:=a.recv(65536)): b.sendall(d)
    except OSError: pass
    for x in (a,b):
        try: x.shutdown(2)
        except OSError: pass
def conn(c):
    h=b''
    while b'\r\n\r\n' not in h:
        d=c.recv(4096)
        if not d: return c.close()
        h+=d
    host=h.split()[1].decode().rsplit(':',1)[0]
    ansa=host=='www.ansa.it'
    if not ansa: print('T',host,flush=True)
    if (ansa and os.environ.get('ANSA')=='vera') or (not ansa and (os.environ.get('TERZI')=='si' or host in os.environ.get('TERZI','').split(','))):
        try: r=socket.create_connection((host,443),15)
        except OSError: c.sendall(b'HTTP/1.1 502 Bad Gateway\r\n\r\n'); return c.close()
        r.settimeout(None); c.sendall(b'HTTP/1.1 200 OK\r\n\r\n'); threading.Thread(target=pipe,args=(c,r),daemon=True).start(); return pipe(r,c)
    if host!='www.ansa.it': c.sendall(b'HTTP/1.1 502 Bad Gateway\r\n\r\n'); return c.close()
    c.sendall(b'HTTP/1.1 200 OK\r\n\r\n'); handle(c,('127.0.0.1',0))
l=socket.create_server(('127.0.0.1',port),backlog=256)
while True: threading.Thread(target=conn,args=(l.accept()[0],),daemon=True).start()
