// SPDX-License-Identifier: AGPL-3.0-only
//
// Turns a picture of Sonora's (CR300's pictures.js and pictures/), a program
// in the shading language for a graphics card, into C for a player's
// processor. scripts/make-styles.mjs calls it; nothing here knows of styles.
//
// A graphics card works out each point of the screen by itself, thousands
// at a time. A small processor has to be cleverer, and what is written is
// so in two ways:
//
// It draws four points of a row at once, in the processor's vector unit
// (motion/src/lanes.h). Where the four part ways (an if, a loop some of them
// leave), each way is gone for all four and only the ones that belong there
// keep what comes of it, which is what a graphics card does, too.
//
// And it does nothing at every point that is the same at all of them. Every
// value has a level: STILL, the same all over a frame (where a leaf hangs);
// EVEN, the same for the four points (how high on the screen they are); or
// WIDE, one for each. What is still and costs something is taken out into
// `prepare`, which runs once a frame and leaves it in a structure for the
// picture to read.
//
// The language is read as far as Sonora's pictures use it: functions, loops
// that count, if, lists of a set length, and expressions; no structures and
// no preprocessor. Anything else stops the translation with the line it is on.

// --- reading -----------------------------------------------------------------

const TOKEN = /\s+|\/\/[^\n]*|\/\*[\s\S]*?\*\/|((?:\d+\.\d*|\.\d+)(?:[eE][+-]?\d+)?|\d+[eE][+-]?\d+)|(\d+)|([A-Za-z_]\w*)|(\+\+|--|<=|>=|==|!=|&&|\|\||\^\^|[+\-*/]=|[-+*/<>=!?:;,.(){}[\]])/y

function tokens(source) {
  const out = []
  TOKEN.lastIndex = 0
  while (TOKEN.lastIndex < source.length) {
    const at = TOKEN.lastIndex
    const m = TOKEN.exec(source)
    if (!m) throw new Error(`line ${lineOf(source, at)}: ${JSON.stringify(source.slice(at, at + 20))} is not understood`)
    if (m[1] !== undefined) out.push({ kind: 'float', text: m[1], at })
    else if (m[2] !== undefined) out.push({ kind: 'int', text: m[2], at })
    else if (m[3] !== undefined) out.push({ kind: 'name', text: m[3], at })
    else if (m[4] !== undefined) out.push({ kind: 'mark', text: m[4], at })
  }
  out.push({ kind: 'end', text: '', at: source.length })
  return out
}

const lineOf = (source, at) => source.slice(0, at).split('\n').length

const TYPES = new Set(['void', 'float', 'int', 'bool', 'vec2', 'vec3', 'vec4', 'mat2', 'mat3'])
const SIZE = { float: 1, vec2: 2, vec3: 3, vec4: 4 }
const VEC = { 1: 'float', 2: 'vec2', 3: 'vec3', 4: 'vec4' }

/** What a picture is told (pictures.js, HEAD). In C each is a field of
 *  `stage` of the same name, less its u_. */
const UNIFORMS = {
  u_time: 'float', u_place: 'float', u_spin: 'float', u_seed: 'float', u_photoOn: 'float', u_hours: 'vec2', u_sun: 'vec3', g_pan: 'vec2', u_page: 'vec4', u_move: 'vec4', u_art: 'vec4', u_ring: 'vec4',
  u_tune: 'vec4', u_look: 'vec4', u_rim: 'vec4', u_coverLook: 'vec4', u_ground: 'vec3', u_c0: 'vec3', u_c1: 'vec3', u_c2: 'vec3', u_c3: 'vec3', u_c4: 'vec3', u_c5: 'vec3',
}
/** The numbers every picture has (pictures.js, HEAD), as motion/src/lanes.h
 *  has them: the wheel and its arc are where they are on a player. */
const CONSTANTS = { W: 'SCREEN_W', H: 'SCREEN_H', WX: 'WHEEL_X', WY: 'WHEEL_Y', ARC: 'WHEEL_ARC', LX: 'LEFT_X', TAU: 'TAU' }

/** The functions every picture has (pictures.js, HEAD), which lanes.h has
 *  too: what each takes and gives, and what it costs next to a sum. */
const SHARED = {
  hash1: [['float'], 'float', 6], hash2: [['vec2'], 'float', 6], hash22: [['vec2'], 'vec2', 8], noise: [['vec2'], 'float', 16], fbm: [['vec2'], 'float', 80], fbm3: [['vec2'], 'float', 50],
  turn: [['vec2', 'float'], 'vec2', 20], luma: [['vec3'], 'float', 3], own: [['float'], 'vec2', 12], pal: [['float'], 'vec3', 4],
  coverAt: [['vec2'], 'vec3', 60], sleeveMix: [['vec2', 'float'], 'vec3', 60], sleeveAt: [['vec2'], 'vec3', 60], sleeveInk: [['vec2'], 'vec3', 60],
  edgeOf: [['vec2', 'vec4', 'float'], 'float', 12], coverEdge: [['vec2', 'float'], 'float', 12],
}

/** The language's own functions: how the type of the answer follows from the
 *  arguments, and what each costs next to a sum. */
const same = (args) => args.find((a) => SIZE[a.ty] > 1)?.ty || args[0].ty
const number_ = () => 'float'
const BUILT_IN = {
  radians: [same, 1], degrees: [same, 1], sin: [same, 9], cos: [same, 9], tan: [same, 20], asin: [same, 18], acos: [same, 18], atan: [same, 14],
  pow: [same, 18], exp: [same, 9], log: [same, 9], exp2: [same, 9], log2: [same, 9], sqrt: [same, 5], inversesqrt: [same, 5],
  abs: [same, 1], sign: [same, 2], floor: [same, 2], ceil: [same, 2], fract: [same, 3], mod: [same, 5], min: [same, 1], max: [same, 1], clamp: [same, 2], mix: [same, 3], step: [same, 1], smoothstep: [same, 7],
  length: [number_, 7], distance: [number_, 8], dot: [number_, 2], cross: [() => 'vec3', 6], normalize: [same, 9], reflect: [same, 5],
}

class Reader {
  constructor(source, name) {
    this.source = source
    this.name = name
    this.list = tokens(source)
    this.i = 0
    this.functions = new Map()
    this.own = []
    this.globals = new Map()
    this.scopes = []
    this.count = 0
  }

  fail(why, token = this.list[this.i]) {
    throw new Error(`${this.name}, line ${lineOf(this.source, token.at)}: ${why}`)
  }

  get next() { return this.list[this.i] }
  is(text) { return this.next.text === text && this.next.kind !== 'end' }
  take(text) { if (!this.is(text)) return false; this.i += 1; return true }
  need(text) { if (!this.take(text)) this.fail(`expected ${text} and found ${this.next.text || 'the end'}`) }
  word() { if (this.next.kind !== 'name') this.fail(`expected a name and found ${this.next.text}`); return this.list[this.i++].text }
  type() { const w = this.word(); if (!TYPES.has(w)) this.fail(`${w} is no type`, this.list[this.i - 1]); return w }

  // ---- names

  find(name) {
    for (let n = this.scopes.length - 1; n >= 0; n -= 1) { const found = this.scopes[n].get(name); if (found) return found }
    return this.globals.get(name) || null
  }
  declare(name, ty, kind) {
    const symbol = { name, ty, kind, id: this.count++, writes: 0 }
    this.scopes[this.scopes.length - 1].set(name, symbol)
    return symbol
  }
  scoped(read) { this.scopes.push(new Map()); try { return read() } finally { this.scopes.pop() } }

  // ---- the whole

  program() {
    while (this.next.kind !== 'end') {
      const constant = this.take('const')
      const ty = this.type()
      const name = this.word()
      if (this.is('(')) { this.function(ty, name); continue }
      for (let first = true; ; first = false) {
        const own = first ? name : this.word()
        const symbol = { name: own, ty, kind: constant ? 'const' : 'global', id: this.count++, writes: 0 }
        if (this.take('=')) symbol.init = this.assignment()
        if (constant && !symbol.init) this.fail(`${own} is a constant without a value`)
        this.globals.set(own, symbol)
        if (!this.take(',')) break
      }
      this.need(';')
    }
    return this
  }

  function(ty, name) {
    this.need('(')
    this.scopes.push(new Map())
    const params = []
    if (this.is('void')) this.take('void')
    while (!this.is(')')) {
      const way = this.take('inout') ? 'inout' : this.take('out') ? 'out' : (this.take('in'), 'in')
      const kind = this.type()
      const param = this.declare(this.word(), kind, 'param')
      param.way = way
      params.push(param)
      if (!this.take(',')) break
    }
    this.need(')')
    const made = { name, ty, params, body: null }
    this.functions.set(name, made)
    this.own.push(made)
    made.body = this.block()
    this.scopes.pop()
  }

  // ---- what is done

  block() {
    this.need('{')
    return this.scoped(() => {
      const list = []
      while (!this.is('}')) list.push(...this.statement())
      this.need('}')
      return { is: 'block', list }
    })
  }

  /** What an if, an else, or a loop does, in a scope of its own. */
  body() { return this.is('{') ? this.block() : this.scoped(() => ({ is: 'block', list: this.statement() })) }

