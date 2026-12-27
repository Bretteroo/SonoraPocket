#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Hold every picture scripts/glsl-to-c.mjs has made against Sonora's own.

  check-pictures.py [NAME ...] [--keep DIR] [--gpu]

Each picture is drawn twice from the same facts, at a few different moments:
by a browser running Sonora's program, and by the C made from it. The two
have to agree at nearly every point. A graphics card's sine is a rough one,
and Sonora's random numbers are made with it, so both sides are given random
numbers that come out alike instead (motion/src/glsl.rs, `alike`).

Needs Node, and Playwright for Python with its Chromium. Run it after taking
a newer Sonora. --keep leaves both drawings of each in DIR as PNG files.
--gpu has the browser draw on this computer's graphics card: without it, a
few programs (Ink Wash, Plasma Globe) take gigabytes to get ready.

Some numbers that come out alike lie so near 1 that a card rounds one of
them to 0, and a small part of a picture is then another, though both are
right. Look at what --keep leaves before blaming the C.
"""

import argparse
import base64
import json
import math
import os
import subprocess
import sys
import tempfile
from pathlib import Path

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parent.parent
W, H = 320, 180
# A point counts as off when any of its colors is further away than this,
# and a picture when more than this share of its points are. Edges fall on
# one side or the other of a point by the last digits of a sum.
FAR = 12
SHARE = 0.01
# How many drawings one browser makes.
EACH = 4

# Every style's picture, from Sonora's own files: what it is drawn with, and its program.
LIST = """
const theme = new URL(process.argv[1])
const S = await import(new URL('styles.js', theme)), P = await import(new URL('pictures.js', theme))
const seen = new Set(), out = []
for (const style of S.STYLES) {
  const paint = S.paintOf(style)
  if (!paint || seen.has(paint.picture)) continue
  seen.add(paint.picture)
  const picture = P.pictureOf(paint.picture) || await P.fetchPicture(paint.picture)
  out.push({ picture: paint.picture, style: style.id, still: !style.motion, light: style.tone === 'light', peak: paint.peak, rings: paint.rings || 0, colors: paint.colors, ground: style.ground, photo: Boolean(paint.image), program: P.programOf(picture) })
}
console.log(JSON.stringify(out))
"""

# Random numbers that come out alike, in place of Sonora's three.
ALIKE = """
vec2 alike(vec3 p) { vec3 q = fract(p * 0.1031); q += dot(q, q.yzx + 33.33); return fract(vec2((q.x + q.y) * q.z, (q.x + q.z) * q.y)); }
// (Where the tables of those for whole numbers begin again: lanes.rs.)
vec2 kept(vec2 p) { return mod(p == floor(p) ? mod(p + 64.0, 256.0) - 64.0 : p, 149.0); }
float hash1(float n) { return alike(vec3(mod(n == floor(n) ? mod(n + 256.0, 1024.0) - 256.0 : n, 719.0))).x; }
float hash2(vec2 p) { return alike(kept(p).xyx).x; }
vec2 hash22(vec2 p) { return alike(kept(p).xyx); }
"""

PAGE = """() => {
  const canvas = document.createElement('canvas')
  canvas.width = %d; canvas.height = %d
  const gl = canvas.getContext('webgl', { alpha: false, antialias: false, preserveDrawingBuffer: true })
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer())
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW)
  // (The last is a photograph, which neither side is given: all black.)
  const textures = [0, 1, 2, 3].map((unit) => {
    const made = gl.createTexture()
    gl.activeTexture(gl.TEXTURE0 + unit); gl.bindTexture(gl.TEXTURE_2D, made)
    for (const [n, v] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, n, v)
    return made
  })
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array([0, 0, 0, 255]))
  window.draw = (program, job) => {
    const shader = (type, text) => { const s = gl.createShader(type); gl.shaderSource(s, text); gl.compileShader(s); if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s)); return s }
    const p = gl.createProgram()
    gl.attachShader(p, shader(gl.VERTEX_SHADER, 'attribute vec2 a_at; void main() { gl_Position = vec4(a_at, 0.0, 1.0); }'))
    gl.attachShader(p, shader(gl.FRAGMENT_SHADER, program))
    gl.bindAttribLocation(p, 0, 'a_at'); gl.linkProgram(p)
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p))
    gl.viewport(0, 0, canvas.width, canvas.height); gl.useProgram(p)
    gl.enableVertexAttribArray(0); gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0)
    ;[['cover', 32], ['sleeve', 128], ['sleeveWas', 128]].forEach(([name, side], unit) => {
      gl.activeTexture(gl.TEXTURE0 + unit); gl.bindTexture(gl.TEXTURE_2D, textures[unit])
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, side, side, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(job[name]))
      const at = gl.getUniformLocation(p, `u_${name}`); if (at) gl.uniform1i(at, unit)
    })
    const photo = gl.getUniformLocation(p, 'u_photo'); if (photo) gl.uniform1i(photo, 3)
    for (const [name, v] of Object.entries({ ...job, res: [canvas.width, canvas.height], shift: [0, 0], photoOn: 0 })) {
      const at = gl.getUniformLocation(p, `u_${name}`)
      if (!at || ['cover', 'sleeve', 'sleeveWas'].includes(name)) continue
      if (typeof v === 'number') gl.uniform1f(at, v); else if (Array.isArray(v)) gl[`uniform${v.length}fv`](at, v)
    }
    gl.drawArrays(gl.TRIANGLES, 0, 3)
    const px = new Uint8Array(canvas.width * canvas.height * 4)
    gl.readPixels(0, 0, canvas.width, canvas.height, gl.RGBA, gl.UNSIGNED_BYTE, px)
    gl.deleteProgram(p)
    let out = ''
    for (let i = 0; i < px.length; i += 32768) out += String.fromCharCode(...px.subarray(i, i + 32768))
    return btoa(out)
  }
}""" % (W, H)


def light(color):
    part = [int(color[i : i + 2], 16) / 255 for i in (1, 3, 5)]
    return [v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4 for v in part]


def texture(side, k):
    """A cover of sorts: a few soft waves of color."""
    out = []
    for y in range(side):
        for x in range(side):
            u, v = x / side, y / side
            out += [int(127.5 + 127 * math.sin(k + 5 * u + 3 * v)), int(127.5 + 127 * math.sin(2 * k + 4 * v - 6 * u)), int(127.5 + 127 * math.sin(3 * k + 9 * u * v)), 255]
    return out


def moments(style):
    """What a picture is told: the page and the time, at Home and on Now Playing."""
    same = {
        "seed": 431.7, "spin": 1.2, "ground": light(style["ground"]), "rim": [0.9, 0.7, 0.5, 0.0], "coverLook": [0.8, 0.6, 1.4, 0.0],
        "cover": texture(32, 0.3), "sleeve": texture(128, 1.1), "sleeveWas": texture(128, 2.7), "look": [style["peak"], style["rings"], 40.0, 1.0 if style["light"] else 0.0],
        **{f"c{i}": light(c) for i, c in enumerate(style["colors"])},
    }
    if style["still"]:
        return [{**same, "time": 0.0, "page": [0, 0, 0, 0], "move": [0, 0, 0, 0], "place": 0.5, "art": [110, 132, 84, 0], "ring": [152, 243, 74, 0], "tune": [0, 0, 1, 0], "hours": [0, 1], "sun": [0, 0, 1]}]
    return [
        {**same, "time": 75.0, "page": [1, 0, 1, 0.4], "move": [0, 3, 0, 0], "place": 0.3, "art": [156, 200, 100, 0], "ring": [252, 242.5, 74, 1], "tune": [1, 0, 1, 0], "hours": [36610.4, 1], "sun": [0.36, -0.39, 0.85]},
        {**same, "time": 1234.5, "page": [0, 0, 0.6, 0.8], "move": [1, -7, 0.4, 0.5], "place": 0.9, "art": [166, 210, 110, 1], "ring": [252, 242.5, 74, 0], "tune": [3, 2, 0.4, 0], "hours": [79200.2, 0], "sun": [-0.8, 0.2, -0.57]},
    ]


def main():
    say = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    say.add_argument("names", nargs="*")
    say.add_argument("--keep")
    say.add_argument("--gpu", action="store_true")
    args = say.parse_args()
    theme = (ROOT / "sonora-src/app/themes/cr300").as_uri() + "/"
    styles = json.loads(subprocess.run(["node", "--input-type=module", "-e", LIST, theme], stdout=subprocess.PIPE, check=True).stdout)
    by_hand = {p.stem for p in (ROOT / "motion/src/pictures").glob("*.rs")}
    styles = [s for s in styles if (s["picture"] in args.names if args.names else s["picture"] not in by_hand)]
    jobs = [(s, {**m, "picture": s["picture"], "name": f"{s['picture']}-{n}"}) for s in styles for n, m in enumerate(moments(s))]
    fitted = json.loads((ROOT / "scripts/fitted.json").read_text())
    bad = []
    with tempfile.TemporaryDirectory() as temp:
        (Path(temp) / "jobs.json").write_text(json.dumps([job for _, job in jobs]))
        subprocess.run(["cargo", "run", "--quiet", "--release", "-p", "sonora-motion", "--features", "still", "--example", "draw", "--target-dir", "target/check", "--", f"{temp}/jobs.json", temp], cwd=ROOT, env={**os.environ, "SONORA_CHECK": "1"}, check=True)
        with sync_playwright() as p:
            browser = None
            for n, (style, job) in enumerate(jobs):
                # A browser keeps the memory of every program it has drawn
                # with, and all of these come to more than a computer has.
                if n % EACH == 0:
                    if browser:
                        browser.close()
                    browser = p.chromium.launch(args=["--use-angle=gl-egl", "--enable-gpu", "--ignore-gpu-blocklist"] if args.gpu else ["--use-angle=swiftshader", "--enable-unsafe-swiftshader"])
                    page = browser.new_page()
                    page.evaluate(PAGE)
                program = style["program"]
                for old, new in fitted.get(style["picture"], []):
                    program = program.replace(old, new)
                # The same random numbers, and the arc where it is on a player.
                start = program.index("float hash1(float n)")
                end = program.index("\n", program.index("vec2 hash22(vec2 p)"))
                program = program[:start] + ALIKE + program[end:]
                # What gathers about Home's cover has its place, there too.
                written = ROOT / f"motion/src/pictures/{style['picture']}.rs"
                about_home = written.exists() and "WY" in written.read_text()
                for name, sonora, player in (("WX", "984.0", "988.25"), ("WY", "243.0", "242.5" if about_home else "263.75"), ("LX", "152.0", "252.0")):
                    program = program.replace(f"const float {name} = {sonora};", f"const float {name} = {player};")
                theirs = base64.b64decode(page.evaluate("([program, job]) => draw(program, job)", [program, job]))
                # A browser's rows go up.
                theirs = b"".join(theirs[y * W * 4 : (y + 1) * W * 4] for y in range(H - 1, -1, -1))
                ours = (Path(temp) / f"{job['name']}.rgba").read_bytes()
                off = total = worst = 0
                for y in range(H):
                    for x in range(W):
                        # The browser rounds its corners off.
                        if (x < 12 or x >= W - 12) and (y < 12 or y >= H - 12):
                            continue
                        i = (y * W + x) * 4
                        far = max(abs(theirs[i + n] - ours[i + n]) for n in range(3))
                        total += 1
                        off += far > FAR
                        worst = max(worst, far)
                share = off / total
                if share > SHARE:
                    bad.append(job["name"])
                print(f"{'OFF ' if share > SHARE else '    '}{job['name']:<22} {share:6.2%} of points off, the worst by {worst}", flush=True)
                if args.keep:
                    from PIL import Image

                    Path(args.keep).mkdir(parents=True, exist_ok=True)
                    for who, data in (("theirs", theirs), ("ours", ours)):
                        Image.frombytes("RGBA", (W, H), data).convert("RGB").save(Path(args.keep) / f"{job['name']}-{who}.png")
            if browser:
                browser.close()
    print(f"{len(jobs) - len(bad)} of {len(jobs)} drawings agree")
    if bad:
        sys.exit(f"off: {' '.join(bad)}")


if __name__ == "__main__":
    main()
