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
// Rust (motion/src/glsl.rs and stage.rs), and so are the pictures that a
// player draws quicker that way (motion/src/pictures/). These say which of
// Sonora's own each was made from, so that a change there is not missed.
const CARRIED_OVER = {
  HEAD: '8979322e9bc2002f', FOOT: 'ce90c3da70e5b705',
  lights: 'a24842b8b619e330', field: 'bc5635d1b5ac4f81', warp: '3490ebb3b1496f82', city: '06fef557c8aae6c8', cumulus: 'b61ffef111beb096', pool: '101659e61913c87d',
  ridges: '964025ad0e4eedcd', shore: 'e6b37f64c784672b', rain: '072dee30ca867ee2', snow: '26007a265773a03c', mobile: 'b1ebfeb6471db5d3', glass: '30476cefc194e242',
  pointillist: '511397e594ab6f56', curtain: 'd87b4243fbfc8084', scales: 'ca0cf2c10083b490', planisphere: '04fb4b83e6e58720', linkedrings: '228d9ef70f5d61a1',
  nightblossoms: '52e27cda1c713b21', freshtracks: '09020fe0f9b3b89d', sundial: '6cc93e0aec713260', murmuration: 'edf88f3870c44289', koi: 'a590bb427f8c511c',
  snowglobe: '6cd97b02e0751d30', kaleidoscope: '803259fbb925f5a5', blocks: 'a2e5a7c1f98bfe97', coil: 'cd1963827d4cce95', gondolas: 'c45142667528e87a',
  peloton: '56f15e79c986a333', serpent: 'd2d04dc0eff353d1', record: 'cd4cba8342ea496d', tiles: 'a22cbc2b2e6a5f75', halftone: '1b13f31bab165880', scope: '4b591f4852e6981c',
  orrery: 'b4a5a05037b751af', donuts: '16ce49afaf45082a', azulejos: '8e37da3a442efef3', kites: '4f5f1d0852e78ca2', snapshots: '878c7326df1149ae', seigaiha: 'f78c549d2d4fea71',
  patchwork: 'af5fbe767e84704d', dancefloor: '2e72918b360abc32', balloons: '5328da735057375d', bauhaus: '1a28fc167b231ce9', saturn: 'abd8bdf98048d858',
  solarflare: 'fcb1751f96ae6308', nightflight: '60f693b095ffe92a', rushhour: '76786a02655bec24', downtown: 'b97ccbeaaf8acf20', firstclass: '5012485c853fa568',
  moonlight: '3409b2a1055e677b', lateshow: 'f25cb79c07163bf8', nightcab: '63800fa8727c9be1', laser: '28e044c41ff6b8c6', nighttrain: 'd324803d966cb602',
  synthwave: '1ba32f28ede228a0', headsup: '610a3d5109262ab5', incense: 'e6344324b41d874b', lava: 'f5773e5c3a8b2d90', holofoil: '4e8bd903ee0f4557', dapple: 'da6b64588cf20490',
  maelstrom: '4097eefcb75fb346', inkwash: 'd4ea4d17d6dee384', slipstream: '756772b6e5ff8ba2', seasparkle: '8fd16ff064b3f7d3', plumage: 'e4aa81ce24cd64e7',
  galaxy: '0afe8bb80f6f0fe9', marbled: '3c4a039334caa00f', swell: '7ff121e98dedbdc1', terraincognita: '831456ac9fb48e3c', plasma: '5d7e92b13db0023e', guilloche: 'acd1e5ed09ca6fd3',
  pursuit: '134ae547d6e71b96', penrose: 'bf65b7a6d9b24aec', curvestitch: 'd8828dbc597315b7', torsion: '9799e840920ca045', helix: '5db5b68948325d38', ruledsurface: '63ca3e01cf60b456',
  mainframe: 'a9931f6e48660f90', knotwork: '4039a4770e3caa80', rosewindow: 'ab75348968daee2d', harmonics: '1bfc36b11f4e4db9', impossible: 'ec18b2d7ac35f302',
  conservatory: '9a72fa97eef228dc', jellies: 'fa9eccd68808dc43', parasol: '3c411de435f3127e', earthrise: '229490700178616a', lanterns: '4f8b0569cffb1a3b',
  windowcat: '62e3a7e72b597699', nixie: '3b8602f43b975714', cloudnine: 'c5e2de005c890b34', cloudsea: '22b5baf5a8d6bce0',
  loxodrome: '488d2486b6f948e1', chiffon: 'ac7641175e4f4cd3', rainrings: 'b19f754ec0f46eac', slotcanyon: '485aa5eb3d91b41d', inkwater: 'ce0acd6ddbda4180', fiberoptic: '4e8be86be9b60b58',
  loworbit: '0f00bada9953c1f2', silk: '60aa2361c00fb574',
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
  if (!names.length) {
    writeFileSync(join(root, `motion/made/${kind}.rs`), `// Made by scripts/make-styles.mjs: there is no picture in ${kind}/, as each has been written by hand.

pub fn get(_: &str) -> Option<crate::Picture> {
    None
}
`)
    continue
  }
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
    entry.veils = [Number(pane[1]), ...(style.drawn ? [read('--c3-quiet', 'its quiet'), read('--c3-hush', 'its hush'), paint.words || 0] : [0, 0, 0]), paint.halo || 0]
    // The shade its type stands in, if it has one: how soft that is, over the
    // glass and where there is none, is in ui/src/text.rs.
    const soft = (name) => (tokens[name] || '').split('px').slice(0, -1).map((part) => part.split(' ').at(-1)).join(' ')
    if (paint.halo && (soft('--c3-halo') !== '2 3 6' || soft('--c3-halo-bare') !== '2 3 6 10 18')) throw new Error(`${style.id}: the shade of its type has changed (styles.js, --c3-halo)`)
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
