# ADR-0032: Publishing from GitHub

- Status: accepted (2026-12-06, PR #98). Question 1 by the owner, explicitly: asked
  for on 2026-12-06 ("i dont want to put publishing stuff on my dev machine") and
  accepted by approving the pull request; the rest by review
- Date: 2026-12-06
- Blocks: the v0.1.0 release (ADR-0031 §4 and §7; roadmap, Next steps)
- Amends: ADR-0031 §4, §7 and question 1; spec §10 (releases)

## Context

ADR-0031 asked the owner how v0.1.0 is published (question 1). The answer, with
the recommendation, was: the owner publishes the eight crates by hand with their
own crates.io token, and no workflow holds a token. On 2026-12-06 the owner
changed it: "i dont want to put publishing stuff on my dev machine". Publishing
is the owner's (CLAUDE.md, Roles), so a workflow may publish only when the owner
starts it and approves it. The change loosens a gate (`ci/release-guard.sh`
forbids every publishing path today); the owner's request is the go-ahead for
that loosening, which is its own pull request (CLAUDE.md, CI gates).

What crates.io offers (its documentation on trusted publishing, read
2026-12-06):

- **Trusted publishing.** A GitHub Actions job asks crates.io for a token with
  `rust-lang/crates-io-auth-action`. The job needs `permissions: id-token: write`;
  GitHub signs a statement of which repository, workflow file and environment the
  job runs in, and crates.io answers with a token that lasts 30 minutes. The
  action's post step revokes it when the job ends. Each crate is configured on
  crates.io with the repository owner, the repository name, the workflow file
  name and, optionally, the environment.
- **The first version needs an API token.** "Your crate must already be
  published to crates.io (initial publish requires an API token)." None of the
  eight crates exists on crates.io yet.
- **New crates are rate-limited**: a burst of about five, then about one every
  ten minutes (not confirmed in the documentation). A refused upload answers HTTP
  429 with the time to try again.

## Options

| | Where the token lives | First version | Later versions |
| --- | --- | --- | --- |
| P1. By hand (ADR-0031's first answer) | the owner's machine | possible | possible |
| P2. GitHub, a repository secret | readable by any workflow run on any branch | possible | possible |
| P3. GitHub, an environment secret, kept | readable only by an approved job on a tag | possible | possible |
| **P4. GitHub, an environment secret for the first version, then trusted publishing** | as P3, then nowhere: a 30-minute token per run | possible | possible |
| P5. Trusted publishing only | nowhere | **impossible**: crates.io refuses it for a crate that does not exist | possible |

P1 is what the owner declined. P2 hands the token to anyone who can push a
branch and edit a workflow. P5 cannot publish 0.1.0. P3 keeps a long-lived
secret that P4 does not need after the first version.

**P4.** The token lives only in GitHub, behind the owner's approval, for the one
release that needs it, and is deleted once trusted publishing is configured.

## Decision

### 1. The workflow

`.github/workflows/publish.yml`, started by hand on a tag:
`gh workflow run publish.yml --ref v0.1.0 -f auth=token` for 0.1.0, and later
`gh workflow run publish.yml --ref v0.2.0` (the input `auth` defaults to
`trusted`). Two jobs:

1. **verify**, with no token and no environment, before the owner is asked: the
   run is on a tag `v*`; the tagged commit is on `main`; the tag's version is the
   version of every crate; the crates the workflow publishes are exactly those
   whose manifests say `publish = true` (ADR-0031 §5); with `auth: trusted`,
   every crate already exists on crates.io (a new crate needs `auth: token`,
   §4); `ci/release-guard.sh` passes; and `ci/publish-dry-run.sh`, the rehearsal
   of ADR-0031 §4, builds every package from its package alone. These checks
   live in the tagged commit's own `publish.yml`, so they catch mistakes, not
   an attacker who wrote that file (see Security).
2. **publish**, in the environment `crates-io`, which waits for the owner's
   approval. It takes the token: the auth action's for `auth: trusted`, the
   environment secret `CRATES_IO_TOKEN` for `auth: token`. Then, one crate at a
   time in ADR-0031's order (units, core, stats, model, trace, components, run,
   cli):
   - it asks `https://crates.io/api/v1/crates/<name>/<version>` whether the
     version is already there, with a User-Agent naming the project and its
     repository, as crates.io's crawler policy asks; if it is, it skips the crate.
     A rerun after a failure therefore publishes only what is missing;
   - otherwise `cargo publish --locked --no-verify -p <crate>`;
   - on HTTP 429 it waits the time crates.io names (ten minutes when it names
     none), and retries, until 60 minutes of waiting in all; then it fails,
     saying which crates were published and which were not.

   After the eight it publishes, under the same rules, the placeholder crate
   `taktsim` (§6).

**Why `--no-verify`.** Verifying a package builds it, which runs the build scripts
and procedural macros of its dependencies. In the publish job that process holds
the token in its environment, and any of them could read it. So the build happens
in the verify job, on another machine, without a token; the publish job only
packages and uploads, which runs no code from the dependencies. Both jobs check
out the same commit, and packaging it is the same both times.

**Why the publish job runs so little.** With `id-token: write`, any step of the
job, not only the publish step, can ask GitHub for the signed statement and
trade it for a crates.io token; in token mode, an earlier step could leave a
program behind that the publish step runs with the token. So the publish job
runs only the checkout (of the run's own commit, without keeping GitHub's
credentials), the auth action, `cargo metadata --no-deps` (reads the manifests;
builds and runs nothing) and `cargo publish --locked --no-verify`, with `curl`
and `jq` to ask crates.io what is there. It restores no cache: a cache restored
from another run could plant a binary that runs beside the token. It runs no
git command, so it publishes the commit that verify built. Every action is
pinned by commit SHA, as in the other workflows. The guard checks part of this
and review the rest (§2, "What the guard does not catch").

### 2. The guard

`ci/release-guard.sh` still forbids publishing in every workflow and CI script,
except in `.github/workflows/publish.yml`. There it requires, and fails if any is
missing:

- the only trigger is `workflow_dispatch`: no push, pull request, schedule or call
  from another workflow, and no `pull_request_target`;
- top-level permissions are exactly `contents: read`, and the only top-level
  keys are name, run-name, on, permissions, concurrency, env and jobs (so no
  `defaults` that could change how every step runs);
- a job that publishes (that mentions `cargo publish`, `CARGO_REGISTRY_TOKEN`, a
  secret, `id-token` or the auth action) runs in `environment: crates-io`, with
  `if: startsWith(github.ref, 'refs/tags/v')` and `needs: verify`, on a
  GitHub-hosted `ubuntu-*` runner (a self-hosted runner keeps state between
  jobs), with job permissions of `contents: read` and `id-token: write` only,
  and with no job keys beyond name, if, needs, environment, runs-on,
  timeout-minutes, permissions, concurrency, env and steps (so no container,
  services or reusable workflow);
- the steps of such a job (§1, "Why the publish job runs so little"):
  - actions only from `actions/checkout` and `rust-lang/crates-io-auth-action`,
    owner and repository both checked, so no cache action;
  - the checkout's only inputs are `persist-credentials: false` (required) and
    `fetch-depth`, so no `ref`, `repository` or `path`; the auth action has no
    input, so it asks crates.io and nothing else; and no variable anywhere in
    the file is named `INPUT_*`, which would reach an action as an input
    through `env:`;
  - no YAML flow collection (`{ … }` or `[ … ]` as a value, `needs: [verify]`
    included), so every key is on a line of its own;
  - cargo only as `cargo publish --locked --no-verify` and `cargo metadata
    --no-deps`, so no build, check, test, run, install, clippy, doc, bench,
    package or `publish --dry-run`;
  - no git command, so the job cannot fetch or check out another commit;
  - no script from `ci/`;
  - cargo and git are recognised after `;`, `&&`, `|`, `env` or `$(`, inside
    `bash -c '…'`, quoted (`"cargo"`) or by path (`~/.cargo/bin/cargo`);
- a job `verify`, which does not publish, has a line that runs `git merge-base
  --is-ancestor … origin/main` (as a command or in an `if`, not in an `echo` or
  a comment), and runs `ci/publish-dry-run.sh` and `ci/release-guard.sh`;
- nothing that publishes stands outside such a job (in the workflow's `env`, for
  example), so `id-token: write` is only on the publishing job;
- `CARGO_REGISTRY_TOKEN` is set from `secrets.CRATES_IO_TOKEN` or
  `steps.auth.outputs.token` (and the input that chooses between them), and no
  other secret is named, nor `secrets: inherit`;
- every action is pinned by a full commit SHA, and a line with `uses:` that the
  guard cannot read fails;
- anywhere in the file: no step written in flow style (`- { uses: … }`), no
  quoted key below the top level (`"uses":`, `"with":`), and no YAML anchors,
  aliases or merge keys, which would let a job take its keys from elsewhere.

It still matches text: a second line of defence, as ADR-0031 §4 says. The
structure it reads, it reads strictly: a trigger, top-level key, job, job key,
step, `uses:`, checkout input or permission written in a form it does not
recognise fails, so a rewrite it cannot read fails instead of passing. Its test,
`ci/release-guard-test.sh`, has 134 cases: the 20 of ADR-0031, a clean
publishing workflow and seven allowed variants, and at least one failing case
for each condition above. A pull request that changes
`publish.yml` runs the release workflow, whose first job is the guard.

**What the guard does not catch.** It knows actions, cargo, git, `ci/` scripts,
the checkout's inputs and the shape of the jobs. Any other program a `run:`
step starts passes it: `curl … | sh`, `pip install`, `npx`, `python3 x.py`,
`make`, `./something`, `bash -c` with anything but cargo or git, a cargo plugin
binary such as `cargo-binstall`, or a command built from variables. In the
publishing job these are caught by review, which is why every change to
`publish.yml` is a `gate-change` pull request that the owner approves
(CODEOWNERS) and an independent review reads.

### 3. The environment

The environment `crates-io` on GitHub is the first line of defence; the owner
creates it (their clicks are in `docs/releasing.md`):

- **required reviewer: the owner.** The publish job waits until the owner
  approves it in the run's page. Anyone with write access (agents included) can
  start the workflow; nothing publishes until the owner approves.
- **deployment branches and tags: tags matching `v*` only.** GitHub refuses the
  environment, and so its secret and its approval prompt, to a run on any branch,
  even one whose `publish.yml` was edited to drop the `if:`.
- **the secret `CRATES_IO_TOKEN`**, for the first version only (§4).

The owner also creates, once and before the first release, **a tag ruleset**
that lets only repository admins create, move or delete tags `v*`. It is
required, not optional: the environment accepts any tag `v*`, and the checks of
the verify job live in the tagged commit's own `publish.yml`. Without the
ruleset, anyone with write access (an agent or the bot included) could tag a
commit outside `main` whose `publish.yml` drops those checks, start it, and
reach the owner's approval prompt; only the owner's judgement there would stop
it. With it, a run can only come from a tag the owner pushed.

### 4. The first version: an API token

The owner creates a crates.io API token with only the scopes `publish-new` and
`publish-update`, the crate pattern `taktsim*`, and the shortest expiry that
covers the release (seven days), and stores it as the environment secret
`CRATES_IO_TOKEN`. It cannot yank, change owners, or touch any crate outside the
pattern. The owner dispatches the workflow with `auth: token` on the tag `v0.1.0`
and approves the publish job.

### 5. Later: trusted publishing

Once the nine crates exist (§6), the owner adds a trusted publisher to each on
crates.io (owner `taktsim`, repository `taktsim`, workflow `publish.yml`,
environment `crates-io`), then revokes the API token on crates.io and deletes the
secret on GitHub. From then on, no long-lived token exists anywhere; each run gets
one that lasts 30 minutes and is revoked when the job ends. Naming the environment
in the trusted publisher matters: without it, crates.io would accept a token from
any job of `publish.yml`, on any ref.

### 6. The name `taktsim`

ADR-0031 question 2 reserves `taktsim` itself, "for a later crate that gathers
them"; the owner asked on 2026-12-06 that it be prepared and published from GitHub
like the others. crates.io's usage policy forbids crates that "exist only to
reserve a name for a prolonged period of time ... without having any genuine
functionality, purpose, or significant development activity on the corresponding
repository", so the crate says plainly what it is: the taktsim project's name,
which will become the crate that gathers taktsim's crates; for now, use
`taktsim-cli` for the command and `taktsim-run` for the library; and a link to the
repository.

- It lives in `packaging/taktsim/`, not in `crates/`, as a workspace of its own:
  an empty `[workspace]` table in its manifest, where cargo stops looking for a
  workspace (an `exclude` in the root manifest leaves cargo looking further up,
  which fails when the checkout sits inside another workspace). ADR-0031 §5's
  eight stay exactly the workspace's publishable crates, which
  `ci/publish-dry-run.sh` checks. The placeholder is not built, linted or tested
  with the workspace, and has nothing to build, lint or test: a crate doc
  comment, `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, no items and no
  dependencies.
- Version **0.0.0**, apart from the workspace's version: it promises no interface,
  and the crate that gathers the others will be its first real version. The
  workflow's version check covers the eight, not it; once 0.0.0 is on crates.io,
  every later run skips it.
- Licence `MIT OR Apache-2.0` with both texts, description, repository, readme
  and `rust-version` (the workspace's, which `ci/publish-dry-run.sh` checks).
- `ci/publish-dry-run.sh` packages and verifies it after the eight, so the release
  rehearsal and the verify job check it before anything is published.

### 7. The order of a release

Replacing the end of ADR-0031 §4, "The order of a release": the release pull
request merges; the owner pushes the tag on its merge commit; the release
workflow's tag run repeats the rehearsal and drafts the GitHub release; the owner
checks the draft; the owner starts `publish.yml` on the tag and approves its
publish job; when the nine crates are on crates.io, the owner publishes the
draft. The tag must come after this workflow is on `main`: a run uses
`publish.yml` as it is at the tagged commit.

## Security

- **Who can publish.** Only a run the owner approves, on a tag `v*`, through the
  workflow `publish.yml` at that tag. Before: only the owner, from their machine.
- **What stops a tag on another commit.** Not the verify job: its check that the
  commit is on `main`, and the guard's conditions, live in the tagged commit's
  own `publish.yml`, which whoever made the commit wrote. Two things stop it: the
  tag ruleset (§3), so only the owner creates tags `v*`, and the owner's
  judgement at the approval prompt: approve only a run you started yourself,
  just now, on the tag you pushed. The run's page shows who started it and the
  commit. Without the ruleset, that judgement is the only barrier.
- **What the token can do, and for how long.** The first token: publish new
  versions and new crates whose names match `taktsim*` (the eight and
  `taktsim`), for seven days at most, deleted after 0.1.0. Later tokens: the
  crates whose trusted publisher matches this workflow, 30 minutes, one run.
- **If the token leaks** (before it is deleted): anyone holding it can publish
  versions of `taktsim*` crates until it expires or is revoked. A published
  version can be yanked, never deleted; crates.io removes malicious versions on
  report. A token on the owner's machine, the alternative, is readable by every
  program the owner runs, agents included, for as long as it lives.
- **If the repository is compromised.** With write access only (a leaked bot or
  agent credential): the attacker can push branches and start the workflow, but
  cannot create a tag `v*` (the ruleset, §3), and gets no token without the
  owner's approval; the owner approves only a run they started, on a tag they
  pushed, and the run's page shows who started it and its commit. With admin
  rights or the owner's GitHub account: the attacker can change the environment
  and publish, within the token's pattern; this is the same exposure as the
  owner's crates.io account, and two-factor authentication on both is the
  defence.
- **After trusted publishing** there is no secret to steal: crates.io issues a
  token only to a job that GitHub vouches for as this repository, this workflow
  file and this environment, and it lives 30 minutes. A run that waits long on
  rate limits can outlive it and fail on authentication; it is safe to rerun.
- **Code that runs beside the token.** The token is not confined to the publish
  step: in trusted mode, `id-token: write` lets any step of the job obtain one,
  and in token mode the secret is given to the job. So the whole job is kept
  small (§1): the runner image, the checkout and auth actions pinned by SHA,
  `cargo metadata --no-deps`, cargo packaging and uploading, `curl` and `jq`;
  no dependency's build script or macro, no script from `ci/`, no git command
  and no cached file. The guard checks the actions, their inputs, cargo, git and
  `ci/` scripts; any other command in that job is for review to catch (§2,
  "What the guard does not catch").

## Consequences

- The owner publishes with two clicks on GitHub (start, approve) and never holds
  a token on a machine; the one-time setup is in `docs/releasing.md`.
- A failed or interrupted run is rerun as it is; it skips what is already on
  crates.io and waits out the rate limit.
- The name `taktsim` is reserved by the same run that publishes 0.1.0 (§6),
  with a crate that says what it is for.
- The guard is longer, and `publish.yml` must keep the shape it reads.

## One-way doors

Before the first publish, each costs a pull request. After, as listed.

| Door | Commits to | Cost to reverse after publishing | Test that proves it |
| --- | --- | --- | --- |
| The placeholder `taktsim` 0.0.0 (§6) | the name on crates.io, and a page that says what it will become | a published version stays; the gathering crate later publishes 0.1.0 or above over it | `ci/publish-dry-run.sh` |
| Publishing from GitHub, behind the owner's approval, instead of from the owner's machine (question 1) | who can publish | a pull request and the owner's clicks; versions already published stay (ADR-0031) | `ci/release-guard-test.sh` |
| The workflow file `publish.yml` and the environment `crates-io` | the trusted publisher entry of each of the nine crates on crates.io | renaming either breaks publishing until the owner edits every crate's entry on crates.io | `ci/release-guard.sh` (both names are fixed in it) |

Two-way, free to change by review: the retry budget, the dispatch input, the check
that skips published versions, and the guard's conditions as long as they get
stricter.

## Questions for the owner

1. **Publishing from GitHub** (changes your answer to ADR-0031 question 1). May the
   crates be published by `publish.yml` on GitHub, never from your machine: the
   first version, 0.1.0, with a crates.io API token kept only as a secret of the
   GitHub environment `crates-io` (required reviewer: you; tags `v*` only; a tag
   ruleset so that only you create tags `v*`), and
   from then on by trusted publishing, after which the token is deleted? The same
   run reserves `taktsim` with the placeholder crate of §6, as you asked. Each
   release still starts with you: you push the tag, start the workflow and approve
   it. Recommended: yes. Your one-time clicks are in `docs/releasing.md`.

## Amendments

Written where they stand, with this ADR's acceptance, each marked "Amended by
ADR-0032":

- ADR-0031, status line; §4, "Nothing publishes" and "The order of a release";
  §7, the tag; question 1, the owner's changed answer.
- Spec §10, "Tooling", on releases cut by tag: what v0.1 does.
