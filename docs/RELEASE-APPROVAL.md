# The owner's approval of releases and release candidates

Every stable release (App release) and every published release candidate (Release candidate, `rc.yml`) waits for the owner's click in GitHub, and nothing else can sign an update.
This replaces the repository variable `STABLE_GO` (D49) and the owner's word given in chat: the word is now his approval of the run.

## How it works

- The updater key (`TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`) is a secret of the GitHub environment `release`, not of the repository.
  GitHub hands an environment's secrets only to a job that names the environment, and holds such a job until a required reviewer approves it.
- The environment's only required reviewer is the owner, admins cannot bypass it, and only the branch `main` may use it (both workflows publish only from main).
- One job per workflow names it: "Sign with the updater key" (`sign-real`) in `app-release.yml` and in `rc.yml`.
  The build runs first, so the owner approves an installer that is already built and checked.
- A workflow that does not name the environment cannot read the key, so it fails at signing instead of signing: an old workflow file on another branch, a workflow added on a branch, or one that forgets the environment.
  A branch other than main that names the environment is refused by GitHub's deployment rule.
- The first job of a real run (`check`) refuses to go on unless the environment exists with those rules (`scripts/release-environment.sh`): GitHub would otherwise make an environment with no rules the first time a job named it.
- `native/scripts/check-release.mjs`, run by CI's Native job, fails when a job in any workflow names the key (in any case) without the environment, and when any workflow names it outside a job or reaches it another way (`secrets[...]`, `toJSON(secrets)`, `secrets: inherit`).

`STABLE_GO` added nothing once the approval exists: anyone who can push could set it, and a word for one minor opened every patch of it.
The approval is per release, and only the owner can give it.
Trying a release candidate over his own copy before he approves a stable release stays the rule.

## What the owner sees

1. A release tag (from `npm run release -- --push`) publishes the GitHub Release with its notes (release-kit's Release workflow), then App release builds the installer; or a real Release candidate run builds the candidate.
2. The run then pauses at "Sign with the updater key", shown as "Waiting", and GitHub emails the owner (and notifies the GitHub mobile app).
3. Before approving, he checks what he is approving, on the run's page and in the "A published release" or "The inputs" step: the tag or candidate version, and the commit that was built, which must be the one he expects on main.
   App release builds the tag's commit and Release candidate the commit it was given; after the click the key signs whatever that build produced, so an approval is for this version from this commit, not for "a release".
4. He clicks **Review deployments**, ticks `release`, and clicks **Approve and deploy**.
   One approval covers the run: it signs, writes the feed, publishes, and then starts the web demo's release (D75).
   **Reject** stops the run with nothing signed or published.
5. An approval that never comes leaves the run waiting for up to 30 days, then it fails; nothing is signed, and "Re-run failed jobs" asks again.
   The built installer the signing job uses is kept 30 days, so an approval within that window always finds it.
   An approval later than that (after a re-run that asks again) finds it gone and fails without signing anything: run App release again with the tag ("Run workflow"), or start a new candidate.
   "Re-run failed jobs" after a failed publish reuses the signature and does not ask again; re-running the signing job asks again.

A dry run (`dry_run` on) signs with a throwaway key and waits for no one.

## The GitHub Release before the click

release-kit's Release workflow, which the tag starts, publishes a GitHub Release with the notes only, and GitHub marks it "latest", before App release asks for the approval.
Until the owner approves, `releases/latest/download/traybay-windows.json` and `latest.json` therefore return 404.
Installed native copies treat that as "no update", so nothing is stranded: they keep their version and update once the approved run uploads the feed.
If he rejects the run, he should delete that GitHub Release (or mark it a pre-release), so "latest" goes back to the previous release and its feed.

Follow-up for release-kit: create the release as a draft, or not as latest, and let App release mark it latest after the feed checks pass, so "latest" never points at a release without a feed.

## Setting it up (the owner, once)

These steps need the owner's own hands: agents are not allowed to change environments or move the key.

1. Create the environment `release` with the owner as its only required reviewer (no other user, no team), "Prevent self-review" off (he starts the runs he approves), no admin bypass, and a custom deployment rule for the branch `main` only.
   `scripts/release-environment.sh` refuses anything else.
2. Put the key and its password into the environment from `pass`, then check they are listed there.
3. Only then delete the two repository secrets of the same names, so no other workflow can read the key.

The exact commands are in the pull request that added this page ("ci(release): stable releases wait for the owner's approval in GitHub").
Until step 3, the signing jobs read the repository secrets (an environment's job sees both), so releases keep working while the key is moved.
