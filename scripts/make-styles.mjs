// SPDX-License-Identifier: AGPL-3.0-only
//
// Reads the screen styles out of the pinned Sonora sources (the CR300
// theme's styles.js) and writes them where the build finds them:
// ui/styles/styles.json, and each style's backdrop as SVG. The styles stay
// defined in one place; nothing here says what any of them looks like.
//
//   node scripts/make-styles.mjs
//
// Sonora draws each backdrop for an 800x450 screen with a list beside a
// page. The Y2 shows one pane on 480x360, so two drawings are written:
//   base-<id>.svg  the ground's own picture, as Sonora draws it; the build
//                  scales it to the Y2's height and keeps the middle
//   art-<id>.svg   what is drawn about the list's arc, drawn again with the
//                  Y2's arc and rows in place of Sonora's. Sonora puts its
//                  rings outside the arc, where its page is; the Y2 has no
//                  page there, so they go the same distance inside.
import { mkdirSync, readFileSync, writeFileSync, copyFileSync, rmSync } from 'node:fs'
import { dirname, join, basename } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const root = join(dirname(fileURLToPath(import.meta.url)), '..')
const theme = join(root, 'sonora-src/app/themes/cr300')
const out = join(root, 'ui/styles')
const source = readFileSync(join(theme, 'styles.js'), 'utf8')

// The Y2's screen: the list's arc (ui/src/drum.rs) and where its rows meet
// when the list is at rest.
const Y2 = { W: 480, H: 360, WX: 462, WY: 194, ARC: 450, LX: 300, ROW: 54, LINES: '[47, 81, 121, 167, 221, 267, 307, 341]' }

function replaceOnce(text, pattern, with_) {
  if (!pattern.test(text)) throw new Error(`styles.js has changed: ${pattern} not found`)
  return text.replace(pattern, with_)
}

async function load(text, name) {
  // Beside the original, so the pictures it names resolve.
  const file = join(theme, `.${name}.mjs`)
  writeFileSync(file, `${text}\nexport const __RAW = STYLES_RAW\n`)
  try { return await import(pathToFileURL(file).href) } finally { rmSync(file) }
}

const sonora = await load(source, 'y2-base')

let redrawn = source
for (const [name, value] of Object.entries(Y2)) {
  redrawn = replaceOnce(redrawn, new RegExp(`^const ${name} = [^\\n/]*`, 'm'), `const ${name} = ${value} `)
}
// Inside the list of styles only: the helpers above it keep the arc itself.
const at = redrawn.indexOf('const STYLES_RAW = [')
if (at < 0) throw new Error('styles.js has changed: no list of styles')
redrawn = redrawn.slice(0, at) + redrawn.slice(at).replaceAll('ARC + ', 'ARC - ')
const y2 = await load(redrawn, 'y2-art')

const svg = (w, h, body) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}">${body}</svg>\n`
const rgba = (text) => {
  const m = /^rgba\(([\d.]+), ([\d.]+), ([\d.]+), ([\d.]+)\)$/.exec(text || '')
  return m ? m.slice(1).map(Number) : null
}

rmSync(out, { recursive: true, force: true })
mkdirSync(out, { recursive: true })
const styles = []
for (const style of sonora.STYLES) {
  const raw = sonora.__RAW.find((s) => s.id === style.id)
  const drawn = y2.__RAW.find((s) => s.id === style.id)
  const tokens = sonora.styleTokens(style.id)
  const entry = {
    id: style.id, name: style.name, light: style.tone === 'light', ground: style.ground, ink: style.ink,
    // The highlight with nothing playing. `from_cover`: while something
    // plays, Sonora takes it from the cover.
    accent: sonora.swatchOf(style.id), from_cover: !style.accent,
    dim: rgba(tokens['--c3-dim'])?.[3] ?? null, faint: rgba(tokens['--c3-faint'])?.[3] ?? null,
    band_fill: rgba(style.band?.fill), band_line: rgba(style.band?.line),
    still: style.still || null, picture: style.motion?.picture || null,
    colors: style.motion?.colors || null, peak: style.motion?.peak ?? null,
    base: null, art: null, photo: null, motion: null,
  }
  // A style in motion: its picture, the six colors it is drawn in, its
  // bound of lightness, the light on the lens's rim, what it takes from the
  // cover, and a photograph it paints from, if it brings one.
  if (style.motion) {
    const m = style.motion
    entry.motion = {
      picture: m.picture, peak: m.peak, rings: m.rings ?? 0, colors: m.colors,
      rim: [m.rim?.[0] || style.ink, m.rim?.[1] ?? 0], cover: m.cover || null, image: null,
    }
    if (m.image) {
      entry.motion.image = basename(new URL(m.image).pathname)
      copyFileSync(join(theme, 'screens', entry.motion.image), join(out, entry.motion.image))
    }
  }
  if (raw.photo) {
    entry.photo = basename(new URL(raw.photo).pathname)
    copyFileSync(join(theme, 'screens', entry.photo), join(out, entry.photo))
  } else if (!style.motion && raw.base) {
    entry.base = `base-${style.id}.svg`
    writeFileSync(join(out, entry.base), svg(800, 450, raw.base()))
    const art = drawn.art ? drawn.art() : ''
    if (art) {
      entry.art = `art-${style.id}.svg`
      writeFileSync(join(out, entry.art), svg(Y2.W, Y2.H, art))
    }
  }
  styles.push(entry)
}
writeFileSync(join(out, 'styles.json'), `${JSON.stringify({ default: sonora.DEFAULT_STYLE, styles }, null, 1)}\n`)
console.log(`ui/styles/ now holds ${styles.length} styles`)
