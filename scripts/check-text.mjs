// Checks every tracked text file: no em dash (the project writes a plain "-"),
// no carriage returns (the repo is LF only), a final newline, and no old
// product name outside the places allowed to keep it.
import { execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'

// The product's old name, in any spelling (N8 Tray, n8tray, N8TRAY_, n8-tray,
// N8Tray), in a file's text or its path.
const OLD_NAME = /n8[ _-]?tray/i

// The only places the old name may remain (docs/NATIVE-SWITCH.md, "Where the
// old name may remain"), each with the release that removes it. Since R3
// (D70) only history is on it, and the Tauri app until lane 5 deletes it.
const OLD_NAME_ALLOWED = [
  // History: never rewritten.
  { path: 'CHANGELOG.md', until: 'never (generated history)' },
  { path: 'releases.json', until: 'never (generated history)' },
  { path: 'docs/DECISIONS.md', until: 'never (D1 to D48 are history; later entries name the rename)' },
  { path: 'docs/NATIVE-SWITCH.md', until: 'never (the plan of the rename names what it renames)' },
  { path: 'docs/PARITY.md', until: 'never (frozen, D46)' },
  { path: 'crates/traybay-conformance/README.md', until: 'never (its table names the kits of contract 2)' },
  // This check, which names what it looks for.
  { path: 'scripts/check-text.mjs', until: 'never' },
  // The Tauri app, kept as it was until it is deleted (D46), and the places
  // that name its crate (`n8tray`) or its files: lane 5.
  { path: 'app/', until: 'lane 5 (the Tauri app is deleted)' },
  {
    path: '.github/workflows/ci.yml',
    until: 'lane 5 (the Tauri app)',
    lines: [/(-p|--bin) n8tray\b/g, /target[\\/]release[\\/]n8tray(\.exe)?\b/g],
  },
  { path: 'Cargo.lock', until: 'lane 5 (the Tauri crate)', lines: [/^name = "n8tray"$/] },
  { path: 'package.json', until: 'lane 5 (check:no-app leaves the Tauri crate out by name)', lines: [/--exclude n8tray\b/g] },
  { path: '.release.json', until: 'lane 5 (the Tauri crate\'s version in Cargo.lock)', lines: [/\^name = \\"n8tray\\"/g] },
  { path: 'tools/icons/', until: 'lane 5 (the Tauri window\'s icon file)', lines: [/app\/ui\/src\/assets\/n8tray\.png/g] },
]

// How a file may keep the old name: everywhere (a whole-file entry), or only
// in the parts of a line its `lines` patterns match. Null: nowhere.
const allowanceFor = (file) =>
  OLD_NAME_ALLOWED.find(({ path }) => (path.endsWith('/') ? file.startsWith(path) : file === path)) ?? null
const wholeFile = (allowance) => allowance && !allowance.lines

const files = execFileSync('git', ['ls-files', '-z'], { encoding: 'utf8' }).split('\0').filter(Boolean)
const binary = /\.(png|ico|icns|jpg|jpeg|gif|webp|woff2?|ttf|zip|wav)$/i
const problems = []
for (const file of files) {
  const allowance = allowanceFor(file)
  const nameAllowed = wholeFile(allowance)
  if (!allowance && OLD_NAME.test(file)) problems.push(`${file}: the old product name in a path; it is Traybay`)
  if (binary.test(file)) continue
  let text
  try {
    text = readFileSync(file, 'utf8')
  } catch {
    continue // deleted in the working tree
  }
  const lines = text.split('\n')
  lines.forEach((line, i) => {
    if (line.includes('\u2014')) problems.push(`${file}:${i + 1}: em dash; use a plain "-"`)
    if (line.includes('\r')) problems.push(`${file}:${i + 1}: carriage return; the repo is LF only`)
    let rest = line
    for (const pattern of allowance?.lines ?? []) rest = rest.replace(pattern, '')
    if (!nameAllowed && OLD_NAME.test(rest)) problems.push(`${file}:${i + 1}: the old product name; it is Traybay (scripts/check-text.mjs lists where it may remain)`)
  })
  // A name split over two lines ("... N8" then "Tray's ..."), as a reflowed comment leaves it.
  if (!nameAllowed) {
    lines.forEach((line, i) => {
      if (/\bN8\s*$/.test(line) && i + 1 < lines.length && /^\W*Tray\b/.test(lines[i + 1])) {
        problems.push(`${file}:${i + 1}: the old product name, split over two lines; it is Traybay`)
      }
    })
  }
  if (text.length && !text.endsWith('\n')) problems.push(`${file}: no final newline`)
}
if (problems.length) {
  console.error(problems.join('\n'))
  console.error(`\n${problems.length} problem(s) in tracked text files.`)
  process.exit(1)
}
console.log(`Text check: ${files.length} tracked files are clean.`)
