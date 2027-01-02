# Releasing

How a version of taktsim reaches crates.io and the releases page (ADR-0031 §4,
ADR-0032, ADR-0048), and its container image GitHub's registry (ADR-0059). No
token and no publishing touch your machine: apart from pushing the tag with
`git`, every step is in a browser (or with `gh` signed in as you, if you
prefer). One workflow on GitHub, `publish.yml`, publishes all three, and only
after you approve it, once.

Each release publishes the ten crates `taktsim-units`, `-core`, `-stats`,
`-calibrate`, `-model`, `-trace`, `-components`, `-adapters`, `-run` and `-cli`
at the tag's version, and the placeholder crate `taktsim` (`packaging/taktsim/`), which
reserves the project's name. `taktsim-adapters` is published from 0.2.0 on, since
`taktsim compare` reads measured data with it (ADR-0036 §2); 0.1.0 published
eight crates, without `taktsim-adapters` and `taktsim-calibrate`. From 0.2.0 on
it was nine, and from 0.6.0 on it is ten: `taktsim-calibrate` is new, the search
of `taktsim calibrate` (ADR-0073 §7). That is nine library crates and
`taktsim-cli`. The placeholder stays at 0.0.0, so it is published once, with
0.1.0, and every later run skips it.

Only `taktsim-cli` is meant to be installed. The nine library crates are its
internal parts, published because `cargo install taktsim-cli` needs them; their
READMEs, descriptions and crate docs say that their API may change in any
release before 1.0 (owner, 2026-12-08).

