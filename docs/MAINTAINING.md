# Maintaining Traybay

For the owner, or a new maintainer coming back after a long break.
Building and testing are in [DEVELOPMENT.md](DEVELOPMENT.md).

## What runs by itself

- **Dependabot** looks weekly for updates to npm packages, GitHub Actions and the three Cargo workspaces, and daily for release-kit ([`.github/dependabot.yml`](../.github/dependabot.yml)).
  Security updates open as soon as GitHub raises an alert.
- **Auto-merge** merges a release-kit update or a Dependabot patch or minor update once the required check, "CI result", passes.
  A minor update first waits 3 days.
- **CI** runs on every pull request and every push to `main`; a docs-only pull request skips the build and test jobs.
- **Security scan** checks every lockfile against OSV.dev weekly and when one changes.
- **Web demo:** after a release is public, App release starts the demo's release, which needs no further approval (D75).

## What waits for a person

- **Major updates:** they may break things.
- **Minor updates of a 0.x dependency** (labeled `needs-review: 0.x minor`): SemVer lets them break.
- **Held packages** (labeled `needs-review: held dependency`): `slint`, `slint-build`, `i-slint-*` and `n8-update` in [`.release.json`](../.release.json), because Slint draws every pixel and `n8-update` installs the updates, plus release-kit's own default list.
- **The update signer pinned in `package.json`:** Dependabot ignores it; move it by hand, after a dry run of App release and Release candidate.
- **`windows`, `windows-sys` and `notify`** are kept below the versions that would put a second copy in the exe; `dependabot.yml` says when to lift each.
  The `notify` entry also holds back its security updates.
- **Releases and release candidates:** the owner approves each one.

## Ship a release

1. On an up-to-date, clean `main`, run `npm run release -- --dry-run` and read the notes.
2. Run `npm run release -- --push` ([RELEASING.md](../RELEASING.md)).
3. When the App release run waits at "Sign with the updater key", check the version and commit, then approve it ([RELEASE-APPROVAL.md](RELEASE-APPROVAL.md)).
4. Until then the release is a private draft, and the previous release stays the latest.

A release candidate goes to the beta channel through the "Release candidate" workflow, run by hand with `dry_run` off; it waits for the same approval.

**If the release command is interrupted, it cannot resume.**
Do not let the PC sleep or run out of memory while it waits for checks.
To start again, close its pull request if one is open, delete the `release/vX.Y.Z` branch on GitHub, and take back the local release commit and tag if they are still there.
Then run the release again.
If the release pull request had already merged but no tag was pushed, stop and work out the recovery before tagging anything: release-kit has no command for that state.

**Do not apply release-kit's suggested change to `release.yml`.**
`npx release-kit check` says to run `npx release-kit apply .` because `release.yml` differs from the kit's copy.
The difference is Traybay's job `draft`, which keeps a release private until it is approved (D76), and applying would drop it.
`native/scripts/check-release.mjs`, run by CI, fails if it is gone.
After any kit update, check that job and merge the kit's Dependabot file changes by hand.

## Never lose or change

- **The updater key.**
  Installed copies accept updates only from it.
  Its public half is `native/updater-key.pub`; the private half and its password are secrets of the GitHub environment `release`.
  GitHub does not show a secret again, so the owner's password store is the only readable copy: back up the store and the GPG key that opens it, and test that the backup opens.
  The key does not expire, so never replace it on a schedule.
- **The update signer pinned in `package.json`, and its minisign key format.**
  Do not remove or swap it casually: installed copies check the signatures it makes, so a change there can stop them from updating ([RELEASE-APPROVAL.md](RELEASE-APPROVAL.md)).
- **The feed `traybay-windows.json`** on the latest release: every current copy reads it.
- **`latest.json` stays at 0.9.0, and the `v0.9.0` release is never deleted.**
  Copies older than 0.8.0 update through it.
  The `beta.json` file on the `beta` release is frozen for the same reason (D70).
- **The installer's identity:** the name "Traybay", the exe `traybay.exe`, the id `dev.n8builds.traybay`, the publisher `n8builds.dev` and the per-user install folder.
  Changing them strands existing installs.
- **The repository's address**, `n8watkins/traybay`: installed copies read their feed from it.

## What it depends on outside this repository

| What | Used for |
| --- | --- |
| [`n8watkins/native-kit`](https://github.com/n8watkins/native-kit), crate `n8-update`, pinned by tag in `native/Cargo.toml` | The updater. |
| The update signer (an npm package pinned in `package.json`) | Signing installers. |
| [release-kit](https://github.com/n8watkins/release-kit) | Releases, commit checks, auto-merge, security scan. |
| GitHub Actions and Releases | CI, the approval, the installer and the update feeds. |
| Cloudflare R2 bucket `n8builds-demos` (GitHub environment `demo-publish`) | The web demo's files. |
| [n8builds.dev](https://n8builds.dev) | The page that shows the web demo. |
| [Slint](https://slint.dev) and its royalty-free license | The window; the license needs the badge in the README ([THIRD-PARTY-NOTICES.md](../THIRD-PARTY-NOTICES.md)). |

## When something breaks

- **CI fails on a dependency update:** read the failing job; leave the pull request open until it is understood.
  A failing golden image uploads the difference as an artifact.
- **A Dependabot pull request does not merge:** its label and comment say why.
- **A release run fails:** use "Re-run failed jobs", or "Run workflow" on App release with the tag.
  If only the Release workflow failed, see "What the tag does" in [RELEASING.md](../RELEASING.md).
  Never move or re-push a tag.
- **Signing fails, or an approval came too late:** see [RELEASE-APPROVAL.md](RELEASE-APPROVAL.md).
- **The web demo is old:** run "Web demo release" on the release's tag.
- **An installed copy does not update:** open the log from Traybay's window, and check that the latest release has the installer, its `.sig` and `traybay-windows.json`.
  The installer writes `%TEMP%\Traybay setup.log`.

## Not built yet

- **Dependency checks and opt-in setup.**
  Contract 3 lets a manifest name the checks an app needs (`requires`, section 3.6) and has a `needs-setup` state, but the host runs no checks and sets nothing up.
  This was the unfinished part of phase 5; self-update, the rest of that phase, is done.
- **macOS and Linux** are not planned (D53).
