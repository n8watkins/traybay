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
- `native/scripts/check-release.mjs`, run by CI's Native job, fails when a job in `app-release.yml` or `rc.yml` names the key without the environment.

`STABLE_GO` added nothing once the approval exists: anyone who can push could set it, and a word for one minor opened every patch of it.
The approval is per release, and only the owner can give it.
Trying a release candidate over his own copy before he approves a stable release stays the rule.

## What the owner sees

1. A release tag (from `npm run release -- --push`) publishes the GitHub Release with its notes (release-kit's Release workflow), then App release builds the installer; or a real Release candidate run builds the candidate.
2. The run then pauses at "Sign with the updater key", shown as "Waiting", and GitHub emails the owner (and notifies the GitHub mobile app).
3. He opens the run (the link in the email, or Actions, App release or Release candidate, that run), clicks **Review deployments**, ticks `release`, and clicks **Approve and deploy**.
   One approval covers the run: it signs, writes the feed and publishes.
   **Reject** stops the run with nothing signed or published.
4. An approval that never comes leaves the run waiting for up to 30 days, then it fails; nothing is signed, and "Re-run failed jobs" asks again.
   Until App release publishes, the GitHub Release has its notes but no installer, and installed copies find no feed on it (404) and simply do not update.
   "Re-run failed jobs" after a failed publish reuses the signature and does not ask again; re-running the signing job asks again.

A dry run (`dry_run` on) signs with a throwaway key and waits for no one.

## Setting it up (the owner, once)

These steps need the owner's own hands: agents are not allowed to change environments or move the key.

1. Create the environment `release` with the owner as required reviewer, no admin bypass, and a custom deployment rule for the branch `main`.
2. Put the key and its password into the environment from `pass`, then check they are listed there.
3. Only then delete the two repository secrets of the same names, so no other workflow can read the key.

The exact commands are in the pull request that added this page ("ci(release): stable releases wait for the owner's approval in GitHub").
Until step 3, the signing jobs read the repository secrets (an environment's job sees both), so releases keep working while the key is moved.
