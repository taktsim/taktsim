# Install

From v0.2.0, each release of taktsim comes with the `taktsim` program ready to run,
for Windows and Linux. You need no Rust, no compiler and no installer: download one
archive, check it, unpack it, run it. If you have Rust, you can also
[build it with cargo](#with-cargo-instead). On a Mac, see [On a Mac](#on-a-mac).

## 1. Download

On the [releases page](https://github.com/taktsim/taktsim/releases), open the latest
release and download the archive for your computer, and `SHA256SUMS`:

| Your computer | Archive |
| --- | --- |
| Windows, 64-bit (Intel or AMD) | `taktsim-<version>-x86_64-pc-windows-msvc.zip` |
| Linux, 64-bit Intel or AMD | `taktsim-<version>-x86_64-unknown-linux-gnu.tar.gz` |
| Linux, 64-bit ARM | `taktsim-<version>-aarch64-unknown-linux-gnu.tar.gz` |

`<version>` is the release's version, such as `0.5.0`. Each archive holds one
folder of the same name, with the program (`taktsim`, or `taktsim.exe` on Windows),
its two licence texts and a short `README.txt`.

What each needs: Windows 10 or later; Linux with glibc 2.28 or later (RHEL 8,
Debian 10, Ubuntu 20.04 and later). There is no download for Windows on ARM or
Alpine Linux; on those, [use cargo](#with-cargo-instead).

## 2. Check the download

`SHA256SUMS` lists the SHA-256 fingerprint of every archive. Compare the one of the
file you downloaded with it, in a terminal, in the folder you downloaded to:

- **Linux:** `sha256sum -c --ignore-missing SHA256SUMS`. It prints the archive's name
  and `OK`.
- **Windows,** in PowerShell:
  `Get-FileHash .\taktsim-<version>-x86_64-pc-windows-msvc.zip`. It prints a long
  hexadecimal hash; it must be the one on the archive's line in `SHA256SUMS`
  (open it with Notepad), ignoring upper and lower case.

If it differs, the file is damaged or not the one the release published: delete it
and download it again; if it differs again, do not run it, and
[open an issue](https://github.com/taktsim/taktsim/issues).

## 3. Unpack

- **Linux:** `tar -xzf taktsim-<version>-<target>.tar.gz`, then
  `cd taktsim-<version>-<target>`.
- **Windows:** right-click the `.zip` file, **Extract All…**, then open the folder.
  Or, in PowerShell: `tar -xf taktsim-<version>-x86_64-pc-windows-msvc.zip`.

To run `taktsim` from any folder, move it to a folder on your `PATH`:

- **Linux:** `mkdir -p ~/.local/bin && mv taktsim ~/.local/bin/`. Most
  distributions (Debian, Ubuntu, Fedora) put `~/.local/bin` on the `PATH` once it
  exists, from your next login; if `taktsim` is still not found, add
  `export PATH="$HOME/.local/bin:$PATH"` to `~/.bashrc`.
- **Windows:** a folder such as `%USERPROFILE%\bin`, which you add under
  **Settings → System → About → Advanced system settings → Environment Variables**.

## 4. The first run

taktsim's programs are **not signed** yet. Signing would let Windows recognise
who made the program; until then it warns the first time you run it.
Do the steps below only for a file you downloaded from taktsim's releases page and
checked against `SHA256SUMS` (step 2).

**Windows.** Running `taktsim.exe` from File Explorer may show the blue window
*Windows protected your PC* (SmartScreen). Click **More info**, then **Run anyway**.
taktsim is a command-line program, so you normally run it in PowerShell or Command
Prompt instead; to remove the download mark there first, run, in the folder with the
program: `Unblock-File .\taktsim.exe`.

If Windows says the program *was blocked* with no **Run anyway**, **Smart App
Control** (Windows 11) or a company policy allows only signed programs; it cannot be
clicked past. Ask your IT department, or [use cargo](#with-cargo-instead).

**Linux** runs it without asking.

## 5. Try it

```sh
taktsim --version
```

prints `taktsim` and the version you downloaded (on Windows, in the program's
folder, type `.\taktsim.exe --version`). `taktsim describe` lists every command in
one JSON document, which is also how an agent finds its way. Then
[Try it](try-it.md), from step 2, builds and runs a first line.

## With Docker

From 0.3.0, there is a Docker image with the Linux program, for ARM64 (such as Macs with
Apple silicon) and for Intel and AMD computers; Docker picks the right one. You need a
program that runs Docker images, such as [Docker Desktop](https://docs.docker.com/desktop/),
[OrbStack](https://orbstack.dev) or [Colima](https://github.com/abiosoft/colima) on a Mac.
Check its licence first: some are not free in a larger company.

Add this to `~/.zshrc` (on Linux, `~/.bashrc`) and open a new terminal:

```sh
taktsim() {
  docker run --rm --init --user "$(id -u):$(id -g)" -v "$PWD":/work \
    ghcr.io/taktsim/taktsim:0.5.0 "$@"
}
```

Then `taktsim` works as on these pages. In the folder with your model:

```sh
taktsim --version
taktsim run line.yaml
```

The first call downloads the image, about 15 MB. What is different from the program
itself:

- **Your runs are kept.** They are stored in `.taktsim/` in the folder you are in, on
  your computer, not in the container, which is removed after each command. taktsim calls
  that folder `/work/.taktsim`, because `/work` is your folder's name inside the
  container.
- **It sees only the folder you are in,** and the folders in it. A model such as
  `../other/line.yaml` is not found: change to a folder that holds everything the model
  needs. For the same reason, give `--store` a folder inside this one, such as
  `--store runs`. A path outside it is refused or, like `/tmp/runs`, lost when the command
  ends.
- **It does not look for a `.taktsim/` in the folders above,** as the program does. Call it
  from the same folder each time to find your earlier runs.
- **`taktsim view` needs the program itself.** It shows a line in the browser. Inside a container, its address can't be reached from your browser. From 0.5.0 on, you can save a run as a web page there and open the file: `taktsim view line.yaml --save line.html`.
- **The version is the one you wrote.** For a newer release, change `0.5.0` in the
  function.

## With cargo instead

If you have [Rust](https://rustup.rs) 1.97 or newer:

```sh
cargo install --locked taktsim-cli
```

builds the same program from the published crates, in a few minutes, on any system
Rust supports. `--locked` uses exactly the dependency versions taktsim was tested
with.

## On a Mac

taktsim is not tested on macOS, and releases after 0.2.1 have no download for it. Use
[the Docker image](#with-docker) instead: it holds the tested Linux program, and runs on
Macs with Apple silicon and on Intel Macs.

You can also build it: install Apple's command line tools with `xcode-select --install`,
then [use cargo](#with-cargo-instead). We expect it to work and to give the same
results as on Windows and Linux, but we do not check that.

0.2.1 was the last release tested on a Mac. Its download for Macs with Apple silicon
stays on [its release page](https://github.com/taktsim/taktsim/releases/tag/v0.2.1),
and the `README.txt` in it says how to get past the warning macOS shows the first time.