  statement() {
    if (this.take(';')) return []
    if (this.is('{')) return [this.block()]
    if (this.take('if')) {
      this.need('(')
      const test = this.expression()
      this.need(')')
      const then = this.body()
      return [{ is: 'if', test, then, other: this.take('else') ? this.body() : null }]
    }
    if (this.is('for')) return [this.loop()]
    if (this.take('return')) { const value = this.is(';') ? null : this.expression(); this.need(';'); return [{ is: 'return', value }] }
    if (this.take('break')) { this.need(';'); return [{ is: 'break' }] }
    if (this.take('continue')) { this.need(';'); return [{ is: 'continue' }] }
    if (this.is('const') || (this.next.kind === 'name' && TYPES.has(this.next.text) && this.list[this.i + 1].kind === 'name')) {
      this.take('const')
      const ty = this.type()
      const list = []
      do {
        const name = this.word()
        let length = 0
        if (this.take('[')) { length = Number(this.next.text); this.i += 1; this.need(']') }
        // What it is set to is read first: it may be of an outer variable of the same name.
        const init = this.take('=') ? this.assignment() : null
        const symbol = this.declare(name, ty, 'local')
        symbol.length = length
        list.push({ is: 'let', symbol, init })
      } while (this.take(','))
      this.need(';')
      return list
    }
    const value = this.expression()
    this.need(';')
    return [{ is: 'do', value }]
  }

  /** for (int i = A; i < B; i++), or down, with numbers for A and B. */
  loop() {
    const start = this.next
    this.need('for')
    this.need('(')
    return this.scoped(() => {
      this.need('int')
      const symbol = this.declare(this.word(), 'int', 'counter')
      const whole = () => { const minus = this.take('-'); if (this.next.kind !== 'int') this.fail('a loop counts between whole numbers'); return (minus ? -1 : 1) * Number(this.list[this.i++].text) }
      this.need('=')
      const from = whole()
      this.need(';')
      if (this.word() !== symbol.name) this.fail('a loop is over its own counter', start)
      const test = this.list[this.i++].text
      const to = whole()
      this.need(';')
      if (this.word() !== symbol.name) this.fail('a loop is over its own counter', start)
      const step = this.list[this.i++].text
      this.need(')')
      const up = step === '++' && (test === '<' || test === '<=')
      const down = step === '--' && (test === '>' || test === '>=')
      if (!up && !down) this.fail('a loop counts up or down by one', start)
      symbol.low = up ? from : test === '>' ? to + 1 : to
      symbol.high = up ? (test === '<' ? to : to + 1) : from + 1
      return { is: 'for', symbol, down, body: this.body() }
    })
  }

  // ---- what is worked out

  expression() { const e = this.assignment(); if (this.is(',')) this.fail('two expressions in one'); return e }

  assignment() {
    const left = this.choice()
    const mark = this.next.text
    if (!['=', '+=', '-=', '*=', '/='].includes(mark)) return left
    this.i += 1
    const right = this.assignment()
    this.write(left)
    return { is: 'set', mark, left, right, ty: left.ty }
  }

  /** Note that a variable is written to. */
  write(e) {
    let at = e
    while (at.is === 'part' || at.is === 'place') at = at.of
    if (at.is !== 'name' || at.symbol.kind === 'const' || at.symbol.kind === 'counter') this.fail('this cannot be set')
    at.symbol.writes += 1
  }

  choice() {
    const test = this.binary(0)
    if (!this.take('?')) return test
    const yes = this.assignment()
    this.need(':')
    const no = this.assignment()
    if (yes.ty !== no.ty) this.fail(`a choice between ${yes.ty} and ${no.ty}`)
    return { is: 'choice', test, yes, no, ty: yes.ty }
  }

  binary(level) {
    const LEVELS = [['||'], ['^^'], ['&&'], ['==', '!='], ['<', '>', '<=', '>='], ['+', '-'], ['*', '/']]
    if (level === LEVELS.length) return this.unary()
    let left = this.binary(level + 1)
    while (LEVELS[level].includes(this.next.text) && this.next.kind === 'mark') {
      const token = this.next
      this.i += 1
      const right = this.binary(level + 1)
      left = { is: 'two', mark: token.text, left, right, ty: this.typeOfTwo(token, left.ty, right.ty) }
    }
    return left
  }

  typeOfTwo(token, a, b) {
    const mark = token.text
    if (['||', '&&', '^^'].includes(mark)) return 'bool'
    if (['==', '!=', '<', '>', '<=', '>='].includes(mark)) { if (a !== b) this.fail(`${a} ${mark} ${b}`, token); return 'bool' }
    if (a.startsWith('mat') || b.startsWith('mat')) {
      if (mark !== '*') this.fail(`${a} ${mark} ${b}`, token)
      if (a === b) return a
      const n = (a.startsWith('mat') ? a : b)[3]
      if (a === `mat${n}` && b === `vec${n}`) return b
      if (b === `mat${n}` && a === `vec${n}`) return a
      this.fail(`${a} * ${b}`, token)
    }
    if (a === b) return a
    if (a === 'float' && SIZE[b]) return b
    if (b === 'float' && SIZE[a]) return a
    return this.fail(`${a} ${mark} ${b}`, token)
  }

  unary() {
    if (this.take('-')) { const of = this.unary(); return { is: 'one', mark: '-', of, ty: of.ty } }
    if (this.take('+')) return this.unary()
    if (this.take('!')) return { is: 'one', mark: '!', of: this.unary(), ty: 'bool' }
    return this.after(this.first())
  }

  after(e) {
    if (e.is === 'name' && e.symbol.length) {
      this.need('[')
      const index = this.expression()
      this.need(']')
      if (index.ty !== 'int') this.fail('a place in a list is a whole number')
      e = { is: 'place', of: e, args: [index], ty: e.ty }
    }
    while (this.take('.')) {
      const parts = this.word()
      const at = [...parts].map((c) => { const n = Math.max('xyzw'.indexOf(c), 'rgba'.indexOf(c), 'stpq'.indexOf(c)); return n })
      if (at.some((n) => n < 0 || n >= SIZE[e.ty]) || !(SIZE[e.ty] > 1)) this.fail(`${e.ty} has no .${parts}`)
      e = { is: 'part', of: e, at, ty: VEC[at.length] }
    }
    if (this.is('++') || this.is('--')) this.fail('counting outside a loop')
    if (this.is('[')) this.fail('a place in what is no list')
    return e
  }

  first() {
    const token = this.next
    this.i += 1
    if (token.kind === 'float') return { is: 'number', text: token.text, ty: 'float' }
    if (token.kind === 'int') return { is: 'number', text: token.text, ty: 'int' }
    if (token.text === '(') { const e = this.expression(); this.need(')'); return e }
    if (token.kind !== 'name') this.fail(`${token.text || 'the end'} where a value was expected`, token)
    if (token.text === 'true' || token.text === 'false') return { is: 'number', text: token.text, ty: 'bool' }
    if (this.is('(')) return this.call(token)
    const symbol = this.find(token.text)
    if (symbol) return { is: 'name', symbol, ty: symbol.ty }
    if (UNIFORMS[token.text]) return { is: 'told', name: token.text, ty: UNIFORMS[token.text] }
    if (CONSTANTS[token.text]) return { is: 'fixed', name: token.text, ty: 'float' }
    return this.fail(`${token.text} is not known`, token)
  }

  call(token) {
    const name = token.text
    this.need('(')
    if (name === 'texture2D') {
      if (this.word() !== 'u_photo') this.fail('a picture reads no texture but its photograph itself', token)
      this.need(',')
      const args = [this.assignment()]
      if (this.take(',')) args.push(this.assignment())
      this.need(')')
      return { is: 'photo', args, ty: 'vec4' }
    }
    const args = []
    while (!this.is(')')) { args.push(this.assignment()); if (!this.take(',')) break }
    this.need(')')
    if (TYPES.has(name)) return { is: 'make', args, ty: name }
    const picture = this.functions.get(name)
    if (picture) {
      if (args.length !== picture.params.length) this.fail(`${name} takes ${picture.params.length}`, token)
      picture.params.forEach((param, i) => {
        if (param.ty !== args[i].ty) this.fail(`${name}: ${param.name} is ${param.ty} and is given ${args[i].ty}`, token)
        if (param.way !== 'in') this.write(args[i])
      })
      return { is: 'call', of: picture, args, ty: picture.ty }
    }
    if (SHARED[name]) {
      const [takes, gives] = SHARED[name]
      if (takes.length !== args.length || takes.some((ty, i) => ty !== args[i].ty)) this.fail(`${name}(${args.map((a) => a.ty)})`, token)
      return { is: 'shared', name, args, ty: gives }
    }
    if (BUILT_IN[name]) return { is: 'built', name, args, ty: BUILT_IN[name][0](args) }
    return this.fail(`${name}() is not known`, token)
  }
}

// --- levels ---------------------------------------------------------------------

// What a value goes by, in two bits: its row, its column, both, or neither.
const STILL = 0
const EVEN = 1
const COLUMN = 2
const WIDE = 3
/** Whether the four points of a vector may each have their own. */
const wide = (level) => (level & COLUMN) !== 0
/** How many numbers a value is made of. */
const PARTS = { ...SIZE, int: 1, bool: 1, mat2: 4, mat3: 9, void: 0 }
const most = (levels) => levels.reduce((all, level) => all | level, STILL)
/** What is still and costs this much is worked out once a frame. */
const WORTH = 4
/** A side of a choice that costs this much is passed over where none of the
 *  four points takes it, and so is what an if does. */
const DEAR = 14

/** Goes over the expressions in one, itself last. */
function within(e, see) {
  for (const part of [e.left, e.right, e.test, e.yes, e.no, e.is === 'call' ? null : e.of, ...(e.args || [])]) if (part) within(part, see)
  see(e)
}

