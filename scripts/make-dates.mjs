// SPDX-License-Identifier: AGPL-3.0-only
//
// Writes how each of Sonora's locales says a day, for the clock: CR300
// asks the browser (Intl.DateTimeFormat with the weekday and month in
// words), and the player has no such table, so Node's is read here, once,
// when Sonora is taken. Writes ui/styles/dates.json:
//
//   { "<tag>": { "pattern": "{w}, {m} {d}", "months": ["January", ...],
//                "medium": "{m} {d}, {y}", "mediumMonths": ["Jan", ...],
//                "numeric": "{n}/{d}/{y}" } }
//
// `medium` is a date as Now Playing writes an episode's (dateStyle
// 'medium'): {y} the year, {m} the month as `mediumMonths` has it, {d} the
// day and {dd} the day in two digits. `numeric` is a date in figures alone,
// as a browse row writes an episode's: {n} the month's number and {nn} the
// same in two digits, with {y}, {d} and {dd} as before.
//
//   node scripts/make-dates.mjs
import { mkdirSync, readdirSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = join(dirname(fileURLToPath(import.meta.url)), '..')
const i18n = join(root, 'sonora-src/app/frontend/src/i18n')
const out = join(root, 'ui/styles')
const tags = readdirSync(i18n).filter((f) => /^[a-z]{2}-[A-Z]{2}\.js$/.test(f)).map((f) => f.slice(0, -3)).sort()

const dates = {}
for (const tag of tags) {
  const format = new Intl.DateTimeFormat(tag, { weekday: 'long', month: 'long', day: 'numeric', timeZone: 'UTC' })
  const pattern = format.formatToParts(new Date(Date.UTC(2024, 0, 22)))
    .map((p) => ({ weekday: '{w}', month: '{m}', day: '{d}' })[p.type] ?? p.value).join('')
  const months = Array.from({ length: 12 }, (_, m) => format.formatToParts(new Date(Date.UTC(2024, m, 22))).find((p) => p.type === 'month').value)
  const short = new Intl.DateTimeFormat(tag, { dateStyle: 'medium', timeZone: 'UTC' })
  const medium = short.formatToParts(new Date(Date.UTC(2024, 0, 5)))
    .map((p) => ({ year: '{y}', month: '{m}', day: p.value.length > 1 ? '{dd}' : '{d}' })[p.type] ?? p.value).join('')
  const mediumMonths = Array.from({ length: 12 }, (_, m) => short.formatToParts(new Date(Date.UTC(2024, m, 5))).find((p) => p.type === 'month').value)
  const figures = new Intl.DateTimeFormat(tag, { year: 'numeric', month: 'numeric', day: 'numeric', timeZone: 'UTC' })
  const numeric = figures.formatToParts(new Date(Date.UTC(2024, 0, 5)))
    .map((p) => ({ year: '{y}', month: p.value.length > 1 ? '{nn}' : '{n}', day: p.value.length > 1 ? '{dd}' : '{d}' })[p.type] ?? p.value).join('')
  dates[tag] = { pattern, months, medium, mediumMonths, numeric }
}
mkdirSync(out, { recursive: true })
writeFileSync(join(out, 'dates.json'), JSON.stringify(dates, null, 1) + '\n')
console.log(`wrote ${Object.keys(dates).length} locales' dates to ui/styles/dates.json`)
