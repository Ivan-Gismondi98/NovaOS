import zlib,struct,sys
W,H=1000,680; fs=sys.argv[2:]; s=[]
for f in fs:
    d=open(f,'rb').read()[-W*H*3:]; s.append([b''.join(d[(y*W+x)*3:(y*W+x)*3+3] for x in range(0,W,2)) for y in range(0,H,2)])
if len(s)%2: s.append([bytes(1500)]*340)
raw=b''.join(b'\0'+s[r][y]+s[r+1][y] for r in range(0,len(s),2) for y in range(340)); c=lambda t,x: struct.pack('>I',len(x))+t+x+struct.pack('>I',zlib.crc32(t+x))
open(sys.argv[1],'wb').write(b'\x89PNG\r\n\x1a\n'+c(b'IHDR',struct.pack('>IIBBBBB',W,340*(len(s)//2),8,2,0,0,0))+c(b'IDAT',zlib.compress(raw))+c(b'IEND',b''))
