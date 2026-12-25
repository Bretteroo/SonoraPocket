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
// page. Sonora Pocket shows one pane, laid out for 480x360, so two
// drawings are written:
//   base-<id>.svg  the ground's own picture, as Sonora draws it; the build
//                  scales it to the layout's height and keeps the middle
//   art-<id>.svg   what is drawn about the list's arc, drawn again with
//                  this layout's arc and rows in place of Sonora's. Sonora
//                  puts its rings outside the arc, where its page is; this
//                  layout has no page there, so they go the same distance
//                  inside.
//
// Most styles have a picture in place of those, a program for a graphics
// card. Those are turned into C (glsl-to-c.mjs) and written to motion/made/:
// moving/, which the app draws as it runs, and still/, the pictures that do
// not move, which fetch-sonora.sh has drawn once (stills/) as
// still-<id>.jpg.
import { createHash } from 'node:crypto'
import { mkdirSync, readFileSync, readdirSync, writeFileSync, copyFileSync, rmSync } from 'node:fs'
import { dirname, join, basename } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { translate } from './glsl-to-c.mjs'

const root = join(dirname(fileURLToPath(import.meta.url)), '..')
const theme = join(root, 'sonora-src/app/themes/cr300')
const out = join(root, 'ui/styles')
const source = readFileSync(join(theme, 'styles.js'), 'utf8')

// The layout's screen: the list's arc (ui/src/drum.rs) and where its rows
// meet when the list is at rest.
const LAYOUT = { W: 480, H: 360, WX: 462, WY: 194, ARC: 450, LX: 300, ROW: 54, LINES: '[47, 81, 121, 167, 221, 267, 307, 341]' }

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

const sonora = await load(source, 'pocket-base')

let redrawn = source
for (const [name, value] of Object.entries(LAYOUT)) {
  redrawn = replaceOnce(redrawn, new RegExp(`^const ${name} = [^\\n/]*`, 'm'), `const ${name} = ${value} `)
}
// Inside the list of styles only: the helpers above it keep the arc itself.
const at = redrawn.indexOf('const STYLES_RAW = [')
if (at < 0) throw new Error('styles.js has changed: no list of styles')
redrawn = redrawn.slice(0, at) + redrawn.slice(at).replaceAll('ARC + ', 'ARC - ')
const redrawnStyles = await load(redrawn, 'pocket-art')

const svg = (w, h, body) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}">${body}</svg>\n`
const rgba = (text) => {
  const m = /^rgba\(([\d.]+), ([\d.]+), ([\d.]+), ([\d.]+)\)$/.exec(text || '')
  return m ? m.slice(1).map(Number) : null
}

// --- the pictures ---------------------------------------------------------------
const drawing = await import(pathToFileURL(join(theme, 'pictures.js')).href)

// What every picture starts from and is finished with is written by hand in
// Rust (motion/src/glsl.rs and stage.rs), and so are the first pictures there
// were (motion/src/pictures/). These say which of Sonora's own each was made
// from, so that a change there is not missed.
const CARRIED_OVER = {
  HEAD: 'f890564f0259ada2', FOOT: 'efe16c6868fa63e2',
  lava: 'f5773e5c3a8b2d90', lights: 'a24842b8b619e330', field: '06b868361e1d4020', warp: '3490ebb3b1496f82', silk: '9eab2f02241bbdd5', city: '06fef557c8aae6c8',
  scope: '4b591f4852e6981c', record: '26999717b50c824f', cumulus: 'b61ffef111beb096', pool: '101659e61913c87d', ridges: '964025ad0e4eedcd', shore: 'e6b37f64c784672b',
  rain: '072dee30ca867ee2', snow: '26007a265773a03c', mobile: 'b1ebfeb6471db5d3', kaleidoscope: '1c325b70e69b43f8', glass: '30476cefc194e242', halftone: '1b13f31bab165880',
  tiles: 'a22cbc2b2e6a5f75', pointillist: '511397e594ab6f56', curtain: 'd87b4243fbfc8084', scales: 'b7d627319d8253d7',
}
/** Whether a program is the one it was carried over from, comments aside. */
function known(name, source) {
  const plain = source.replace(/\/\/[^\n]*/g, '').replace(/\s+/g, ' ').trim()
  const is = createHash('sha256').update(plain).digest('hex').slice(0, 16)
  return CARRIED_OVER[name] === is ? null : `${name} is ${is} now`
}
const changed = [known('HEAD', drawing.HEAD), known('FOOT', drawing.FOOT)].filter(Boolean)
if (changed.length) throw new Error(`pictures.js: what every picture starts from has changed (${changed.join(', ')}). Bring motion/src/glsl.rs and stage.rs up to it, then say so in CARRIED_OVER.`)

