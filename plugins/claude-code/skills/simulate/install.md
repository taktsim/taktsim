# Install the taktsim command

Ask the person first: say what you will install, from where and into which folder.
Pick the first way that fits their computer. The full guide, with help for Windows'
warnings about unsigned programs, is
<https://raw.githubusercontent.com/taktsim/taktsim/main/docs/install.md>.

## Windows and Linux: the ready-made program

For Windows on Intel or AMD, and Linux with glibc 2.28 or newer on Intel, AMD or ARM.

1. Find the newest version: <https://github.com/taktsim/taktsim/releases/latest>
   leads to `.../releases/tag/v<version>`.
2. Download the archive for the computer and `SHA256SUMS`, from
   `https://github.com/taktsim/taktsim/releases/download/v<version>/`:
   - Windows: `taktsim-<version>-x86_64-pc-windows-msvc.zip`
   - Linux, Intel or AMD: `taktsim-<version>-x86_64-unknown-linux-gnu.tar.gz`
   - Linux, ARM: `taktsim-<version>-aarch64-unknown-linux-gnu.tar.gz`
3. Check it. Linux: `sha256sum -c --ignore-missing SHA256SUMS`. Windows, in
   PowerShell: `Get-FileHash` on the archive must give the hash `SHA256SUMS` lists.
   If they differ, delete the file, don't run it, and tell the person.
4. Unpack it, on Linux with `tar -xf`, on Windows in PowerShell with
   `Expand-Archive`, and move the program to a folder on the
   `PATH`, such as `~/.local/bin` on Linux. If that folder is not on the `PATH`, call
   the program by its full path and tell the person how to add it.

## With Rust 1.97 or newer, on any system

```sh
cargo install --locked taktsim-cli
```

It builds for a few minutes. On a Mac it is expected to work but is not tested.

## A Mac or Linux, with Docker

Docker must be running. Some programs that run Docker images are not free in a larger
company: tell the person to check the licence before they install one. Put the newest version in place of `<version>`, and write the
whole command each time: a shell function may be gone by your next command.

```sh
docker run --rm --init --user "$(id -u):$(id -g)" -v "$PWD":/work ghcr.io/taktsim/taktsim:<version> describe
```

What stands after the image is what you would write after `taktsim`. It sees only
the folder you are in and those below it, so run it in the folder that holds the
model and its data.

## Then

`taktsim --version` prints the version you installed. Go on with step 2 of
[SKILL.md](SKILL.md).
