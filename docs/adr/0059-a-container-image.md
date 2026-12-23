# ADR-0059: A container image, published to GitHub's registry

- Status: accepted (2026-12-22, PR #235), by the owner, who chose the registry (§5)
- Amended 2026-12-23: published by `publish.yml` with the crates, under one approval; the workflow
  `publish-image.yml` and the environment `ghcr` are gone (owner, PR #245); §4 to §6
- What the owner clicks: [Releasing](../releasing.md#the-container-image)

## Context

The owner dropped the macOS build on 2026-12-22 (ADR-0010) and asked for a Docker image, so that
Mac users still have an easy way to run taktsim. Docker on a Mac runs Linux programs, and
releases already hold tested ones for x86-64 and ARM64 (ADR-0048). An image is public, so where
it lives and who can publish it are the owner's.

## Decision

### 1. One image, from the release's own programs

`ghcr.io/taktsim/taktsim:<version>`, for `linux/amd64` and `linux/arm64`. It holds the `taktsim`
program of the version's two Linux archives and the licences. Nothing is compiled again, so the
image runs the very program whose traces were checked. Macs with Apple silicon run the ARM64 one
without emulation. No job needs a Mac.

The base is `gcr.io/distroless/cc-debian13`, pinned by digest: glibc and libgcc, no shell and no
package manager. BuildKit is pinned too, and timestamps are those of the tagged commit, so the
same archives give the same image.

### 2. How it is used

The entry point is `taktsim`, the working folder is `/work`, and the user mounts their folder
there; the store `.taktsim/` then lands in it, on their disk. The image does not run as root, and
`/work` without a mount is not writable, so a run whose result would vanish with the container is
refused. `docs/install.md` gives a shell function that makes the call look like the program.

### 3. Only version tags, each published once

No `latest`: a version decides the trace (principle 3), and Docker does not refresh a `latest` it
already has. The workflow refuses a version that has an image. A fix is the next version.

### 4. The workflow

Jobs of `publish.yml` (ADR-0032), so one start on the tag and one approval publish the crates, the
GitHub release and the image.

1. **image-build**, which cannot publish: the environment `crates-io` waits for a reviewer; the
   version has no image; the archives come from the tag's own green release run, whose artifacts
   cannot be edited, and match its `SHA256SUMS`; it builds the image.
2. **image-check**, on a machine of each architecture: the image gives every reference model's
   golden hashes, and its runs are in the mounted folder afterwards.
3. **image**, after the owner's approval, the crates and the GitHub release: copies that image, by
   digest, if the version still has none. It has no checkout and runs only `skopeo`,
   `gh` and a few shell tools.
4. **confirm**: an anonymous pull gives the same digest.

1 and 2 run before the owner is asked, so a broken image stops the release while nothing is out.

The release rehearsal builds and checks the image too, and publishes nothing.

### 5. Where: GitHub's registry, by the owner's decision

The owner chose it on 2026-12-22, knowing the risk below: it needs no further account, the least
setup, and users know the name. The job uses the token GitHub gives it, so no secret is stored,
and it runs only after the job that waits for the owner.

**That approval binds only this workflow.** GitHub's registry takes an image from any workflow
run of this repository that asks for `packages: write`. Whoever can push a branch, the project's
bot and its agents included, could publish, replace or delete an image without anyone's approval. The
guard and the reviews keep such a workflow off `main`; nothing keeps it off a branch. So an image
is protected less than the crates (ADR-0032).

### 6. The guard

`ci/image-guard.sh`, run by the rehearsal and by `verify`, forbids logging in to a registry,
pushing an image or `packages: write` in every workflow and CI script, except in the job `image`
of `publish.yml`, whose text `ci/publish-jobs.sh` fixes (ADR-0032 §2). It matches patterns, so
it is a second line of defence, as in ADR-0032 §2.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| GitHub's registry | quay.io, which can trust only an approved environment, as crates.io does | the owner preferred GitHub (§5); it needs an account with Red Hat |
| | GitHub's registry with a personal token in the environment | a secret with access to all packages, renewed by hand |
| | Docker Hub | trusted publishing there is, by the reports we found, for paid plans or an application as an open-source project |
| Both architectures | x86-64 only | slow emulation on current Macs |
| The release's programs | compiling in the image | another program than the tested one |
| Distroless | Alpine | musl is not a tested target (ADR-0010) |
| | Debian slim | a shell and packages that need security updates and serve nobody |
| One run for the whole release | a workflow of its own | two more steps for the owner at every release (0.3.0 and 0.3.1 were published so) |
| | an environment for the image too | a second approval for the same decision |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| The name `ghcr.io/taktsim/taktsim` | users change their command; old versions stay there |
| `/work` and the entry point | every documented command and script |
| ARM64 and x86-64 | removing one drops its users |
| A public package | it cannot be made private again |
