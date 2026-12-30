#!/usr/bin/env python3
"""Fill in the sample pages, and show them as a friend would see them.

    python3 preview.py            # writes preview.html
    python3 preview.py --watch    # and again whenever you save something
"""
import base64, html, json, pathlib, re, sys, time

HERE = pathlib.Path(__file__).parent
PAGES = [("default.html", "Default"), ("late-night.html", "Late night"), ("2005.html", "2005")]
COLOURS = ["f2a65a 22577a", "7bdff2 5b2a86", "b2f7ef d1495b", "ffd166 2d6a4f", "f7aef8 1d3557", "ff9b85 3d405b", "caffbf 7f5539", "a0c4ff 9d0208", "ffc6ff 264653"]


def portrait(n, big=False):
    """A made-up face, as no real one belongs in a sample."""
    back, front = ("#" + c for c in COLOURS[n].split())
    phones = f'<path d="M27 47a23 23 0 0 1 46 0" fill="none" stroke="#14181c" stroke-width="5"/><rect x="21" y="43" width="10" height="17" rx="5" fill="#14181c"/><rect x="69" y="43" width="10" height="17" rx="5" fill="#14181c"/>' if big else ""
    svg = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><rect width="100" height="100" fill="{back}"/><circle cx="{20 + n * 7}" cy="20" r="26" fill="#fff" opacity=".22"/><path d="M12 104c0-24 17-35 38-35s38 11 38 35z" fill="{front}"/><circle cx="50" cy="47" r="20" fill="{front}"/><circle cx="50" cy="47" r="20" fill="#fff" opacity=".28"/>{phones}</svg>'
    return "data:image/svg+xml;base64," + base64.b64encode(svg.encode()).decode()


def fill(page, me):
    text = html.escape
    items = lambda rows: "".join(f"<li>{r}</li>" for r in rows)
    values = {
        "name": text(me["name"]),
        "status": text(me["status"]),
        "picture": portrait(0, big=True),
        "links": "<ul>" + items(f'<a href="{text(l["url"])}">{text(l["label"])}</a>' for l in me["links"]) + "</ul>",
        "top8": "<ol>" + items(f'<img src="{portrait(i + 1)}" alt=""><span>{text(n)}</span>' for i, n in enumerate(me["top8"][:8])) + "</ol>",
    }
    page = re.sub(r"\{\{(\w+)\}\}", lambda m: values.get(m[1], m[0]), page)
    # Fonts beside the page go inside it.
    font = lambda m: f"url(data:font/woff2;base64,{base64.b64encode((HERE / m[1]).read_bytes()).decode()})"
    page = re.sub(r"url\(([\w-]+\.woff2)\)", font, page)
    # First in line, so nothing in the page comes before it.
    rules = "default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:; media-src data:; form-action 'none'; base-uri 'none'"
    return f'<!doctype html><meta http-equiv="Content-Security-Policy" content="{rules}">' + re.sub(r"(?i)^\s*<!doctype html>", "", page)


def build():
    me = json.loads((HERE / "profile.json").read_text())
    pages = [{"name": name, "html": fill((HERE / file).read_text(), me)} for file, name in PAGES]
    data = json.dumps({"name": me["name"], "handle": me["handle"], "picture": portrait(0, big=True), "pages": pages}).replace("<", "\\u003c")
    shell = (HERE / "viewer.html").read_text()
    (HERE / "preview.html").write_text(shell.replace("/*DATA*/null", data))
    for p in pages:
        print(f'{p["name"]}: {len(p["html"].encode()) / 1024:.0f} KB')


def saved():
    return max(f.stat().st_mtime for f in HERE.iterdir() if f.name != "preview.html")


build()
if "--watch" in sys.argv:
    last = saved()
    while True:
        time.sleep(0.3)
        if saved() != last:
            last = saved()
            try:
                build()
            except (ValueError, KeyError, OSError) as e:
                print("not yet:", e)
