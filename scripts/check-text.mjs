// Checks every tracked text file: no em dash (the project writes a plain "-"),
// no carriage returns (the repo is LF only), a final newline, and no old
// product name outside the places allowed to keep it.
import { execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'

// The product's old name, in any spelling (N8 Tray, n8tray, N8TRAY_, n8-tray,
// N8Tray), in a file's text or its path.
const OLD_NAME = /n8[ _-]?tray/i

// The only places the old name may remain (docs/NATIVE-SWITCH.md, "Where the
// old name may remain"), each with the release that removes it. R2 and R3
// shrink this list; after R3 only history is on it.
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
  // The contract 2 bridge and contract 2 itself: R2.
  { path: 'crates/traybay-core/src/legacy/', until: 'R2' },
  { path: 'crates/traybay-core/tests/bridge.rs', until: 'R2' },
  { path: 'crates/traybay-fake-module-v2/', until: 'R2' },
  { path: 'spec/v2/', until: 'R2' },
  // Finding old installs, and telling their users what the update does: R3.
  { path: 'README.md', until: 'R3 (its line on the old name)', lines: [/^Traybay was called N8 Tray until 0\.8\.0\.$/] },
  { path: 'crates/traybay-core/src/migrate/', until: 'R3' },
  {
    path: 'native/installer/traybay.nsi',
    until: 'R3 (its migration section)',
    section: [/^; ---- the move from N8 Tray \(removed in R3\)/, /^; ---- end of the move \(removed in R3\)/],
  },
  { path: 'native/installer/verify-installer.ps1', until: 'R3 (the move from 0.6.0)' },
  { path: 'native/tests/bridge/', until: 'R3 (updates from installs before the rename)' },
  {
    path: '.github/workflows/ci.yml',
    until: 'R3 (the 0.6.0 release files and the bridge\'s old release), lane 5 (the Tauri app)',
    lines: [
      // The 0.6.0 release's files the installer is compared with.
      /'N8Tray_0\.6\.0_(x64-setup\.exe|SHA256SUMS\.txt)'/g,
      // R0, the bridge's release from before the rename: its build and folders.
      /\bN8TRAY_TEST_UPDATE_PUBKEY\b/g,
      /\b(native\/target\/release|exe\/r0)\/n8tray\.exe\b/g,
      /'N8Tray'/g,
      // The Tauri app's crate, exe and bundles (lane 5).
      /(-p|--bin) n8tray\b/g,
      /target[\\/]release[\\/]n8tray(\.exe)?\b/g,
      /command -v n8tray\b/g,
      /\bn8tray\.AppImage\b/g,
    ],
  },
  // The Tauri app, kept as it was until it is deleted (D46), and the places
  // that name its crate (`n8tray`) or its files: lane 5.
  { path: 'app/', until: 'lane 5 (the Tauri app is deleted)' },
  { path: 'Cargo.lock', until: 'lane 5 (the Tauri crate)', lines: [/^name = "n8tray"$/] },
  { path: 'package.json', until: 'lane 5 (check:no-app leaves the Tauri crate out by name)', lines: [/--exclude n8tray\b/g] },
  { path: '.release.json', until: 'lane 5 (the Tauri crate\'s version in Cargo.lock)', lines: [/\^name = \\"n8tray\\"/g] },
  { path: 'tools/icons/', until: 'lane 5 (the Tauri window\'s icon file)', lines: [/app\/ui\/src\/assets\/n8tray\.png/g] },
]

// How a file may keep the old name: everywhere (a whole-file entry), only in
// the parts of a line its `lines` patterns match, or only between its
// `section` markers. Null: nowhere.
const allowanceFor = (file) =>
  OLD_NAME_ALLOWED.find(({ path }) => (path.endsWith('/') ? file.startsWith(path) : file === path)) ?? null
const wholeFile = (allowance) => allowance && !allowance.lines && !allowance.section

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
  let inSection = false
  let sectionSeen = false
  lines.forEach((line, i) => {
    if (line.includes('\u2014')) problems.push(`${file}:${i + 1}: em dash; use a plain "-"`)
    if (line.includes('\r')) problems.push(`${file}:${i + 1}: carriage return; the repo is LF only`)
    let rest = line
    if (allowance?.section) {
      if (allowance.section[0].test(line)) {
        inSection = true
        sectionSeen = true
      }
      if (inSection) rest = ''
      if (allowance.section[1].test(line)) inSection = false
    }
    for (const pattern of allowance?.lines ?? []) rest = rest.replace(pattern, '')
    if (!nameAllowed && OLD_NAME.test(rest)) problems.push(`${file}:${i + 1}: the old product name; it is Traybay (scripts/check-text.mjs lists where it may remain)`)
  })
  if (allowance?.section && !sectionSeen) problems.push(`${file}: its allowed section (${allowance.section[0]}) is not there`)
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