/** The variable an expression that can be set is, or is part of. */
function target(e) { let at = e; while (at.is === 'part' || at.is === 'place') at = at.of; return at.symbol }

/** Every whole expression in a statement and those within it. */
function eachExpression(s, see) {
  if (s.is === 'block') for (const one of s.list) eachExpression(one, see)
  else if (s.is === 'let') { if (s.init) see(s.init) }
  else if (s.is === 'do' || s.is === 'return') { if (s.value) see(s.value) }
  else if (s.is === 'if') { see(s.test); eachExpression(s.then, see); if (s.other) eachExpression(s.other, see) }
  else if (s.is === 'for') eachExpression(s.body, see)
}

function eachStatement(s, see) {
  see(s)
  if (s.is === 'block') for (const one of s.list) eachStatement(one, see)
  else if (s.is === 'if') { eachStatement(s.then, see); if (s.other) eachStatement(s.other, see) }
  else if (s.is === 'for') eachStatement(s.body, see)
}

/** About what an expression costs, next to a sum. */
function price(e) {
  let sum = 0
  within(e, (at) => {
    if (at.is === 'built') sum += BUILT_IN[at.name][1] * (['length', 'distance', 'dot', 'cross', 'normalize', 'reflect'].includes(at.name) ? 1 : PARTS[at.ty])
    else if (at.is === 'shared') sum += SHARED[at.name][2]
    else if (at.is === 'call') sum += priceOf(at.of)
    else if (at.is === 'photo') sum += 40
    else if (at.is === 'two' || at.is === 'choice' || at.is === 'set') sum += PARTS[at.ty]
  })
  return sum
}
function priceOf(f) { if (f.price === undefined) { f.price = 0; f.price = priceOfStatement(f.body) } return f.price }
function priceOfStatement(s) {
  if (s.is === 'for') return (s.symbol.high - s.symbol.low) * priceOfStatement(s.body)
  if (s.is === 'block') return s.list.reduce((sum, one) => sum + priceOfStatement(one), 0)
  if (s.is === 'if') return price(s.test) + priceOfStatement(s.then) + (s.other ? priceOfStatement(s.other) : 0)
  const e = s.is === 'let' ? s.init : s.value
  return e ? price(e) : 0
}

/** The picture's own variables a function reads, or sets (true), itself or
 *  through those it calls. */
function touched(f) {
  if (f.touches) return f.touches
  const out = f.touches = new Map()
  eachExpression(f.body, (e) => within(e, (at) => {
    if (at.is === 'name' && at.symbol.kind === 'global') out.set(at.symbol, out.get(at.symbol) || false)
    if (at.is === 'set' && target(at.left).kind === 'global') out.set(target(at.left), true)
    if (at.is === 'call') {
      for (const [symbol, set] of touched(at.of)) out.set(symbol, set || out.get(symbol) || false)
      at.of.params.forEach((p, i) => { if (p.way !== 'in' && target(at.args[i]).kind === 'global') out.set(target(at.args[i]), true) })
    }
  }))
  return out
}
/** Whether a function changes something besides what it gives back. */
const reaches = (f) => f.params.some((p) => p.way !== 'in') || [...touched(f).values()].some(Boolean)

/** A function as it is called from one place or several alike: with what it
 *  is given there still, even, or wide. Its variables are its own copies. */
class Version {
  constructor(maker, f, given, once, name) {
    this.maker = maker
    this.f = f
    this.once = once
    this.name = name
    this.ty = f.ty
    const map = new Map()
    const mine = (symbol) => {
      if (symbol.kind === 'global' || symbol.kind === 'const') return symbol
      if (!map.has(symbol)) map.set(symbol, { ...symbol, levels: Array(PARTS[symbol.ty]).fill(STILL) })
      return map.get(symbol)
    }
    const copy = (node) => {
      if (Array.isArray(node)) return node.map(copy)
      if (!node || typeof node !== 'object') return node
      const out = {}
      for (const [key, value] of Object.entries(node)) out[key] = key === 'symbol' ? mine(value) : key === 'of' && node.is === 'call' ? value : copy(value)
      return out
    }
    this.params = f.params.map(mine)
    this.body = copy(f.body)
    this.params.forEach((p, i) => {
      if (given[i].told) p.told = given[i].told
      else p.levels = given[i].levels.map((level) => level | EVEN)
    })
    // What it gives is wide if anything it goes by is.
    this.wide = !once && (given.some((g) => g.levels && wide(most(g.levels))) || [...touched(f).keys()].some((symbol) => wide(most(symbol.levels))))
    do { this.again = false; this.settle(this.body, []) } while (this.again)
    this.costs()
    this.numbers(given)
    this.names()
  }

  // ---- which level everything is

  raise(symbol, levels) {
    // One of the picture's own variables is wide in all its parts or in none,
    // and one that is partly still is not taken apart.
    const all = most([...levels, ...symbol.levels])
    const least = all === STILL ? STILL : symbol.kind === 'global' ? WIDE : all === COLUMN ? COLUMN : EVEN
    symbol.levels.forEach((was, i) => {
      const level = was | levels[i] | least
      if (level !== was) { symbol.levels[i] = level; this.again = true }
    })
  }

  /** The level of each part of an expression. */
  levels(e) {
    const spread = (levels, n) => (levels.length === n ? levels : Array(n).fill(levels[0]))
    const n = PARTS[e.ty]
    const all = (level) => Array(n).fill(level)
    switch (e.is) {
      case 'number': case 'fixed': case 'told': return all(STILL)
      case 'name':
        if (e.symbol.told) return this.levels(e.symbol.told)
        if (e.symbol.kind === 'const') return all(STILL)
        if (e.symbol.kind === 'counter') return [STILL]
        return e.symbol.levels
      case 'part': { const of = this.levels(e.of); return e.at.map((i) => of[i]) }
      case 'place': return this.levels(e.of).map((level) => level | most(this.levels(e.args[0])))
      case 'one': case 'angle': return e.is === 'angle' ? all(most(this.levels(e.of))) : this.levels(e.of)
      case 'two': {
        const [a, b] = [this.levels(e.left), this.levels(e.right)]
        if (e.left.ty.startsWith('mat') || e.right.ty.startsWith('mat')) return all(most(a) | most(b))
        if (n === 1) return [most(a) | most(b)]
        const [x, y] = [spread(a, n), spread(b, n)]
        return x.map((level, i) => level | y[i])
      }
      case 'choice': {
        const test = most(this.levels(e.test))
        const [a, b] = [this.levels(e.yes), this.levels(e.no)]
        return a.map((level, i) => test | level | b[i])
      }
      case 'make': {
        if (n === 1) return [most(this.levels(e.args[0]))]
        if (e.args.length === 1 && PARTS[e.args[0].ty] === 1) return all(this.levels(e.args[0])[0])
        return e.args.flatMap((a) => this.levels(a)).slice(0, n)
      }
      case 'built': {
        const args = e.args.map((a) => this.levels(a))
        if (['length', 'distance', 'dot', 'cross', 'normalize', 'reflect'].includes(e.name)) return all(most(args.flat()))
        return all(0).map((_, i) => most(args.map((levels) => spread(levels, n)[i])))
      }
      case 'shared': case 'photo': return all(most(e.args.flatMap((a) => this.levels(a))))
      case 'call': {
        const level = most(e.args.flatMap((a) => this.levels(a)))
        if (reaches(e.of)) return all(WIDE)
        return all(level | most([...touched(e.of).keys()].map((symbol) => most(symbol.levels))))
      }
      default: throw new Error(`${e.is} has no level`)
    }
  }
  still(e) { return most(this.levels(e)) === STILL }

  /** `under`: the levels of what decides whether a statement is come to,
   *  from the start of the function in. */
  settle(s, under) {
    const from = (symbol) => most(under.slice(symbol.depth ?? 0))
    switch (s.is) {
      case 'block': s.list.forEach((one) => this.settle(one, under)); return
      case 'let':
        s.symbol.depth = under.length
        if (s.init) { this.sets(s.init, from); this.raise(s.symbol, this.levels(s.init)) }
        return
      case 'do': case 'return': if (s.value) this.sets(s.value, from); return
      case 'if': {
        this.sets(s.test, from)
        const inside = [...under, most(this.levels(s.test))]
        this.settle(s.then, inside)
        if (s.other) this.settle(s.other, inside)
        return
      }
      case 'for':
        s.symbol.depth = under.length
        // A loop that some points leave early leaves what it changes outside
        // itself to go by the point.
        this.settle(s.body, [...under, this.leaves(s.body, STILL)])
        return
      default:
    }
  }

  /** The level of what decides whether a loop is gone on or out of early. */
  leaves(s, level) {
    switch (s.is) {
      case 'block': return most(s.list.map((one) => this.leaves(one, level)))
      case 'if': { const inside = level | most(this.levels(s.test)); return this.leaves(s.then, inside) | (s.other ? this.leaves(s.other, inside) : STILL) }
      case 'break': case 'continue': return level
      default: return STILL
    }
  }

