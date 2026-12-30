"""Intermediario CONNECT minimo: inoltra i byte senza leggerli. Solo su 127.0.0.1."""
import socket, sys, threading
def pipe(a, b):
    try:
        while (d := a.recv(65536)): b.sendall(d)
    except OSError: pass
    finally:
        for s in (a, b):
            try: s.shutdown(socket.SHUT_RDWR)
            except OSError: pass
def serve(c):
    h = b""
    while b"\r\n\r\n" not in h:
        d = c.recv(4096)
        if not d: return c.close()
        h += d
    host, port = h.split()[1].decode().rsplit(":", 1)
    try: s = socket.create_connection((host.strip("[]"), int(port)), 15)
    except OSError:
        c.sendall(b"HTTP/1.1 502 Bad Gateway\r\n\r\n"); return c.close()
    s.settimeout(None); c.sendall(b"HTTP/1.1 200 OK\r\n\r\n")
    threading.Thread(target=pipe, args=(c, s), daemon=True).start(); pipe(s, c)
l = socket.create_server(("127.0.0.1", int(sys.argv[1])), backlog=256)
while True: threading.Thread(target=serve, args=(l.accept()[0],), daemon=True).start()
