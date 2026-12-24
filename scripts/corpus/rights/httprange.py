"""Seekable read-only file over HTTP range requests (used by cc_meta.py to read parquet columns).

TLS: requests' default trust store, or the bundle named by SMD_CA_BUNDLE (behind a TLS proxy).
"""
import io, os, requests
CA = os.environ.get('SMD_CA_BUNDLE', '')
class HTTPRangeFile(io.RawIOBase):
    def __init__(self, url):
        self.url = url; self.s = requests.Session(); self.s.verify = CA if CA and os.path.exists(CA) else True
        r = self.s.head(url, allow_redirects=True); r.raise_for_status()
        self.url = r.url; self.size = int(r.headers['Content-Length']); self.pos = 0
    def readable(self): return True
    def seekable(self): return True
    def tell(self): return self.pos
    def seek(self, off, whence=0):
        self.pos = off if whence == 0 else (self.pos + off if whence == 1 else self.size + off); return self.pos
    def readinto(self, b):
        n = min(len(b), self.size - self.pos)
        if n <= 0: return 0
        for _ in range(6):
            try:
                r = self.s.get(self.url, headers={'Range': f'bytes={self.pos}-{self.pos+n-1}'}, timeout=120)
                r.raise_for_status(); break
            except Exception:
                import time; time.sleep(5)
        data = r.content; b[:len(data)] = data; self.pos += len(data); return len(data)
