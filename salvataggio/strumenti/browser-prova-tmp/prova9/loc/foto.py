import sys
W=1000
for f in sys.argv[1:]:
    try: d=open(f,'rb').read()[-W*680*3:]
    except OSError: continue
    c=lambda x0,y0,x1,y1: len({d[(y*W+x)*3:(y*W+x)*3+3] for y in range(y0,y1) for x in range(x0,x1)})
    print(f[2:], 'loghi',d[(150*W+20)*3:(150*W+20)*3+3]==bytes((52,178,51)) and c(108,88,216,116)>8,'icone',c(956,136,992,158)>1,'foto',c(450,380,990,515)>300,'mini',c(16,240,96,320)>200,c(486,240,566,320)>200)