  sets(e, from) {
    within(e, (at) => {
      if (at.is === 'set') {
        const symbol = target(at.left)
        const level = from(symbol)
        const right = this.levels(at.right)
        const parts = at.left.is === 'part' && at.left.of.is !== 'part' ? at.left.at : [...Array(symbol.levels.length).keys()]
        const to = symbol.levels.slice()
        parts.forEach((part, i) => { to[part] |= level | (right.length === 1 ? right[0] : right[i] ?? most(right)) | (at.left.is === 'place' ? most(this.levels(at.left.args[0])) : STILL) })
        this.raise(symbol, to)
      } else if (at.is === 'call') {
        at.of.params.forEach((p, i) => { if (p.way !== 'in') { const symbol = target(at.args[i]); this.raise(symbol, symbol.levels.map(() => WIDE)) } })
      }
    })
  }

  // ---- which are whole numbers

  /** Which parts of each variable are never anything but whole numbers.
   *  They are taken to be until something else is put in one. */
  numbers(given) {
    const puts = []
    const put = (symbol, e, mark = '=', at = null) => { symbol.whole ||= Array(PARTS[symbol.ty]).fill(true); puts.push({ symbol, e, mark, at }) }
    this.params.forEach((p, i) => { p.whole = given[i].whole ? given[i].whole.slice() : Array(PARTS[p.ty]).fill(false) })
    eachStatement(this.body, (s) => { if (s.is === 'let') { s.symbol.whole ||= Array(PARTS[s.symbol.ty]).fill(true); if (s.init) put(s.symbol, s.init) } })
    eachExpression(this.body, (e) => within(e, (at) => {
      if (at.is === 'set') put(target(at.left), at.right, at.mark, at.left)
      if (at.is === 'call') at.of.params.forEach((p, i) => { if (p.way !== 'in') { const symbol = target(at.args[i]); symbol.whole = Array(PARTS[symbol.ty]).fill(false) } })
    }))
    let again = true
    while (again) {
      again = false
      for (const { symbol, e, mark, at } of puts) {
        const whole = mark === '/=' ? [false] : this.wholes(e)
        const parts = at?.is === 'part' && at.of.is === 'name' ? at.at : symbol.whole.map((_, i) => i)
        parts.forEach((part, i) => {
          if (symbol.whole[part] && !(whole.length === 1 ? whole[0] : whole.length === parts.length ? whole[i] : whole.every(Boolean))) { symbol.whole[part] = false; again = true }
        })
      }
    }
  }
  wholes(e) {
    const n = PARTS[e.ty]
    const all = (yes) => Array(n).fill(yes)
    if (e.ty === 'int' || e.ty === 'bool') return all(true)
    const args = () => (e.args || []).map((a) => { const parts = this.wholes(a); return parts.length === n ? parts : all(parts.every(Boolean)) })
    switch (e.is) {
      case 'number': return [Number.isInteger(Number.parseFloat(e.text))]
      case 'name':
        if (e.symbol.told) return this.wholes(e.symbol.told)
        if (e.symbol.kind === 'const') return this.wholes(e.symbol.init)
        return e.symbol.kind === 'global' ? all(false) : e.symbol.whole || all(false)
      case 'part': { const of = this.wholes(e.of); return e.at.map((i) => of[i]) }
      case 'one': return this.wholes(e.of)
      case 'two': {
        if (!['+', '-', '*'].includes(e.mark) || e.left.ty.startsWith('mat') || e.right.ty.startsWith('mat')) return all(false)
        const [a, b] = [this.wholes(e.left), this.wholes(e.right)]
        return all(0).map((_, i) => a[a.length === 1 ? 0 : i] && b[b.length === 1 ? 0 : i])
      }
      case 'choice': { const [a, b] = [this.wholes(e.yes), this.wholes(e.no)]; return a.map((yes, i) => yes && b[i]) }
      case 'make': return e.args.length === 1 && PARTS[e.args[0].ty] === 1 ? all(this.wholes(e.args[0])[0]) : e.args.flatMap((a) => this.wholes(a)).slice(0, n)
      case 'built':
        if (['floor', 'ceil', 'sign', 'step'].includes(e.name)) return all(true)
        return ['abs', 'min', 'max', 'clamp', 'mod'].includes(e.name) ? all(0).map((_, i) => args().every((parts) => parts[i])) : all(false)
      default: return all(false)
    }
  }

  // ---- what is worth keeping

  /** Where each variable's value comes from, for what it costs to make. */
  costs() {
    const from = (symbol, e) => { (symbol.from ||= []).push(e) }
    const go = (s) => {
      if (s.is === 'let' && s.init) from(s.symbol, s.init)
      if (s.is === 'block') s.list.forEach(go)
      if (s.is === 'if') { go(s.then); if (s.other) go(s.other) }
      if (s.is === 'for') go(s.body)
    }
    go(this.body)
    eachExpression(this.body, (e) => within(e, (at) => { if (at.is === 'set') from(target(at.left), at.right) }))
  }

  /** What a still expression costs with all it is made from. */
  cost(e, seen = new Set()) {
    let sum = price(e)
    within(e, (at) => {
      if (at.is !== 'name' || seen.has(at.symbol) || at.symbol.kind === 'global') return
      seen.add(at.symbol)
      for (const made of at.symbol.from || []) sum += this.cost(made, seen)
    })
    return sum
  }
  /** Whether what a variable holds is only ever read as something kept. */
  gone(symbol) {
    if (this.once || symbol.kind === 'counter' || symbol.told || most(symbol.levels) !== STILL) return false
    return symbol.gone ??= this.cost({ is: 'name', symbol, ty: symbol.ty }) >= WORTH
  }

  /** A name for each variable that is no other's in its function. */
  names() {
    const taken = new Set(RESERVED)
    const give = (symbol) => {
      const name = symbol.name.replace(/_$/, '')
      let n = 1
      while (taken.has(n === 1 ? name : `${name}_${n}`)) n += 1
      symbol.c = n === 1 ? name : `${name}_${n}`
      taken.add(symbol.c)
    }
    this.params.forEach(give)
    const go = (s) => {
      if (s.is === 'let' || s.is === 'for') give(s.symbol)
      if (s.is === 'block') s.list.forEach(go)
      if (s.is === 'if') { go(s.then); if (s.other) go(s.other) }
      if (s.is === 'for') go(s.body)
    }
    go(this.body)
  }
}

const RESERVED = 'auto break case char const continue default do double else enum extern float for goto if inline int long register restrict return short signed sizeof static struct switch typedef union unsigned void volatile while asm typeof stage frame own live here out go stay rgba w4f w4i main near far TAU'.split(' ')

// --- writing --------------------------------------------------------------------

const FIELD = 'xyzw'
/** What the parts of a variable are called. */
const partName = (name, ty, i) => (PARTS[ty] === 1 ? name : `${name}_${ty.startsWith('mat') ? i : FIELD[i]}`)
/** The structure a value of more than one part is given back in. */
const structure = (ty, four) => (PARTS[ty] === 1 ? (ty === 'float' ? (four ? 'w4f' : 'float') : ty === 'bool' ? (four ? 'w4i' : 'int') : 'int') : `${four ? 'w4' : 's'}v${PARTS[ty]}`)
/** (A whole number for each point is kept as the plain number it is.) */
const cType = (ty, level) => (ty === 'int' && !wide(level) ? 'int' : ty === 'bool' ? (wide(level) ? 'w4i' : 'int') : wide(level) ? 'w4f' : 'float')

/** Writes what a function does, a line at a time. A value is its parts, each
 *  the name of a variable or a number, and whether it is wide. */
class Body {
  constructor(maker, version, slice = false) {
    this.maker = maker
    this.version = version
    this.slice = slice
    this.lines = []
    this.depth = 1
    this.loops = []
    // The points still being worked for, one within another. No entry: all.
    this.masks = []
    // For each loop it is in, where its own entry is, and how many there
    // are outside of everything in it.
    this.turns = []
  }

  put(text) { this.lines.push(`${'  '.repeat(this.depth)}${text}`) }
  inside(write) { this.depth += 1; write(); this.depth -= 1 }

  /** A value under a name, so that it is worked out once. */
  name(text, four, ty = 'float') {
    if (/^-?[\w.]+f?$/.test(text) || /^\w+->\w+(\[\w+\])*$/.test(text) || /^\w+\.\w+$/.test(text)) return { c: text, wide: four }
    const c = `t${this.maker.count++}`
    this.put(`const ${cType(ty, four ? WIDE : EVEN)} ${c} = ${text};`)
    return { c, wide: four }
  }
  /** What an expression that can be set is, part by part, to be written to. */
  place(e) {
    if (e.is === 'part') { const of = this.place(e.of); return e.at.map((i) => of[i]) }
    if (e.is === 'place') {
      const [at] = this.value(e.args[0])
      return e.of.symbol.levels.map((level, i) => ({ c: `${partName(e.of.symbol.c, e.ty, i)}[${at.c}]`, wide: wide(level) }))
    }
    return this.variable(e.symbol)
  }

  /** Four of a number, where only four will do. */
  four(part, ty = 'float') {
    if (part.wide) return part.c
    if (ty === 'bool') return `w4_yes(${part.c})`
    const c = this.by(part, true)
    return c === part.c ? `w4(${c})` : c
  }
  /** A number beside four, as it is quickest to have it: a constant and one
   *  from memory are read as four (lanes.h). */
  by(part, four) {
    if (part.wide || !four) return part.c
    if (/^-?[\d.]+(e-?\d+)?f$/.test(part.c)) return handy(part.c) ? part.c : `W4_CONST(${part.c})`
    return /^(frame|stage)->/.test(part.c) ? `w4_read(&${part.c})` : part.c
  }
  /** A whole number beside one for each point. */
  beside(part, other) { return !part.wide && other.wide ? { c: `(float)${part.c}`, wide: false } : part }

