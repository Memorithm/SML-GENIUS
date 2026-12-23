"""Run a pinned model offline. Each arm gets a fresh process. Linux CPU."""
import os,sys,resource,time,subprocess
from pathlib import Path
exe,image,pin,root,suite,arm=sys.argv[1:]
stem=Path(root)/suite
src=stem.with_suffix('.oracle') if arm=='oracle' and stem.with_suffix('.oracle').exists() else stem.with_suffix('.in')
before=time.monotonic()
with open(str(stem)+'.'+arm+'.out','x') as out,open(str(stem)+'.'+arm+'.log','x') as log:
    subprocess.run([exe,'--a23-read',image,pin,arm,src],stdout=out,stderr=log,check=True)
    print("seconds",time.monotonic()-before,"peak_kib",resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss,file=log)
