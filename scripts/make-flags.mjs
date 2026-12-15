// SPDX-License-Identifier: AGPL-3.0-only
//
// Writes the flags CR300 shows on the page that chooses a language, one SVG
// a locale, from the pinned theme's flags.jsx: ui/styles/flags/<tag>.svg.
// The drawings stay Sonora's; this only reads them. flags.jsx is JSX, which
// Node does not read, so its elements are turned into calls here: a small
// reader for the plain JSX that file holds (elements, fragments, {holes}),
// with each element made into its SVG text.
//
//   node scripts/make-flags.mjs
import { mkdirSync, readFileSync, writeFileSync, rmSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = join(dirname(fileURLToPath(import.meta.url)), '..')
const source = readFileSync(join(root, 'sonora-src/app/themes/cr300/flags.jsx'), 'utf8')
const out = join(root, 'ui/styles/flags')

// JSX to h(tag, props, ...children). An element starts at "<" followed by a
// letter or ">" where an expression may start.
function jsx(code) {
  let i = 0
  let result = ''
  const startsExpr = () => {
    let j = result.length - 1
    while (j >= 0 && /\s/.test(result[j])) j--
    if (j < 0) return true
    if ('(,=?:{[&|'.includes(result[j])) return true
    return /(return|=>)$/.test(result.slice(0, j + 1))
  }
  while (i < code.length) {
    const c = code[i]
    if (c === '/' && code[i + 1] === '/') {
      const end = code.indexOf('\n', i)
      i = end < 0 ? code.length : end
    } else if (c === '/' && code[i + 1] === '*') {
      i = code.indexOf('*/', i) + 2
    } else if (c === '"' || c === "'" || c === '`') {
      const end = skipString(code, i)
      result += code.slice(i, end)
      i = end
    } else if (c === '<' && /[A-Za-z>]/.test(code[i + 1]) && startsExpr()) {
      const [text, end] = element(code, i)
      result += text
      i = end
    } else {
      result += c
      i++
    }
  }
  return result
}

function skipString(code, i) {
  const q = code[i]
  let j = i + 1
  while (j < code.length && code[j] !== q) {
    if (code[j] === '\\') j++
    else if (q === '`' && code[j] === '$' && code[j + 1] === '{') j = skipBraces(code, j + 1) - 1
    j++
  }
  return j + 1
}

// From an opening brace to just past its match.
function skipBraces(code, i) {
  let depth = 0
  let j = i
  while (j < code.length) {
    const c = code[j]
    if (c === '"' || c === "'" || c === '`') { j = skipString(code, j); continue }
    if (c === '{') depth++
    if (c === '}') { depth--; if (depth === 0) return j + 1 }
    j++
  }
  throw new Error('unbalanced braces')
}

function element(code, i) {
  i++
  let name = ''
  while (/[A-Za-z0-9.]/.test(code[i])) name += code[i++]
  const props = []
  for (;;) {
    while (/\s/.test(code[i])) i++
    if (code[i] === '/' && code[i + 1] === '>') { i += 2; return [call(name, props, []), i] }
    if (code[i] === '>') { i++; break }
    let attr = ''
    while (/[A-Za-z0-9_-]/.test(code[i])) attr += code[i++]
    if (code[i] !== '=') { props.push(`${JSON.stringify(attr)}: true`); continue }
    i++
    if (code[i] === '{') {
      const end = skipBraces(code, i)
      props.push(`${JSON.stringify(attr)}: (${jsx(code.slice(i + 1, end - 1))})`)
      i = end
    } else {
      const end = skipString(code, i)
      props.push(`${JSON.stringify(attr)}: ${code.slice(i, end)}`)
      i = end
    }
  }
  const children = []
  for (;;) {
    if (code[i] === '<' && code[i + 1] === '/') {
      i = code.indexOf('>', i) + 1
      return [call(name, props, children), i]
    }
    if (code[i] === '<') {
      const [text, end] = element(code, i)
      children.push(text)
      i = end
    } else if (code[i] === '{') {
      const end = skipBraces(code, i)
      const inner = code.slice(i + 1, end - 1).trim()
      if (inner && !inner.startsWith('/*')) children.push(`(${jsx(inner)})`)
      i = end
    } else {
      let text = ''
      while (i < code.length && code[i] !== '<' && code[i] !== '{') text += code[i++]
      if (text.trim()) children.push(JSON.stringify(text.trim()))
    }
  }
}

const call = (name, props, children) => `h(${name && /^[a-z]/.test(name) ? JSON.stringify(name) : 'null'}, {${props.join(', ')}}${children.map((c) => `, ${c}`).join('')})`

// An element as SVG text; a fragment (or React.Fragment) is its children.
const escape = (v) => String(v).replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;')
function h(tag, props, ...children) {
  const inner = children.flat(Infinity).filter((c) => c !== null && c !== undefined && c !== false).join('')
  if (!tag) return inner
  const attrs = Object.entries(props || {}).filter(([k]) => k !== 'key').map(([k, v]) => ` ${k}="${escape(v)}"`).join('')
  return inner ? `<${tag}${attrs}>${inner}</${tag}>` : `<${tag}${attrs}/>`
}

// The drawings and their helpers: everything between the import and the
// component.
const body = source.slice(source.indexOf('\n', source.indexOf('import React')), source.indexOf('export const hasFlag'))
const FLAGS = new Function('h', 'React', `${jsx(body)}\nreturn { FLAGS, W, H }`)(h, { Fragment: null })
rmSync(out, { recursive: true, force: true })
mkdirSync(out, { recursive: true })
for (const [tag, draw] of Object.entries(FLAGS.FLAGS)) {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${FLAGS.W} ${FLAGS.H}" width="${FLAGS.W}" height="${FLAGS.H}" preserveAspectRatio="none">${draw()}</svg>\n`
  writeFileSync(join(out, `${tag}.svg`), svg)
}
console.log(`wrote ${Object.keys(FLAGS.FLAGS).length} flags to ui/styles/flags`)