  // ---- values

  value(e) {
    if (!this.slice && !this.version.once && !['number', 'fixed'].includes(e.is) && e.ty !== 'void' && this.version.still(e) && this.version.cost(e) >= WORTH) return this.keep(e)
    switch (e.is) {
      case 'number': return [{ c: e.ty === 'float' ? literal(e.text) : e.ty === 'bool' ? (e.text === 'true' ? '1' : '0') : e.text, wide: false }]
      case 'fixed': return [{ c: CONSTANTS[e.name], wide: false }]
      case 'told': { const at = `stage->${e.name.slice(2)}`; return PARTS[e.ty] === 1 ? [{ c: at, wide: false }] : [...Array(PARTS[e.ty]).keys()].map((i) => ({ c: `${at}[${i}]`, wide: false })) }
      case 'name': return this.variable(e.symbol)
      case 'part': { const of = this.value(e.of); return e.at.map((i) => of[i]) }
      case 'place': {
        const [at] = this.value(e.args[0])
        return e.of.symbol.levels.map((level, i) => this.name(`${partName(e.of.symbol.c, e.ty, i)}[${at.c}]`, wide(level)))
      }
      case 'one': return this.value(e.of).map((part) => this.name(e.mark === '-' ? (part.c.startsWith('-') ? part.c.slice(1) : `-${part.c}`) : part.wide ? `~${part.c}` : `!${part.c}`, part.wide, e.ty))
      case 'two': return this.two(e)
      case 'choice': return this.choice(e)
      case 'make': return this.make(e)
      case 'built': return this.built(e)
      case 'shared': return this.shared(e)
      case 'angle': { const [a] = this.value(e.of); return [this.name(`${a.wide ? 'w4' : 's'}_cos(${a.c})`, a.wide), this.name(`${a.wide ? 'w4' : 's'}_sin(${a.c})`, a.wide)] }
      case 'photo': return this.given(e.args.length > 1 ? 'photo_soft' : 'photo', ['stage'], e.args.flatMap((a) => this.value(a)), 'vec4')
      case 'call': return this.call(e)
      default: throw new Error(`${e.is} is no value`)
    }
  }

  variable(symbol) {
    if (symbol.told) return this.value(symbol.told)
    if (symbol.kind === 'const') return this.value(symbol.init)
    if (symbol.kind === 'counter') return [{ c: symbol.c, wide: false }]
    if (symbol.kind === 'global') {
      const from = most(symbol.levels) === STILL ? 'frame' : 'own'
      return symbol.levels.map((level, i) => ({ c: `${from}->${partName(symbol.c, symbol.ty, i)}`, wide: wide(level) }))
    }
    return symbol.levels.map((level, i) => ({ c: symbol.pointer ? `(*${partName(symbol.c, symbol.ty, i)})` : partName(symbol.c, symbol.ty, i), wide: wide(level) }))
  }

  two(e) {
    const { mark } = e
    const [a, b] = [this.value(e.left), this.value(e.right)]
    if (e.left.ty.startsWith('mat') || e.right.ty.startsWith('mat')) return this.matrices(e, a, b)
    if (['&&', '||', '^^'].includes(mark)) {
      const [x, y] = [a[0], b[0]]
      if (!x.wide && !y.wide) return [this.name(`(${x.c} ${mark === '^^' ? '!=' : mark} ${y.c})`, false, 'bool')]
      return [this.name(`${this.four(x, 'bool')} ${{ '&&': '&', '||': '|', '^^': '^' }[mark]} ${this.four(y, 'bool')}`, true, 'bool')]
    }
    if (['==', '!=', '<', '>', '<=', '>='].includes(mark)) {
      if (PARTS[e.left.ty] > 1) throw new Error('vectors compared')
      const [x, y] = [a[0], b[0]]
      if (e.left.ty === 'int' && (x.wide || y.wide)) return [this.name(`(${this.beside(x, y).c} ${mark} ${this.beside(y, x).c})`, true, 'bool')]
      if (e.left.ty === 'bool' && (x.wide || y.wide)) return [this.name(`${mark === '==' ? '~' : ''}(${this.four(x, 'bool')} ^ ${this.four(y, 'bool')})`, true, 'bool')]
      return [this.name(`(${this.by(x, y.wide)} ${mark} ${this.by(y, x.wide)})`, x.wide || y.wide, 'bool')]
    }
    const n = PARTS[e.ty]
    return [...Array(n).keys()].map((i) => {
      const [x, y] = [a[a.length === 1 ? 0 : i], b[b.length === 1 ? 0 : i]]
      return this.sum(mark, x, y, e.ty)
    })
  }

  /** Two numbers added, taken away, multiplied, or divided. */
  sum(mark, x, y, ty = 'float') {
    if (ty === 'int') {
      if (!x.wide && !y.wide) return this.name(`(${x.c} ${mark} ${y.c})`, false, 'int')
      if (mark === '/') throw new Error(`${this.maker.id}: whole numbers divided, one for each point`)
      return this.name(`${this.beside(x, y).c} ${mark} ${this.beside(y, x).c}`, true)
    }
    const four = x.wide || y.wide
    // Over two to a power is times two to less than nothing of it, which is exact.
    if (mark === '/' && y.wide && this.powers?.has(y.c)) return this.sum('*', x, this.given('exp2', [], [this.name(`-${this.powers.get(y.c)}`, true)], 'float')[0])
    if (mark === '/' && four) return this.name(y.wide ? `${this.by(x, true)} * w4_over(${y.c})` : /^[\d.]+f$/.test(y.c) ? `${x.c} * W4_CONST(1.0f / ${y.c})` : `${x.c} * (1.0f / ${y.c})`, true)
    return this.name(`${this.by(x, y.wide)} ${mark} ${this.by(y, x.wide)}`, four)
  }

  matrices(e, a, b) {
    const n = Number((e.left.ty.startsWith('mat') ? e.left.ty : e.right.ty)[3])
    const four = [...a, ...b].some((p) => p.wide)
    const sums = (pick) => this.name([...Array(n).keys()].map(pick).map(([x, y]) => `${this.by(x, y.wide)} * ${this.by(y, x.wide)}`).join(' + '), four)
    // By columns: part i of column j is j n + i.
    if (e.left.ty === e.right.ty) return [...Array(n * n).keys()].map((at) => sums((k) => [a[k * n + (at % n)], b[Math.floor(at / n) * n + k]]))
    if (e.left.ty.startsWith('mat')) return [...Array(n).keys()].map((i) => sums((k) => [a[k * n + i], b[k]]))
    return [...Array(n).keys()].map((j) => sums((k) => [a[k], b[j * n + k]]))
  }

  choice(e) {
    const [test] = this.value(e.test)
    const levels = this.version.levels(e)
    const dear = [e.yes, e.no].map((side) => price(side) >= DEAR)
    // A side worth passing over is worked out only where some point takes it.
    const side = (from, at) => {
      if (!dear[at]) return this.value(from)
      const names = levels.map((level) => { const c = `t${this.maker.count++}`; this.put(`${cType(e.ty, level)} ${c}${wide(level) ? ` = ${e.ty === 'bool' ? 'w4_no' : 'w4(0.0f)'}` : ' = 0'};`); return { c, wide: wide(level) } })
      this.put(`if (${test.wide ? `w4_some(${this.lit(at ? `~${test.c}` : test.c)})` : at ? `!${test.c}` : test.c}) {`)
      this.inside(() => this.value(from).forEach((part, i) => this.put(`${names[i].c} = ${names[i].wide ? this.four(part, e.ty) : part.c};`)))
      this.put('}')
      return names
    }
    const [yes, no] = [side(e.yes, 0), side(e.no, 1)]
    return levels.map((level, i) => {
      if (!wide(level)) return this.name(`(${test.c} ? ${yes[i].c} : ${no[i].c})`, false, e.ty)
      if (!test.wide) return this.name(`(${test.c} ? ${this.four(yes[i], e.ty)} : ${this.four(no[i], e.ty)})`, true, e.ty)
      return this.name(`${e.ty === 'bool' ? 'w4_pick_yes' : 'w4_pick'}(${test.c}, ${this.four(yes[i], e.ty)}, ${this.four(no[i], e.ty)})`, true, e.ty)
    })
  }

  make(e) {
    const { args, ty } = e
    const float = (a) => {
      const parts = this.value(a)
      if (a.ty === 'int') return parts.map((p) => (p.wide ? p : /^-?\d+$/.test(p.c) ? { c: `${p.c}.0f`, wide: false } : this.name(`(float)${p.c}`, false)))
      if (a.ty === 'bool') return parts.map((p) => this.name(p.wide ? `w4_one(${p.c})` : `(${p.c} ? 1.0f : 0.0f)`, p.wide))
      return parts
    }
    if (ty === 'int') {
      const [part] = this.value(args[0])
      if (args[0].ty === 'int') return [part]
      if (part.wide) return [this.name(`w4_number(w4_whole(${part.c}))`, true)]
      return [this.name(`(int)${part.c}`, false, 'int')]
    }
    const n = PARTS[ty]
    const parts = args.flatMap(float)
    if (parts.length === 1 && n > 1) return Array(n).fill(parts[0])
    if (parts.length < n) throw new Error(`${this.maker.id}: too few parts for ${ty}`)
    return parts.slice(0, n)
  }

