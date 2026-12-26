"""Offline developer tool. Extract contrast descriptors, never ship game sprites."""
from pathlib import Path
from hashlib import sha256
from urllib.request import urlopen
from PIL import Image
import math

root = Path(__file__).resolve().parents[1]
folder = root / "target/runes"
folder.mkdir(parents=True, exist_ok=True)
base = "https://raw.githubusercontent.com/iulicafarafrica/PathOfExpedition2/main/src-tauri/resources/data/runes/"
entries = []
vectors = bytearray()
for line in (root/"scripts/catalog.txt").read_text().splitlines():
    slug, name, digest = line.split()
    path = folder / (slug+".webp")
    if not path.exists():
        with urlopen(base+"rune-"+slug+".webp",timeout=30) as resp:
            path.write_bytes(resp.read(65536))
    assert sha256(path.read_bytes()).hexdigest() == digest
    with Image.open(path) as sample:
        assert sample.size == (64,64)
        alpha = list(sample.getchannel("A").get_flattened_data())
    (folder / (name+".alpha")).write_bytes(bytes(alpha))
    for cutoff in (62,120,165):
        points = [(i%64,i//64) for i,a in enumerate(alpha) if a>cutoff]
        x0,y0 = map(min,zip(*points))
        x1,y1 = map(max,zip(*points))
        hist = [0.0]*256
        for i,a in enumerate(alpha):
            x,y = i%64,i//64
            if not (x0<=x<=x1 and y0<=y<=y1):
                continue
            u = (x-x0+0.5)*16/(x1+1-x0)-0.5
            v = (y-y0+0.5)*16/(y1+1-y0)-0.5
            for j in (math.floor(v), math.floor(v)+1):
                for k in (math.floor(u), math.floor(u)+1):
                    if 0<=k<16 and 0<=j<16:
                        hist[j*16+k] += a*(1-abs(k-u))*(1-abs(j-v))
        mean = sum(hist)/256
        norm = math.sqrt(sum((a-mean)**2 for a in hist))
        vectors.extend(max(0,min(255,round(128+460*(a-mean)/norm))) for a in hist)
    entries.append('"'+name+'"')
assert len(entries)==len(set(entries))==33
out = root / "crates/app/src"
(out/"runes.bin").write_bytes(vectors)
(out/"names.in").write_text("[\n    "+",\n    ".join(entries)+",\n]\n",newline="\n")