**0.2.0 needed the token once more**, because `taktsim-adapters` was new on
crates.io: see [Once, for 0.2.0](#once-for-020-the-new-crate-taktsim-adapters).
**0.6.0 needs it once more** for `taktsim-calibrate`, done the same way: read 0.6.0 for 0.2.0 and
`taktsim-calibrate` for `taktsim-adapters`. Nine crates exist already then, and the new one comes
after `taktsim-stats`.

## Once, before 0.1.0

### 1. The GitHub environment `crates-io`

On GitHub, in the repository `taktsim/taktsim`:

1. **Settings → Environments → New environment.** Name: `crates-io`. Click
   **Configure environment**.
2. Under **Deployment protection rules**, tick **Required reviewers** and add
   yourself. Leave **Prevent self-review** unticked: you start the run and
   approve it yourself. Click **Save protection rules**.
3. Untick **Allow administrators to bypass configured protection rules**, so the
   rules hold for admins too.
4. Under **Deployment branches and tags**, choose **Selected branches and tags**,
   then **Add deployment branch or tag rule**: **Ref type: Tag**, **Name
   pattern: `v*`**. Click **Add rule**.
5. Check that the rule is on: open **Settings → Environments → crates-io**
   again. Under **Deployment protection rules**, **Required reviewers** is
   ticked with your name below it, and **Allow administrators to bypass** is
   unticked. Look again before each release; without this rule the publish
   job starts without asking you.

### 2. The crates.io token, for 0.1.0 (and once more for 0.2.0, below)

crates.io lets trusted publishing (no token at all) only publish a crate that
already exists, so the first version needs a token. It lives only in the
environment above, for a week at most.

On crates.io, signed in with GitHub:

1. **Account Settings**: check that your email address is verified. crates.io
   refuses to publish without one.
2. **Account Settings → API Tokens → New Token.**
   - Name: `taktsim 0.1.0 from GitHub`.
   - Expiration: the shortest that covers the release; a custom date one week
     ahead.
   - Scopes: tick **publish-new** and **publish-update**, nothing else.
   - Crates: add the pattern `taktsim*`.
3. Click **Generate Token** and copy it. crates.io shows it only once.

### 3. The token as the environment's secret

On GitHub: **Settings → Environments → crates-io → Environment secrets → Add
environment secret.** Name: `CRATES_IO_TOKEN`. Value: the token. Click **Add
secret**. Do not add it as a repository secret: then any workflow on any branch
could read it.

### 4. Only you create release tags (required)

On GitHub: **Settings → Rules → Rulesets → New ruleset → New tag ruleset.**
Name: `release tags`. Enforcement status: **Active**. Under **Bypass list**,
add **Repository admin**. Under **Target tags**, **Add target → Include by
pattern**: `v*`. Under **Rules**, tick **Restrict creations**, **Restrict
updates** and **Restrict deletions**. Click **Create**.

What it protects against: the environment accepts any tag `v*`, and the checks
that run before your approval (the tag is on `main`, the versions match) are
written in the tagged commit's own `publish.yml`. Without this ruleset, anyone
who can push to the repository, an agent or the bot included, could tag a
commit outside `main` whose `publish.yml` skips those checks, start it, and
reach your approval prompt; your judgement there would be the only barrier.
With it, a tag `v*` can only come from you.

## Each release

1. **The release pull request** sets every crate to the new version (ADR-0031
   §7) and `REHEARSED_TAG` in `release.yml` to its tag, holds the release notes in
   `docs/release-notes/<version>.md`, and merges.
   For 0.1.0 that was PR #97; for 0.2.0, PR #170; for 0.2.1,
   PR #190; for 0.3.0, PR #229, and then
   PR #234, which took the macOS build out before 0.3.0 was published; for 0.3.1,
   PR #242; for 0.4.0, PR #312; for 0.5.0, PR #348.
   Many snapshots hold the version, or an id that depends on it: regenerate them for the
   whole workspace, not for one crate, and check that nothing else in them changes.
2. **Tag its last commit on `main`.** Never tag `origin/main` itself:
   another pull request may have merged since, and its changes would go into
   the release without any check saying so. Do not copy the commit from the
   pull request's page either: merging gives it a new SHA on `main`. In a
   terminal, ask for the SHA, for 0.5.0 of PR #348:

   ```sh
   git fetch origin
   gh pr view 348 --json mergeCommit -q .mergeCommit.oid
   ```

   Look at that commit with `git show --stat <sha>`: it is the release pull
   request's last one. Then check that its CI run on `main` is green: pull
   requests do not run the Windows tests, so this run is the only
   one that did.

   ```sh
   gh run list --workflow ci.yml --branch main --commit <sha>
   ```

   It must say `completed success`, and on its page the jobs `test` and `readme`
   for Windows must have run. If it is still running, wait; if it
   failed, do not tag: the issue "CI failed on main" says what went wrong. Then
   tag it:

   ```sh
   git tag v0.5.0 <sha>
   git push origin v0.5.0
   ```

   A tag needs no token and publishes nothing. It must point at a commit on
   `main` that already has `publish.yml`, since a run uses the workflow as it is
   at the tag.
3. **Wait for the release rehearsal.** The tag starts the workflow `release`
   (**Actions → release**). When it is green, a draft release with the
   changelog, the benchmark report and, from 0.2.0, the downloads of the
   program and `SHA256SUMS` appears under **Releases**. **Check it now**: the
   approval in step 5 also makes it public.
   [What to check on the draft](#what-to-check-on-the-draft).
4. **Start the publishing workflow, yourself, in your browser.** First check
   the environment's rule: `gh api repos/taktsim/taktsim/environments/crates-io`
   shows `can_admins_bypass` as `false` and you under `required_reviewers`.
   Then **Actions →
   publish → Run workflow.** Under **Use workflow from**, pick **Tags →
   v0.5.0**. For **auth**, pick **token** for 0.1.0 and 0.2.0, each of which
   adds new crates, and **trusted** (the default) for every other release.
   Click **Run workflow**.

   The run's page then names you as the one who triggered it, which step 5
   checks. A terminal works too, if `gh` there is signed in as you
   (`gh auth status` shows your account):
   `gh workflow run publish.yml --ref v0.5.0 -f auth=trusted`. Do not type it in
   an agent's session: there `gh` is signed in as the project's bot, and the
   page names `taktsim-bot` instead of you. If that happens, cancel the run
   (**Cancel workflow** on its page) and start it again in your browser. Before
   you approve, that costs nothing.
5. **Approve it, if it is yours.** First, without any token, the `image` jobs
   build the container image from the Linux programs that the release run tested
   and run every reference model in it on x86-64 and ARM64. Then the job
   `verify` checks that the tag is on `main` and matches every crate's version,
   that the guard passes, with **trusted** that every crate already exists, and
   builds every package. Then the job `publish` waits: the run's page shows
   **Waiting for review** and a **Review deployments** button. If instead the
   job `publish` starts by itself, the environment has no required reviewers:
   click **Cancel workflow** at once and fix the rule (step 5 of [The GitHub
   environment](#1-the-github-environment-crates-io)). The crates it published
   before you cancelled stay on crates.io; crates.io cannot take a version
   back, only yank it.

   **This one approval publishes everything**: the crates, then the draft
   release, then the container image. Before you approve, check on the run's page:
   - you started this run yourself, just now: the page names you as the one
     who triggered it, not `taktsim-bot` or anyone else;
   - it runs on the tag you pushed (`v0.5.0`), and its commit is the one you
     tagged on `main`;
   - you have checked the draft (step 3).

   If so, click **Review deployments**, tick **crates-io**, then **Approve and
   deploy**. If anything differs, or you did not start it, click **Reject**
   instead and find out who did. If the page names `taktsim-bot` only because
   you typed the command in an agent's session, click **Reject** too and start
   the run again in your browser (step 4).
6. **Watch it publish.** It publishes one crate at a time. crates.io lets an
   account create only a few new crates at once, then about one every ten
   minutes, so 0.1.0, with nine new crates, can take 40 minutes or more (0.2.0
   has one new crate, so no wait); the job waits by itself, up to an hour in all. Its summary lists each crate as
   published, already on crates.io, uploaded but not yet in the index, or not
   published. If it fails, fix the cause and run it again the same way: it
   skips what is already on crates.io. With **trusted**, the token lasts 30
   minutes, so a run that waits long on crates.io's limits can fail on
   authentication; that is safe, run it again.
7. **Let it finish.** After the crates, the job `release` makes the draft
   public if its files are still the ones the release run tested, `image`
   copies the checked image to `ghcr.io/taktsim/taktsim:<version>`, and
   `confirm` checks that anyone can get both. If one of these three fails, the
   crates are out and stay out. Fix the cause and click **Re-run failed jobs**
   on the run's page, within 30 days; it does not publish anything twice. Do not
   start a new run once the image is out: it stops at the first job and says so.

8. **Move the playable page to the new version.** In the pull request that records the
   release as published, put the line of `taktsim-<version>-x86_64-unknown-linux-gnu.tar.gz`
   from the release's `SHA256SUMS` into `website/playable-line.sha256`. The site then
   makes [the line that plays in the browser](https://taktsim.github.io/taktsim/play/toaster-line.html)
   with that version. Until then it stays at the version before, and nothing breaks.
   `--at` in `ci/playable-line.sh` is the moment that step 18 of `docs/try-it-more.md` names
   in that version: 131 minutes in 0.5.0, 135 after it, when the line's early handover came in.
   Keep the release it names, and its tag: without them the site cannot be built.

### The release notes

`docs/release-notes/<version>.md` says what a user has to know: what to do before
updating, what is new, what is fixed, and the known limits. The first line is
`# taktsim <version>`, and a blank line follows. Write each paragraph on one line: GitHub
shows a line break in a release's notes as one. Links are whole addresses.

The release rehearsal puts the notes above the changelog, and a final release without
them fails. On the release pull request, the summary of its job `changelog` shows the
draft's text as it will be.

### What to check on the draft

Only you and others with write access see a draft. Before you start the
publishing workflow (step 4), on **Releases →** the draft:

1. **The title and the notes:** `taktsim v0.5.0`, then the release notes as you
   read them in the release pull request, a line, and the changelog of this
   version: one heading `## 0.5.0`, and no earlier version below it.
   (A final release after a pre-release tag, such as `v1.0.0` after
   `v1.0.0-rc.1`, lists only the commits since the pre-release.)
   For a pre-release tag, tick **Set as a pre-release** on the draft.
2. **The files** (under **Assets**): exactly these five (0.2.0 and 0.2.1
   have a sixth, for macOS), with the tag's version in each archive's name (ADR-0048):
   - `benchmark-report.md`
   - `SHA256SUMS`
   - `taktsim-0.5.0-aarch64-unknown-linux-gnu.tar.gz`
   - `taktsim-0.5.0-x86_64-pc-windows-msvc.zip`
   - `taktsim-0.5.0-x86_64-unknown-linux-gnu.tar.gz`

   GitHub adds the two source archives (**Source code**) by itself.
3. **The benchmark report's "Downloads" section:** one line per archive, each
   with **29 of 29** reference models (or as many as `benchmarks/models/` holds)
   giving the golden hashes, and what each needs: glibc 2.28 at most on Linux,
   no Visual C++ runtime on Windows. The SHA-256 on each
   line is the one in `SHA256SUMS`.
4. **One download, by hand** (a few minutes; recommended for 0.2.0, the first
   release with downloads): download the archive for your own computer and
   `SHA256SUMS`, and follow [Install](install.md) from step 2: the check says
   `OK`, the first-run steps work as written, and `taktsim --version` prints
   `taktsim 0.5.0`. This is the one thing CI cannot check: GitHub's runners do
   not put the download mark on files, so the Windows warning appears
   only on a real computer.

If anything is wrong, publish nothing: delete the draft (**Delete** on its
page) and have the cause fixed through a pull request. If you have not started
the publishing workflow yet (step 4), you can then delete the tag (`git push
origin :v0.5.0`, which the tag ruleset lets only you do) and tag the fixed
commit on `main` again; otherwise the fix becomes the next patch version. Tag
again only if nothing that does not belong in this version has merged in
between: the tag takes everything on `main` up to its commit, and
`publish.yml` refuses a commit that is not on `main`.

## The container image

`publish.yml` publishes the image `ghcr.io/taktsim/taktsim:<version>`, for Linux
on x86-64 and ARM64, from the Linux programs of the release (ADR-0059), as part of
[each release](#each-release). There is nothing to start or approve for it alone, and
no token or password is stored anywhere.

**This protects less than the crates' approval.** GitHub's registry takes an image from any
workflow of this repository, so whoever can push a branch, the agents and the bot
included, could publish, replace or delete one with a workflow of their own, without asking
you (ADR-0059 §5, your decision). A replaced image keeps its version and gets another
digest (`sha256:…`). To check one, compare the digest on the [package's
page](https://github.com/orgs/taktsim/packages) with the one in the summary of the run you
approved. If it differs, or a version appears that you did not approve, delete it there and
find out who pushed it.

To try it on a Mac, follow [Install, with Docker](install.md#with-docker) once: no
machine of ours checks that part.

The workflow never replaces a version: it refuses one that has an image.
If an image is bad, delete that version on the package's page, and publish the fix as the next version.

The images of 0.3.0 and 0.3.1 came from a workflow of their own, `publish-image.yml`, with
its own environment `ghcr`. Nothing uses that environment any more; you can delete it
(**Settings → Environments**).

## Once, after 0.1.0: trusted publishing, then no token

For each of the nine crates (`taktsim-units`, `taktsim-core`, `taktsim-stats`,
`taktsim-model`, `taktsim-trace`, `taktsim-components`, `taktsim-run`,
`taktsim-cli`, `taktsim`), on crates.io: open the crate's page → **Settings →
Trusted Publishing → Add** → **GitHub**, and fill in:

- Repository owner: `taktsim`
- Repository name: `taktsim`
- Workflow filename: `publish.yml`
- Environment: `crates-io`

Fill in the environment: without it, any job of `publish.yml` on any branch or
tag could get a token, not only the approved one.

Then delete the token, in both places:

1. crates.io: **Account Settings → API Tokens →** the token **→ Revoke**.
2. GitHub: **Settings → Environments → crates-io →** `CRATES_IO_TOKEN` **→
   delete**.

From then on, each run gets a token from crates.io that lasts 30 minutes and is
revoked when the job ends; start later releases with **auth: trusted**.

A release that adds a crate which does not exist on crates.io yet cannot use
trusted publishing for it: `verify` stops before asking you, saying "this crate
is new on crates.io ... run with auth=token". 0.2.0 is such a release (below), and
0.6.0. After 0.6.0, `taktsim-calibrate` needs its trusted publisher, set up as
above, or the next release with **trusted** cannot publish it. Any later one is done the same way, with its new crate's name.

## Once, for 0.2.0: the new crate `taktsim-adapters`

crates.io's trusted publishing can only publish a crate that already exists, and
`taktsim-adapters` is published for the first time with 0.2.0. So 0.2.0 is
published with a token, as 0.1.0 was; afterwards the new crate gets its trusted
publisher, the token is deleted, and from 0.2.1 on every release is **trusted**
again. If you start 0.2.0 with **trusted** by mistake, nothing is published:
`verify` stops before asking you, saying that `taktsim-adapters` is new.

**Before you start the run** (step 4 of [Each release](#each-release)):

1. On crates.io, signed in with GitHub: **Account Settings → API Tokens → New
   Token.**
   - Name: `taktsim 0.2.0 from GitHub`.
   - Expiration: the shortest that covers the release; a custom date one week
     ahead at most.
   - Scopes: tick **publish-new** and **publish-update**, nothing else.
     **publish-new** alone is not enough: with **auth: token** the workflow
     publishes every crate with this token, and the eight that already exist
     need **publish-update** for their 0.2.0.
   - Crates: add the pattern `taktsim-*`.

   Click **Generate Token** and copy it; crates.io shows it only once.

   **Do not tick "trusted publishing only"** on any crate's **Settings → Trusted
   Publishing** page before this run: a crate with it refuses every token, so the
   run fails on that crate. Tick it, if you want it, after 0.2.0 is published.
2. On GitHub: **Settings → Environments → crates-io → Environment secrets → Add
   environment secret.** Name: `CRATES_IO_TOKEN`. Value: the token. Not as a
   repository secret.

**The run:** as in [Each release](#each-release), on the tag
`v0.2.0`, with **auth: token**, started in your browser (or with
`gh workflow run publish.yml --ref v0.2.0 -f auth=token` in a terminal where
`gh` is signed in as you, not in an agent's session). Before you are asked,
`verify` checks the tag, the versions and every package (the existence check is
for **trusted** only); the job `publish` then skips the placeholder `taktsim`,
already on crates.io at 0.0.0, and publishes the nine crates in order, with
`taktsim-adapters` after `taktsim-components` and before `taktsim-run`, which
needs it.

**Right after it is green:**

1. Delete the token, in both places: crates.io, **Account Settings → API Tokens
   →** the token **→ Revoke**; GitHub, **Settings → Environments → crates-io →**
   `CRATES_IO_TOKEN` **→ delete**.
2. Give `taktsim-adapters` its trusted publisher: on crates.io, the crate's page
   → **Settings → Trusted Publishing → Add** → **GitHub**, with the same four
   values as the others (owner `taktsim`, repository `taktsim`, workflow
   `publish.yml`, environment `crates-io`).
3. If the other eight crates do not have their trusted publisher yet ([Once,
   after 0.1.0](#once-after-010-trusted-publishing-then-no-token)), add it now
   too; otherwise the next release, with **trusted**, fails on them.

**How 0.2.0 went, on 2026-12-20:**

1. The release pull request #170 merged at 17:09 UTC; the tag `v0.2.0` points
   at its last commit, `b093d17`, on `main`.
2. The tag's `release` run
   ([50654870206](https://github.com/taktsim/taktsim/actions/runs/50654870206))
   was green at 17:16 and drafted the release with the six files.
3. The draft's notes held 0.2.0's changelog and, below it, all of 0.1.0's again.
   The owner cut them to 0.2.0's by hand before publishing. Since then the notes
   hold only the version released.
4. The `publish` run
   ([50659209806](https://github.com/taktsim/taktsim/actions/runs/50659209806)),
   with **auth: token**, was started with `gh` from inside an agent's session,
   so its page named `taktsim-bot` as the one who triggered it. Since then
   step 4 says to start it in the browser.
5. GitHub recorded no approval for that run. The job `publish` started four
   seconds after `verify` ended, and the `crates-io` deployment went from
   waiting to queued within a second. 0.1.0's run
   ([47645512792](https://github.com/taktsim/taktsim/actions/runs/47645512792))
   shows the same: no approval recorded, and `publish` started four seconds
   after `verify`. So check the environment's rule before the next release
   (step 5 of [The GitHub environment](#1-the-github-environment-crates-io)).
6. The run was green at 17:52: the nine crates are on crates.io at 0.2.0,
   `taktsim-adapters` for the first time; the placeholder `taktsim` stayed at
   0.0.0.
7. The release was published at 17:57.
8. The owner reports that the token is revoked, on crates.io and on GitHub, and
   that `taktsim-adapters` has its trusted publisher.

**How 0.2.1 went, on 2026-12-21:**

1. The release pull request #190 merged at 21:25 UTC; the tag `v0.2.1` points
   at its last commit, `875427e`, on `main`.
2. The tag's `release` run
   ([50903096671](https://github.com/taktsim/taktsim/actions/runs/50903096671))
   failed at first: GitHub had no macOS machine free for two of its jobs. The
   failed jobs were run again (**Re-run failed jobs** on the run's page), and it
   was green at 21:59, with the six files on the draft and only 0.2.1's notes.
3. The `publish` run
   ([50909508819](https://github.com/taktsim/taktsim/actions/runs/50909508819)),
   the first with **auth: trusted** for all nine crates, was started by the
   owner in the browser. It waited for the review, and GitHub recorded the
   owner's approval, the first one recorded. It was green at 22:07: the nine
   crates are on crates.io at 0.2.1.
4. The release was published at 22:08.

**How 0.3.0 went, on 2026-12-22:**

1. The release pull request #229 merged at 20:08 UTC, and its last commit was
   tagged. Two macOS jobs of the tag's `release` run never got a machine.
2. The owner then dropped macOS and removed the tag. No draft existed, and
   nothing was published. #234 merged at 21:12; the tag `v0.3.0` points at its
   last commit, `c1851e9`, on `main`.
3. The new tag's `release` run
   ([51176417610](https://github.com/taktsim/taktsim/actions/runs/51176417610))
   was green after six minutes, with the five files on the draft and only 0.3.0's
   notes.
4. The `publish` run
   ([51180647492](https://github.com/taktsim/taktsim/actions/runs/51180647492)),
   with **auth: trusted**, was started by the owner in the browser, and GitHub
   recorded the owner's approval. It was green at 22:10: the nine crates are on
   crates.io at 0.3.0.
5. The release was published at 22:11.

**How 0.3.1 went, on 2026-12-23:**

1. The release pull request #242 merged at 06:28 UTC. Its commit on `main`,
   `f135a68`, was green, Windows included, and was tagged.
2. The tag's `release` run
   ([51269169657](https://github.com/taktsim/taktsim/actions/runs/51269169657))
   was green after seven minutes, with the five files on the draft and only
   0.3.1's notes.
3. The `publish` run
   ([51270538359](https://github.com/taktsim/taktsim/actions/runs/51270538359)),
   with **auth: trusted**, had the owner's approval and was green at 06:57: the
   nine crates are on crates.io at 0.3.1. The release was published at 06:58.
4. The `publish-image` run
   ([51271177357](https://github.com/taktsim/taktsim/actions/runs/51271177357)),
   approved by the owner, was green at 07:25. The image, pulled without signing
   in, printed `taktsim 0.3.1`.

**How 0.4.0 went, on 2026-12-25:**

1. The release pull request #312 merged at 21:59 UTC. Its commit on `main`,
   `9b72b2c`, was green, Windows included, and was tagged.
2. The tag's `release` run
   ([51856592817](https://github.com/taktsim/taktsim/actions/runs/51856592817))
   was green after nine minutes, with the five files on the draft and only
   0.4.0's notes. The written notes were put above them by hand (issue #317).
3. The `publish` run
   ([51857975641](https://github.com/taktsim/taktsim/actions/runs/51857975641)),
   with **auth: trusted**, had the owner's approval and was green at 22:36,
   four minutes after its start. It was the first to publish everything after
   one approval: the nine crates are on crates.io at 0.4.0, then came the
   release and the image.

**How 0.5.0 went, on 2026-12-31:**

1. The release pull request #348 merged at 19:02 UTC. Its commit on `main`,
   `0b69a7a`, was green, Windows included, and was tagged.
2. The tag's `release` run
   ([53026250770](https://github.com/taktsim/taktsim/actions/runs/53026250770))
   was green after seven minutes. The draft had the five files, and for the first time the
   workflow put the written notes above the changelog itself (issue #317).
3. The `publish` run
   ([53027386747](https://github.com/taktsim/taktsim/actions/runs/53027386747)),
   with **auth: trusted**, had the owner's approval and was green at 19:46 UTC,
   four minutes after its start. The nine crates, the release and the image are
   out at 0.5.0; `cargo install` and the image were tried, and both print `taktsim 0.5.0`.

The pull request that adds such a record also raises the image's version in
[Install, with Docker](install.md#with-docker) and the crates' versions in
`fuzz/Cargo.lock`.