  /** A function of lanes.h, by its name less w4_ or s_, given parts. */
  given(name, before, parts, ty) {
    const four = parts.some((p) => p.wide)
    const text = `${four ? 'w4' : 's'}_${name}(${[...before, ...parts.map((p) => (four ? this.four(p) : p.c))].join(', ')})`
    if (PARTS[ty] === 1) return [this.name(text, four, ty)]
    const c = `t${this.maker.count++}`
    this.put(`const ${structure(ty, four)} ${c} = ${text};`)
    return [...Array(PARTS[ty]).keys()].map((i) => ({ c: `${c}.${FIELD[i]}`, wide: four }))
  }

  built(e) {
    const { name, args } = e
    const n = PARTS[e.ty]
    const values = args.map((a) => this.value(a))
    const by = (i) => values.map((parts) => (parts.length === 1 ? parts[0] : parts[i]))
    const f = (what, ...parts) => this.given(what, [], parts, 'float')[0]
    const times = (x, y) => this.sum('*', x, y)
    const dot = (a, b) => { const four = [...a, ...b].some((p) => p.wide); return this.name(a.map((p, i) => `${this.by(p, b[i].wide)} * ${this.by(b[i], p.wide)}`).join(' + '), four) }
    switch (name) {
      case 'dot': return [dot(values[0], values[1])]
      case 'length': return [f('sqrt', dot(values[0], values[0]))]
      case 'distance': { const d = values[0].map((p, i) => this.sum('-', p, values[1][i])); return [f('sqrt', dot(d, d))] }
      case 'normalize': { const k = f('inversesqrt', dot(values[0], values[0])); return values[0].map((p) => times(p, k)) }
      case 'reflect': { const k = this.name(`2.0f * ${dot(values[1], values[0]).c}`, this.version.levels(e).some(wide)); return values[0].map((p, i) => this.sum('-', p, times(k, values[1][i]))) }
      case 'cross': { const [a, b] = values; return [[1, 2], [2, 0], [0, 1]].map(([i, j]) => this.sum('-', times(a[i], b[j]), times(a[j], b[i]))) }
      default:
    }
    const power = name === 'pow' ? (args[1].is === 'number' ? args[1] : args[1].is === 'make' && args[1].args.length === 1 && args[1].args[0].is === 'number' ? args[1].args[0] : null) : null
    return [...Array(n).keys()].map((i) => {
      const parts = by(i)
      const [x, y, z] = parts
      switch (name) {
        case 'mix': return this.sum('+', x, times(this.sum('-', y, x), z))
        case 'radians': return this.name(`${x.c} * (TAU / 360.0f)`, x.wide)
        case 'degrees': return this.name(`${x.c} * (360.0f / TAU)`, x.wide)
        case 'fract': return this.sum('-', x, f('floor', x))
        case 'exp2': {
          const two = f('exp2', x)
          if (x.wide) (this.powers ??= new Map()).set(two.c, x.c)
          return two
        }
        case 'mod': {
          // What divides is mostly the same for all, and its inverse is then exact.
          if (!x.wide || y.wide) return f('mod', x, y)
          const inverse = /^[\d.]+f$/.test(y.c) ? `1.0f / ${y.c}` : this.name(`1.0f / ${y.c}`, false).c
          return this.name(`w4_mod_by(${x.c}, w4(${y.c}), w4(${inverse}))`, true)
        }
        case 'atan': return f(args.length === 2 ? 'atan2' : 'atan', ...parts)
        case 'smoothstep': {
          // Mostly the edges are the same for all: then so is what divides.
          if (!z.wide || x.wide || y.wide) return f('smoothstep', ...parts)
          const fixed = [x, y].every((part) => /^-?[\d.]+f$/.test(part.c))
          const k = fixed ? { c: `W4_CONST(1.0f / (${y.c} - ${x.c}))` } : this.name(`1.0f / (${y.c} - ${x.c})`, false)
          const t = this.name(`w4_part((${z.c} - ${this.by(x, true)}) * ${k.c})`, true)
          return this.name(`${t.c} * ${t.c} * (3.0f - 2.0f * ${t.c})`, true)
        }
        case 'clamp': return x.wide && !y.wide && !z.wide && Number.parseFloat(y.c) === 0 && Number.parseFloat(z.c) === 1 ? this.name(`w4_part(${x.c})`, true) : f('min', f('max', x, y), z)
        case 'pow': {
          const whole = power && Number(power.text)
          if (whole === 2) return times(x, x)
          if (whole === 3) return times(times(x, x), x)
          if (whole === 4) { const s = times(x, x); return times(s, s) }
          if (whole === 0.5) return f('sqrt', x)
          return f('pow', x, y)
        }
        default: return f(name, ...parts)
      }
    })
  }

  shared(e) {
    if (e.name === 'turn') {
      const p = this.value(e.args[0])
      e.angle ||= { is: 'angle', of: e.args[1], args: [], ty: 'vec2' }
      const [c, s] = this.version.still(e.args[1]) && !this.slice && !this.version.once ? this.keep(e.angle) : this.value(e.angle)
      const four = [...p, c, s].some((part) => part.wide)
      const times = (x, y) => `${this.by(x, y.wide)} * ${this.by(y, x.wide)}`
      return [this.name(`${times(c, p[0])} - ${times(s, p[1])}`, four), this.name(`${times(s, p[0])} + ${times(c, p[1])}`, four)]
    }
    const parts = e.args.flatMap((a) => this.value(a))
    if (e.name === 'luma') return [this.name(`0.2126f * ${parts[0].c} + 0.7152f * ${parts[1].c} + 0.0722f * ${parts[2].c}`, parts.some((p) => p.wide))]
    const whole = e.name.startsWith('hash') && e.args.every((a) => this.version.wholes(a).every(Boolean))
    return this.given(whole ? `${e.name}_whole` : e.name, ['stage'], parts, e.ty)
  }

  call(e) {
    const { version } = this
    const given = e.args.map((a, i) => {
      if (e.of.params[i].way !== 'in') return { levels: Array(PARTS[a.ty]).fill(WIDE) }
      let at = a
      while (at.is === 'name' && at.symbol.told) at = at.symbol.told
      if (at.is === 'told' && PARTS[at.ty] === 1 && !e.of.params[i].writes) return { told: at }
      return { levels: this.slice || version.once ? Array(PARTS[a.ty]).fill(EVEN) : version.levels(a), whole: version.wholes(a) }
    })
    const to = this.maker.version(e.of, given, this.slice || version.once)
    const args = ['stage', 'frame']
    if (this.maker.wideGlobals.length && !to.once) args.push('own')
    if (to.reaches) args.push(this.live())
    e.args.forEach((a, i) => {
      if (given[i].told) return
      if (e.of.params[i].way !== 'in') {
        if (a.is !== 'name') throw new Error(`${this.maker.id}: ${e.of.name} writes to part of a variable`)
        this.variable(a.symbol).forEach((part) => args.push(`&${part.c}`))
      } else this.value(a).forEach((part, k) => args.push(wide(to.params[i].levels[k]) ? this.four(part, a.ty) : part.c))
    })
    const text = `${to.name}(${args.join(', ')})`
    if (e.ty === 'void') { this.put(`${text};`); return [] }
    if (PARTS[e.ty] === 1) return [this.name(text, to.wide, e.ty)]
    const c = `t${this.maker.count++}`
    this.put(`const ${structure(e.ty, to.wide)} ${c} = ${text};`)
    return [...Array(PARTS[e.ty]).keys()].map((i) => ({ c: `${c}.${FIELD[i]}`, wide: to.wide }))
  }

  // ---- what is kept from once a frame

  /** Have `prepare` work out `e`, one for each turn of the loops it goes by,
   *  and give what reads it back. */
  keep(e) {
    const by = this.loops.filter((symbol) => this.goesBy(e, symbol))
    let slot = (e.kept || []).find((k) => k.by.length === by.length)
    if (!slot) {
      slot = { name: `k${this.maker.slots.length}`, by, ty: e.ty }
      this.maker.slots.push(slot)
      ;(e.kept ||= []).push(slot)
      this.version.slots = true
    }
    return this.slot(slot)
  }
  slot({ name, by, ty }) {
    const at = `frame->${name}${by.map((symbol) => `[${symbol.low === 0 ? symbol.c : `${symbol.c} - ${symbol.low < 0 ? `(${symbol.low})` : symbol.low}`}]`).join('')}`
    return PARTS[ty] === 1 ? [{ c: at, wide: false }] : [...Array(PARTS[ty]).keys()].map((i) => ({ c: `${at}[${i}]`, wide: false }))
  }

  goesBy(e, symbol, seen = new Set()) {
    let found = false
    within(e, (at) => {
      if (found || at.is !== 'name') return
      if (at.symbol === symbol) found = true
      else if (at.symbol.kind === 'local' && !seen.has(at.symbol)) {
        seen.add(at.symbol)
        // One that is set as a loop goes round is another each time.
        found = at.symbol.writes > 0 || (at.symbol.from || []).some((made) => this.goesBy(made, symbol, seen))
      }
    })
    return found
  }

  // ---- the points still being worked for

  live() { return this.masks.length ? this.masks[this.masks.length - 1].name : 'W4_ALL' }
  /** Those of `mask` among them. */
  lit(mask) { return this.masks.length ? `(${mask}) & ${this.live()}` : mask }
  /** Points that are done with, as far in as the entry at `from`. */
  drop(mask, from) { for (let i = from; i < this.masks.length; i += 1) this.put(`${this.masks[i].name} &= ~${mask};`) }

