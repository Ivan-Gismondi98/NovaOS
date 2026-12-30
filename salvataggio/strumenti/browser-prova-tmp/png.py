import glob,zlib,struct
for f in sorted(glob.glob('out/*/*.ppm')):
    b=open(f,'rb').read(); p=b.split(None,4)[:4]; w,h=int(p[1]),int(p[2]); d=b[-w*h*3:]
    raw=b''.join(b'\0'+d[y*w*3:(y+1)*w*3] for y in range(h)); c=lambda t,x: struct.pack('>I',len(x))+t+x+struct.pack('>I',zlib.crc32(t+x))
    n=f.replace('/','-')[4:-4]+'.png'
    open('out/'+n,'wb').write(b'\x89PNG\r\n\x1a\n'+c(b'IHDR',struct.pack('>IIBBBBB',w,h,8,2,0,0,0))+c(b'IDAT',zlib.compress(raw))+c(b'IEND',b'')); print(n,w,h)
