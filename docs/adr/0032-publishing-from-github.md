# ADR-0032: Publishing from GitHub

- Status: accepted (2026-12-06, PR #98); question 1 by the owner, explicitly, the rest by review;
  condensed 2026-12-21
- Amended 2026-12-23: after the crates, `publish.yml` also publishes the GitHub release and the
  container image, under the same approval (owner, PRs #244 and #245); §1, §2, §7
- Changed since by ADR-0036 (nine crates, with `taktsim-adapters`) and ADR-0073 (ten, from v0.6, with
  `taktsim-calibrate`); the text below is what holds now
- Full text, with the guard's every condition:
  `git show c6c70f4:docs/adr/0032-publishing-from-github.md`
- What the owner clicks: [Releasing](../releasing.md)

Code and other records cite the section numbers, so they stay as they were.

## Context

The owner does not want publishing on their own machine (2026-12-06). So GitHub publishes, and
only when the owner starts and approves it. crates.io offers *trusted publishing*, where a job
gets a 30-minute token and no secret is stored, but the first version of a crate needs an API
token.

## Decision

### 1. The workflow

`publish.yml`, started by hand on a tag, with `auth` as `trusted` (the default) or `token`.

1. **verify**, without any token: the run is on a tag `v*` whose commit is on `main`; the version
   is that of every crate; the crates are exactly those marked to publish; with `trusted`, each
   already exists on crates.io; the guard and the dry run pass.
   Before it, two jobs build the container image and check it (ADR-0059 §4), and stop if the
   environment `crates-io` has no required reviewer or lets administrators bypass it.
2. **publish**, in the environment `crates-io`, which waits for the owner. One crate at a time in
   dependency order, skipping versions already there, so a failed run is simply run again. On
   HTTP 429 it waits as told, up to 60 minutes in all.
3. **release**, only after it: makes the draft release public if its files are the ones that the
   tag's release run tested. Then **image** and **confirm** (ADR-0059 §4).

**The approval of publish covers 3 as well.** These jobs have no environment, since each job in one
asks again. If one fails, re-running the failed jobs goes on from there.

**The publish job runs as little as possible**, because any step in it could reach the token: the
checkout, the auth action, `cargo metadata --no-deps`, `cargo publish --locked --no-verify`,
`curl` and `jq`. No cache, no git command, no script from `ci/`. `--no-verify` because verifying
runs the build scripts of dependencies; the verify job has already built every package.

### 2. The guard

`ci/release-guard.sh` forbids publishing in every workflow and CI script except `publish.yml`,
and there it requires:

- `workflow_dispatch` as the only trigger, and read-only permissions at the top;
- a publishing job only in the environment `crates-io`, on a tag `v*`, after `verify`, on a
  GitHub-hosted Ubuntu runner, with `contents: read` and `id-token: write` and nothing more;
- a job `verify` that publishes nothing and checks that the commit is on `main`, runs the dry run
  and the guard itself;
- only the steps of §1, every action pinned by commit SHA, and no secret but `CRATES_IO_TOKEN`;
- a form it can read: a structure it does not recognise fails.

The jobs `release` and `image` write to GitHub after the crates are out. They must be word for
word the text in `ci/publish-jobs.sh`, and the job `publish` they need must start with the fixed
keys there, its environment among them; neither has the crates' token. No other job may write
anything, and the workflow's own environment variables are limited to the five it uses. A comment
that GitHub or YAML could read as more than a comment fails, anywhere in the file.

It matches text, so it is a second line of defence. **It does not catch another program that a
step starts**, such as `curl … | sh`. Review does: every change to `publish.yml` is a
`gate-change` pull request that the owner approves.

### 3. The environment

Set up by the owner on GitHub: themselves as required reviewer, deployment from tags `v*` only,
and **a tag ruleset that lets only repository admins create, move or delete tags `v*`**. The
ruleset is required: the checks of `verify` live in the tagged commit's own `publish.yml`, so
without it anyone with write access could tag a commit that drops them.

### 4. The first version: an API token

Scopes `publish-new` and `publish-update`, crates `taktsim*`, at most seven days, stored only as
the environment secret `CRATES_IO_TOKEN`. A crate that is new later needs one again.

### 5. Later: trusted publishing

Each crate on crates.io names this repository, `publish.yml` and the environment `crates-io`.
Then the token is revoked and the secret deleted. Naming the environment matters: without it, any
job of `publish.yml` on any ref would get a token.

### 6. The name `taktsim`

A placeholder crate, version 0.0.0, in `packaging/taktsim/`, a workspace of its own. It says what
it is and what it will become, because crates.io forbids crates that only reserve a name. The
crate that gathers the others will be its first real version.

### 7. The order of a release

The release pull request merges; the owner pushes the tag on its merge commit; the release
workflow rehearses again and drafts the release; the owner checks the draft, starts `publish.yml`
on the tag and approves it, which publishes the crates, the draft and the image, in that order:
what cannot be taken back goes first, so a failure there publishes nothing else.

## Security

- **Approve only a run you started yourself, just now, on the tag you pushed.** The run's page
  shows who started it and the commit.
- Someone with write access can start the workflow, but gets no token without that approval. Someone
  with the owner's account can publish; two-factor authentication is the defence.
- A published version can be yanked, never deleted.

## Question 1, answered by the owner (2026-12-06)

Yes: the crates are published from GitHub, never from the owner's machine. This changed their
earlier answer to question 1 of ADR-0031.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| An environment secret once, then trusted publishing | by hand | the owner declined |
| | a repository secret | any branch's workflow could read it |
| | keeping the environment secret | a long-lived token nobody needs |
| | trusted publishing only | cannot publish a new crate |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| The placeholder | a published version stays |
| The names `publish.yml` and `crates-io` | the owner edits every crate's entry on crates.io |