  // ---- statements

  statement(s) {
    switch (s.is) {
      case 'block': this.put('{'); this.inside(() => s.list.forEach((one) => this.statement(one))); this.put('}'); return
      case 'let': this.let(s); return
      case 'do': if (s.value.is === 'set') this.set(s.value); else this.value(s.value); return
      case 'if': this.if(s); return
      case 'for': this.for(s); return
      case 'return': this.return(s); return
      case 'continue': case 'break': this.leave(s.is); return
      default: throw new Error(s.is)
    }
  }

  let(s) {
    const { symbol } = s
    symbol.under = this.masks.length
    if (this.version.gone(symbol)) return
    const init = s.init ? this.value(s.init) : null
    symbol.levels.forEach((level, i) => {
      const name = partName(symbol.c, symbol.ty, i)
      if (symbol.length) { this.put(`${cType(symbol.ty, level)} ${name}[${symbol.length}] = {0};`); return }
      const zero = wide(level) ? (symbol.ty === 'bool' ? 'w4_no' : 'w4(0.0f)') : '0'
      this.put(`${cType(symbol.ty, level)} ${name} = ${init ? (wide(level) ? this.four(init[i], symbol.ty) : init[i].c) : zero};`)
    })
  }

  set(e) {
    const symbol = target(e.left)
    if (this.version.gone(symbol)) return
    if (symbol.kind === 'global' && most(symbol.levels) === STILL) return
    let right = this.value(e.right)
    const left = this.place(e.left)
    if (right.length === 1) right = left.map(() => right[0])
    if (e.mark !== '=') right = left.map((part, i) => this.sum(e.mark[0], part, right[i], e.left.ty))
    else if (left.length > 1) right = right.map((part) => ({ ...part }))
    // All of it is worked out before any of it is set.
    const texts = left.map((part, i) => {
      if (!part.wide) return right[i].c
      const masked = this.masks.length > (symbol.kind === 'global' || symbol.pointer ? 0 : symbol.under ?? 0) || ((symbol.kind === 'global' || symbol.pointer) && this.masks.length)
      const to = this.four(right[i], e.left.ty)
      return masked ? `${e.left.ty === 'bool' ? 'w4_pick_yes' : 'w4_pick'}(${this.live()}, ${to}, ${part.c})` : to
    })
    const names = left.length > 1 ? texts.map((text, i) => this.name(text, left[i].wide, e.left.ty).c) : texts
    left.forEach((part, i) => this.put(`${part.c} = ${names[i]};`))
  }

  if(s) {
    const [test] = this.value(s.test)
    if (!test.wide) {
      this.put(`if (${test.c}) {`)
      this.inside(() => s.then.list.forEach((one) => this.statement(one)))
      if (s.other) { this.put('} else {'); this.inside(() => s.other.list.forEach((one) => this.statement(one))) }
      this.put('}')
      return
    }
    const side = (block, mask) => {
      const name = `m${this.maker.count++}`
      this.put(`w4i ${name} = ${this.lit(mask)};`)
      const only = block.list.length === 1 && ['continue', 'break'].includes(block.list[0].is)
      // What costs little is done for all, and kept where it belongs.
      const test_ = !only && priceOfStatement(block) >= DEAR
      const run = () => { this.masks.push({ name }); block.list.forEach((one) => this.statement(one)); this.masks.pop() }
      if (test_) { this.put(`if (w4_some(${name})) {`); this.inside(run); this.put('}') } else if (only) run()
      else { this.put('{'); this.inside(run); this.put('}') }
    }
    side(s.then, test.c)
    if (s.other) side(s.other, `~${test.c}`)
  }

  for(s) {
    const { symbol } = s
    const { low, high, c } = symbol
    this.loops.push(symbol)
    const exits = wide(this.version.leaves(s.body, STILL)) || this.returnsWithin(s.body)
    const breaks = exits && this.breaks(s.body)
    const [go, stay] = [`go${this.maker.count}`, `stay${this.maker.count++}`]
    if (breaks) this.put(`w4i ${stay} = ${this.live()};`)
    this.put(s.down ? `for (int ${c} = ${high - 1}; ${c} >= ${low}; ${c}--) {` : `for (int ${c} = ${low}; ${c} < ${high}; ${c}++) {`)
    this.inside(() => {
      if (exits) { this.put(`w4i ${go} = ${breaks ? stay : this.live()};`); this.masks.push({ name: go, stay, breaks, skips: this.skips(s.body) }) }
      this.turns.push({ entry: exits ? this.masks.length - 1 : -1, base: this.masks.length })
      s.body.list.forEach((one) => this.statement(one))
      this.turns.pop()
      if (exits) this.masks.pop()
    })
    this.put('}')
    this.loops.pop()
  }
  /** Whether a loop is anywhere left for good. */
  breaks(s) {
    if (s.is === 'block') return s.list.some((one) => this.breaks(one))
    if (s.is === 'if') return this.breaks(s.then) || Boolean(s.other && this.breaks(s.other))
    return s.is === 'break'
  }
  /** Whether one goes on early to its next turn. */
  skips(s) {
    if (s.is === 'block') return s.list.some((one) => this.skips(one))
    if (s.is === 'if') return this.skips(s.then) || Boolean(s.other && this.skips(s.other))
    return s.is === 'continue'
  }
  returnsWithin(s) {
    if (s.is === 'block') return s.list.some((one) => this.returnsWithin(one))
    if (s.is === 'if') return this.returnsWithin(s.then) || Boolean(s.other && this.returnsWithin(s.other))
    if (s.is === 'for') return this.returnsWithin(s.body)
    return s.is === 'return' && this.version.returns
  }

  /** On to a loop's next turn, or out of it, for the points here. */
  leave(how) {
    const { entry: loop, base } = this.turns.at(-1)
    // Nothing a point decides stands between here and the loop's turn: those
    // still in it all go. (Out of it for good, only if none has gone on.)
    if (this.masks.length === base && (loop < 0 || how === 'continue')) { this.put(`${how};`); return }
    if (loop < 0) throw new Error(`${this.maker.id}: a loop is left where nothing kept count`)
    const gone = `m${this.maker.count++}`
    this.put(`const w4i ${gone} = ${this.live()};`)
    if (how === 'break') this.put(`${this.masks[loop].stay} &= ~${gone};`)
    this.drop(gone, loop)
    // Now that some have gone, there may be none left to go on for.
    if (how === 'break') this.put(`if (!w4_some(${this.masks[loop].stay})) break;`)
    if (how === 'continue' || this.masks[loop].skips) this.put(`if (!w4_some(${this.masks[loop].name})) continue;`)
  }

  return(s) {
    const { version } = this
    const value = s.value ? this.value(s.value) : []
    const whole = (parts) => (parts.length === 0 ? '' : parts.length === 1 ? ` ${version.wide ? this.four(parts[0], version.ty) : parts[0].c}` : ` (${structure(version.ty, version.wide)}){${parts.map((p) => (version.wide ? this.four(p) : p.c)).join(', ')}}`)
    if (!version.returns) { this.put(`return${whole(value)};`); return }
    const live = this.live()
    value.forEach((part, i) => { const to = value.length === 1 ? 'out' : `out.${FIELD[i]}`; this.put(`${to} = ${version.ty === 'bool' ? 'w4_pick_yes' : 'w4_pick'}(${live}, ${this.four(part, version.ty)}, ${to});`) })
    if (this.masks.length === 1) { this.put(`return${version.ty === 'void' ? '' : ' out'};`); return }
    const gone = `m${this.maker.count++}`
    this.put(`const w4i ${gone} = ${live};`)
    for (const m of this.masks) if (m.stay && m.breaks) this.put(`${m.stay} &= ~${gone};`)
    this.drop(gone, 0)
    this.put(`if (!w4_some(here)) return${version.ty === 'void' ? '' : ' out'};`)
    // The loop it is in may have none left, though others have.
    const loop = this.turns.at(-1)?.entry ?? -1
    if (loop > 1 || (loop === 1 && this.masks[1].breaks)) this.put(`if (!w4_some(${this.masks[loop].breaks ? this.masks[loop].stay : this.masks[loop - 1].name})) break;`)
    else if (loop === 1 && this.masks[1].skips) this.put(`if (!w4_some(${this.masks[1].name})) continue;`)
  }

  // ---- once a frame

