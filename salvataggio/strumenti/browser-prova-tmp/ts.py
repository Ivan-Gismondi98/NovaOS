import sys,time
t=time.time()
for l in sys.stdin.buffer:
    sys.stdout.write('%6.1f '%(time.time()-t)+l.decode(errors='replace')); sys.stdout.flush()
