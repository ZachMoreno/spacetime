"""How soon and how fast a helper records: python3 measure.py <helper> <how many at once>"""
import os, subprocess, sys, threading, time
def one(n):
    env = dict(os.environ, RUST_LOG="info")
    p = subprocess.Popen([sys.argv[1], "run", "--synthetic"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, env=env)
    seen = []; t0 = time.monotonic()
    def read():
        while len(head := p.stdout.read(5)) == 5:
            body = p.stdout.read(int.from_bytes(head[1:], "big"))
            seen.append((time.monotonic() - t0, chr(head[0]), len(body), body[:80] if head[:1] == b"E" else b""))
    r = threading.Thread(target=read); r.start()
    time.sleep(2); asked = time.monotonic() - t0
    p.stdin.write(b"r"); p.stdin.flush(); time.sleep(8)
    stop = time.monotonic() - t0; p.stdin.write(b"s"); p.stdin.flush(); time.sleep(4); p.stdin.close(); r.join()
    m = [s for s in seen if s[1] == "M"]; live = [s[0] for s in seen if s[1] == "P" and asked < s[0] < stop]
    gap = max((b - a for a, b in zip([asked] + live, live + [stop])), default=8)
    media = [s for s in m if s[0] > m[0][0] + 0.05]
    print(f"{n}: header +{m[0][0]-asked:.2f}s, first media +{media[0][0]-asked:.2f}s" if media else f"{n}: no media", f"bytes {sum(s[2] for s in m)}, frames in 8 s: {len(live)}, longest stall {gap:.2f}s", "end", [(round(s[0]-stop, 2), s[3]) for s in seen if s[1] == "E"], flush=True)
ts = [threading.Thread(target=one, args=(n,)) for n in range(int(sys.argv[2]))]
[t.start() for t in ts]; [t.join() for t in ts]