  /** The still part of a function, leaving in the frame what was asked of
   *  it. What a point decides is passed over: both sides of an if, and the
   *  whole of a loop that some points leave early. Working out something no
   *  point goes on to read does no harm. */
  sliced(s, sure) {
    const still = (symbol) => most(symbol.levels) === STILL && !symbol.told
    const leave = (e) => within(e, (at) => {
      for (const one of [at, at.angle]) {
        for (const slot of one?.kept || []) {
          const parts = this.value(one)
          this.slot(slot).forEach((to, i) => this.put(`${to.c} = ${parts[i].c};`))
        }
      }
    })
    switch (s.is) {
      case 'block': this.put('{'); this.inside(() => s.list.forEach((one) => this.sliced(one, sure))); this.put('}'); return
      case 'let':
        if (s.init) leave(s.init)
        if (still(s.symbol)) this.sliceLet(s)
        return
      case 'do':
        leave(s.value)
        if (s.value.is === 'set' && still(target(s.value.left))) this.sliceSet(s.value)
        return
      case 'return': if (s.value) leave(s.value); return
      case 'if': {
        leave(s.test)
        const known = this.version.still(s.test)
        this.put(known ? `if (${this.value(s.test)[0].c}) {` : '{')
        this.inside(() => s.then.list.forEach((one) => this.sliced(one, sure && known)))
        if (s.other) {
          this.put(known ? '} else {' : '} {')
          this.inside(() => s.other.list.forEach((one) => this.sliced(one, sure && known)))
        }
        this.put('}')
        return
      }
      case 'for': {
        const { low, high, c } = s.symbol
        this.put(s.down ? `for (int ${c} = ${high - 1}; ${c} >= ${low}; ${c}--) {` : `for (int ${c} = ${low}; ${c} < ${high}; ${c}++) {`)
        this.inside(() => s.body.list.forEach((one) => this.sliced(one, true)))
        this.put('}')
        return
      }
      default: if (sure) this.put(`${s.is};`)
    }
  }
  sliceLet(s) {
    const init = s.init ? this.value(s.init) : null
    s.symbol.levels.forEach((_, i) => {
      const name = partName(s.symbol.c, s.symbol.ty, i)
      this.put(s.symbol.length ? `${cType(s.symbol.ty, STILL)} ${name}[${s.symbol.length}] = {0};` : `${cType(s.symbol.ty, STILL)} ${name} = ${init ? init[i].c : '0'};`)
    })
  }
  sliceSet(e) {
    let right = this.value(e.right)
    const left = this.place(e.left)
    if (right.length === 1) right = left.map(() => right[0])
    if (e.mark !== '=') right = left.map((part, i) => this.sum(e.mark[0], part, right[i], e.left.ty))
    const names = left.length > 1 ? right.map((part) => { const c = `t${this.maker.count++}`; this.put(`const float ${c} = ${part.c};`); return c }) : right.map((part) => part.c)
    left.forEach((part, i) => this.put(`${part.c} = ${names[i]};`))
  }
}

/** A number as C has it. */
/** Whether an ARM has a constant in the instruction itself. */
function handy(text) {
  const v = Math.abs(Number.parseFloat(text))
  if (v === 0) return true
  const e = Math.floor(Math.log2(v))
  return e >= -3 && e <= 4 && Number.isInteger((v / 2 ** e) * 16)
}

function literal(text) {
  let t = text.toLowerCase()
  if (t.startsWith('.')) t = `0${t}`
  return `${t}f`
}

/** Makes a picture: every version of its functions that is called for. */
class Maker {
  constructor(id, reader) {
    this.id = id
    this.reader = reader
    this.count = 0
    this.slots = []
    this.versions = new Map()
    this.written = []
    const globals = [...reader.globals.values()].filter((symbol) => symbol.kind === 'global')
    // One of the picture's own variables is followed only if it is set once.
    for (const symbol of globals) { symbol.levels = Array(PARTS[symbol.ty]).fill(symbol.writes === 1 ? STILL : WIDE); symbol.c = `own_${symbol.name}` }
    this.globals = globals
    const f = reader.functions.get('picture')
    if (!f) throw new Error(`${id} has no picture()`)
    const time = f.params[1].writes ? { levels: [STILL] } : { told: { is: 'told', name: 'u_time', ty: 'float' } }
    // The four points of a row are as high as each other.
    this.picture = this.version(f, [{ levels: [WIDE, EVEN] }, time, { levels: [WIDE, WIDE, WIDE] }], false)
  }

  get wideGlobals() { return this.globals.filter((symbol) => most(symbol.levels) !== STILL) }

  version(f, given, once) {
    const key = `${once ? 'once ' : ''}${f.name}(${given.map((g) => (g.told ? g.told.name : `${g.levels.map((level) => level | EVEN).join('')}${g.whole?.some(Boolean) ? ` ${g.whole.map(Number).join('')}` : ''}`)).join(', ')})`
    if (this.versions.has(key)) return this.versions.get(key)
    const n = [...this.versions.values()].filter((v) => v.f === f).length
    const made = new Version(this, f, given, once, `${once ? 'once' : 'at'}_${f.name}${n ? `_${n + 1}` : ''}`)
    made.reaches = !once && reaches(f)
    this.versions.set(key, made)
    this.write(made)
    return made
  }

  write(version) {
    const { params, ty } = version
    // Whether some points leave before others.
    const returns = (s, level) => {
      if (s.is === 'block') return s.list.some((one) => returns(one, level))
      if (s.is === 'if') { const inside = level | most(version.levels(s.test)); return returns(s.then, inside) || Boolean(s.other && returns(s.other, inside)) }
      if (s.is === 'for') return returns(s.body, level | version.leaves(s.body, STILL))
      return s.is === 'return' && wide(level)
    }
    version.returns = returns(version.body, STILL)
    for (const p of params) p.pointer = p.way !== 'in'
    const body = new Body(this, version)
    if (version.reaches || version.returns) {
      if (version.returns) {
        body.put(`w4i here = ${version.reaches ? 'live' : 'W4_ALL'};`)
        if (ty !== 'void') body.put(`${structure(ty, true)} out = {${PARTS[ty] === 1 ? '0' : Array(PARTS[ty]).fill('{0}').join(', ')}};`)
      }
      body.masks.push({ name: version.returns ? 'here' : 'live' })
    }
    for (const p of params) p.under = body.masks.length
    version.body.list.forEach((s) => body.statement(s))
    // A function whose every point has left on the way still has to say so.
    if (version.returns && ty !== 'void') body.put('return out;')
    const args = ['const struct stage *restrict stage', 'const struct frame *restrict frame']
    if (this.wideGlobals.length && !version.once) args.push('struct own *restrict own')
    if (version.reaches) args.push('w4i live')
    for (const p of params) if (!p.told) p.levels.forEach((level, i) => args.push(p.pointer ? `${cType(p.ty, WIDE)} *restrict ${partName(p.c, p.ty, i)}` : `${cType(p.ty, level)} ${partName(p.c, p.ty, i)}`))
    this.written.push([`static ${ty === 'void' ? 'void' : structure(ty, version.wide)} ${version.name}(${args.join(', ')}) {`, ...body.lines, '}', ''].join('\n'))
  }

  /** The whole of it. */
  file() {
    const { id, picture } = this
    const slices = [picture, ...[...this.versions.values()].filter((v) => v !== picture)].filter((v) => !v.once)
    const still = this.globals.filter((symbol) => most(symbol.levels) === STILL)
    // (Writing one may call for another, once.)
    const once = slices.map((version) => { const body = new Body(this, version, true); body.sliced(version.body, false); return body.lines.filter(Boolean) })
    const kept = this.slots.length + still.length > 0
    const fields = [
      ...still.flatMap((symbol) => symbol.levels.map((_, i) => `  float ${partName(symbol.c, symbol.ty, i)};`)),
      ...this.slots.map(({ name, by, ty }) => `  ${ty === 'int' || ty === 'bool' ? 'int' : 'float'} ${name}${by.map((symbol) => `[${symbol.high - symbol.low}]`).join('')}${PARTS[ty] > 1 ? `[${PARTS[ty]}]` : ''};`),
    ]
    const owned = this.wideGlobals
    const args = picture.params.filter((p) => !p.told).flatMap((p) => (p.pointer ? ['&spark.x', '&spark.y', '&spark.z'] : p.ty === 'vec2' ? ['x', 'y'] : ['stage->time']))
    return [
      `// Made by scripts/glsl-to-c.mjs from Sonora's picture ${id}. Not to be edited.`,
      '#include "lanes.h"', '',
      `struct frame {\n${fields.length ? fields.join('\n') : '  int nothing;'}\n};`, '',
      ...(owned.length ? [`struct own {\n${owned.flatMap((symbol) => symbol.levels.map((_, i) => `  w4f ${partName(symbol.c, symbol.ty, i)};`)).join('\n')}\n};`, ''] : []),
      ...this.written,
      `const int size_${id} = ${kept ? 'sizeof(struct frame)' : '0'};`, '',
      `void prepare_${id}(const struct stage *restrict stage, struct frame *restrict frame) {`,
      ...once.filter((lines) => lines.length).flatMap((lines) => ['  {', ...lines.map((line) => `  ${line}`), '  }']),
      '}', '',
      `static inline w4v3 point(const struct stage *restrict stage, const struct frame *restrict frame, w4f x, float y, w4v3 *restrict light) {`,
      '  w4v3 spark = {{0}, {0}, {0}};',
      ...(owned.length ? ['  struct own mine = {0};', '  struct own *restrict own = &mine;'] : []),
      `  const w4v3 col = ${picture.name}(${['stage', 'frame', ...(owned.length ? ['own'] : []), ...(picture.reaches ? ['W4_ALL'] : []), ...args].join(', ')});`,
      '  *light = spark;', '  return col;', '}', '',
      `void row_${id}(const struct stage *restrict stage, const struct frame *restrict frame, float x, float y, float step, int n, uint8_t *restrict rgba) {`,
      '  ROW(point)', '}', '',
    ].join('\n')
  }
}

/** A picture as a file of C. `kit`: what it draws with besides, in the same
 *  language, of which only what it uses is written. */
export function translate(name, source, kit = '') {
  const lines = lineOf(kit, kit.length)
  let reader
  try { reader = new Reader(`${kit}${source}`, name).program() } catch (error) {
    throw new Error(error.message.replace(/line (\d+)/, (_, n) => (Number(n) > lines ? `line ${n - lines + 1}` : `line ${n} of the kit`)))
  }
  return new Maker(name, reader).file()
}
