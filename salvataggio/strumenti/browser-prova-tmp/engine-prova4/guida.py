"""guida.py <cartella vm>: classe per usare NOVA OS da QMP e VNC."""
import socket, json, time, struct, subprocess, sys, os, glob
class Vm:
    def __init__(s, d):
        s.d=d; s.q=socket.socket(socket.AF_UNIX); s.q.connect(glob.glob(d+'/comandi.sock')[0]); s.f=s.q.makefile('rw')
        s.f.readline(); s.cmd('qmp_capabilities')
        s.w,s.h=1280,800
    def cmd(s,n,**a):
        s.f.write(json.dumps({'execute':n,'arguments':a})+'\n'); s.f.flush()
        while True:
            r=json.loads(s.f.readline())
            if 'return' in r or 'error' in r: return r
    def ev(s,*e): return s.cmd('input-send-event',events=list(e))
    def move(s,x,y):
        s.ev({'type':'abs','data':{'axis':'x','value':int(x*32767/(s.w-1))}},{'type':'abs','data':{'axis':'y','value':int(y*32767/(s.h-1))}})
    def btn(s,down): s.ev({'type':'btn','data':{'down':down,'button':'left'}})
    def click(s,x,y,hold=.08):
        s.move(x,y); time.sleep(.03); s.btn(True); time.sleep(hold); s.btn(False)
    def key(s,*k):
        for d in (True,False):
            for c in (k if d else k[::-1]): s.ev({'type':'key','data':{'down':d,'key':{'type':'qcode','data':c}}}); time.sleep(.03)
    def text(s,t):
        for c in t: s.key({' ':'spc','.':'dot','/':'slash','-':'minus'}.get(c,c)); time.sleep(.05)
    def shot(s,name):
        p='/tmp/nova-misura/'+name+'.ppm'; os.makedirs('/tmp/nova-misura',exist_ok=True)
        r=s.cmd('screendump',filename=p,device='schermo0')
        time.sleep(.3)
        from PIL import Image; i=Image.open(p); i.save(p[:-3]+'png'); os.remove(p); return i
    def resize(s,w,h):
        v=socket.socket(socket.AF_UNIX); v.connect(s.d+'/schermo0.sock'); r=lambda n:v.recv(n,socket.MSG_WAITALL)
        r(12); v.sendall(b'RFB 003.008\n'); n=r(1)[0]; r(n); v.sendall(b'\1'); r(4); v.sendall(b'\1'); r(20); l=struct.unpack('>I',r(4))[0]; r(l)
        v.sendall(bytes([2,0,0,2])+struct.pack('>ii',-308,-239))
        v.sendall(bytes([251,0])+struct.pack('>HH',w,h)+bytes([1,0])+bytes(8)+struct.pack('>HH',w,h)+bytes(4)); time.sleep(1); s.v=v; s.w,s.h=w,h