const byHand = new Set(readdirSync(join(root, 'motion/src/pictures')).map((file) => file.replace(/\.rs$/, '')))
// What a picture has laid out for the whole of Sonora's screen, of which a
// player shows the middle 600 across (check-pictures.py does the same).
const FITTED = JSON.parse(readFileSync(join(root, 'scripts/fitted.json'), 'utf8'))
function fitted(name, text) {
  for (const [from, to] of FITTED[name] || []) {
    if (text.split(from).length !== 2) throw new Error(`${name}: it no longer says "${from}" once (scripts/fitted.json)`)
    text = text.replace(from, to)
  }
  return text
}
const made = { moving: new Map(), still: new Map() }
for (const style of sonora.STYLES) {
  const paint = style.motion || style.drawn
  if (!paint) continue
  const picture = drawing.pictureOf(paint.picture) || await drawing.fetchPicture(paint.picture)
  if (!picture) throw new Error(`${style.id}: there is no picture ${paint.picture}`)
  if (byHand.has(paint.picture)) {
    const why = CARRIED_OVER[paint.picture] && known(paint.picture, picture.source)
    if (why) console.warn(`${why}, and motion/src/pictures/${paint.picture}.rs was carried over from an earlier one`)
    continue
  }
  const to = made[style.motion ? 'moving' : 'still']
  if (!to.has(paint.picture)) to.set(paint.picture, translate(paint.picture, fitted(paint.picture, picture.source), picture.kit ? drawing.KIT : ''))
}
rmSync(join(root, 'motion/made'), { recursive: true, force: true })
for (const [kind, list] of Object.entries(made)) {
  mkdirSync(join(root, 'motion/made', kind), { recursive: true })
  for (const [name, text] of list) writeFileSync(join(root, 'motion/made', kind, `${name}.c`), text)
  const names = [...list.keys()]
  writeFileSync(join(root, `motion/made/${kind}.rs`), `// Made by scripts/make-styles.mjs: the way to the pictures in ${kind}/.

use crate::lanes::{Lanes, Told};
use crate::{Drawn, Picture, grids};

unsafe extern "C" {
${names.map((name) => `    static size_${name}: i32;\n    fn prepare_${name}(stage: *const Told, frame: *mut f32);\n    fn row_${name}(stage: *const Told, frame: *const f32, x: f32, y: f32, step: f32, n: i32, rgba: *mut u8);`).join('\n')}
}

/// A picture by its name.
pub fn get(name: &str) -> Option<Picture> {
    // SAFETY: each size is a constant.
    let (row, prepare, size): (crate::lanes::RowOf, crate::lanes::PrepareOf, i32) = match name {
${names.map((name) => `        "${name}" => (row_${name}, prepare_${name}, unsafe { size_${name} }),`).join('\n')}
        _ => return None,
    };
    Some(Picture { drawn: Drawn::Made(Lanes { row, prepare, size }), grid: grids::of(name) })
}
`)
}

// --- the styles -----------------------------------------------------------------
rmSync(out, { recursive: true, force: true })
mkdirSync(out, { recursive: true })
const styles = []
for (const style of sonora.STYLES) {
  const raw = sonora.__RAW.find((s) => s.id === style.id)
  const drawn = redrawnStyles.__RAW.find((s) => s.id === style.id)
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
    base: null, art: null, photo: null, motion: null, drawn: null, veils: null,
  }
  // How much of the ground lies over its picture: under a list, as a pane of
  // glass; and, over one that stands still, under a page of words, beside the
  // cover on Now Playing, and along the foot of that where the style asks.
  // (Over one that moves, the picture itself sees to all but the first.)
  const paint = style.motion || style.drawn
  if (paint) {
    const read = (name, what) => {
      if (!tokens[name] || !Number.isFinite(Number(tokens[name]))) throw new Error(`${style.id}: ${what} is not where it was (styles.js, ${name})`)
      return Number(tokens[name])
    }
    const pane = /fill-opacity="([\d.]+)"/.exec(decodeURIComponent(tokens['--c3-glass-pic'] || '').replaceAll("'", '"'))
    if (!pane) throw new Error(`${style.id}: the glass of its lens is not where it was (styles.js, --c3-glass-pic)`)
    entry.veils = [Number(pane[1]), ...(style.drawn ? [read('--c3-quiet', 'its quiet'), read('--c3-hush', 'its hush'), paint.words || 0] : [0, 0, 0])]
  }
  // A style in motion: its picture, the six colors it is drawn in, its
  // bound of lightness, the light on the lens's rim, what it takes from the
  // cover, and a photograph it paints from, if it brings one.
  if (style.motion) {
    const m = style.motion
    entry.motion = {
      picture: m.picture, peak: m.peak, rings: m.rings ?? 0, colors: m.colors,
      rim: [m.rim?.[0] || style.ink, m.rim?.[1] ?? 0], cover: m.cover || null, image: null,
      map: Boolean(m.round && m.gray),
    }
    if (m.image) {
      entry.motion.image = basename(new URL(m.image).pathname)
      copyFileSync(join(theme, 'screens', entry.motion.image), join(out, entry.motion.image))
    }
  }
  // One whose picture is drawn once: what stills/ draws it with, and the
  // file it leaves.
  if (style.drawn) {
    const d = style.drawn
    entry.drawn = { picture: d.picture, peak: d.peak, colors: d.colors }
    entry.photo = `still-${style.id}.jpg`
  } else if (raw.photo) {
    entry.photo = basename(new URL(raw.photo).pathname)
    copyFileSync(join(theme, 'screens', entry.photo), join(out, entry.photo))
  } else if (!style.motion && raw.base) {
    entry.base = `base-${style.id}.svg`
    writeFileSync(join(out, entry.base), svg(800, 450, raw.base()))
    const art = drawn.art ? drawn.art() : ''
    if (art) {
      entry.art = `art-${style.id}.svg`
      writeFileSync(join(out, entry.art), svg(LAYOUT.W, LAYOUT.H, art))
    }
  }
  styles.push(entry)
}
writeFileSync(join(out, 'styles.json'), `${JSON.stringify({ default: sonora.DEFAULT_STYLE, styles }, null, 1)}\n`)
console.log(`ui/styles/ now holds ${styles.length} styles, with ${made.moving.size} moving pictures and ${made.still.size} still ones in motion/made/`)
