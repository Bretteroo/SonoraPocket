// SPDX-License-Identifier: AGPL-3.0-only
//
// Writes how each of Sonora's locales says a day, for the clock: CR300
// asks the browser (Intl.DateTimeFormat with the weekday and month in
// words), and the player has no such table, so Node's is read here, once,
// when Sonora is taken. Writes ui/styles/dates.json:
//
//   { "<tag>": { "pattern": "{w}, {m} {d}", "months": ["January", ...] } }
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
  dates[tag] = { pattern, months }
}
mkdirSync(out, { recursive: true })
writeFileSync(join(out, 'dates.json'), JSON.stringify(dates, null, 1) + '\n')
console.log(`wrote ${Object.keys(dates).length} locales' dates to ui/styles/dates.json`)
