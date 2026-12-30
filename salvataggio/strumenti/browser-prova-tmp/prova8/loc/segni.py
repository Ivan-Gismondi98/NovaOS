# presenza dei disegni in alto: punti che cambiano dentro ogni zona
import sys
W=1000; Z={'verde':(0,80,100,180),'check':(108,88,216,116),'menu':(956,136,992,158),'utente':(962,88,998,118),'stelle':(114,194,130,210)}
def img(f): return open(f,'rb').read()[-W*680*3:]
def n(d,z):
    x0,y0,x1,y1=z; from collections import Counter
    c=Counter(d[(y*W+x)*3:(y*W+x)*3+3] for y in range(y0,y1) for x in range(x0,x1)); return sum(c.values())-c.most_common(1)[0][1]
for f in sys.argv[1:]:
    d=img(f); g=d[(150*W+20)*3:(150*W+20)*3+3]==bytes((52,178,51))
    print(f.split('/',1)[1],'verde' if g else 'VERDE MANCA',*(f"{k}={n(d,z)}" for k,z in Z.items() if k!='verde'))
