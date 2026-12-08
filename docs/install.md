# Install

From v0.2.0, each release of taktsim comes with the `taktsim` program ready to run,
for Windows, macOS on Apple silicon and Linux. You need no Rust, no compiler and no
installer: download one archive, check it, unpack it, run it. If you have Rust, you
can also [build it with cargo](#with-cargo-instead).

## 1. Download

On the [releases page](https://github.com/taktsim/taktsim/releases), open the latest
release and download the archive for your computer, and `SHA256SUMS`:

| Your computer | Archive |
| --- | --- |
| Windows, 64-bit (Intel or AMD) | `taktsim-<version>-x86_64-pc-windows-msvc.zip` |
| Mac with Apple silicon (M1 or later) | `taktsim-<version>-aarch64-apple-darwin.tar.gz` |
| Linux, 64-bit Intel or AMD | `taktsim-<version>-x86_64-unknown-linux-gnu.tar.gz` |
| Linux, 64-bit ARM | `taktsim-<version>-aarch64-unknown-linux-gnu.tar.gz` |

`<version>` is the release's version, such as `0.2.0`. Each archive holds one
folder of the same name, with the program (`taktsim`, or `taktsim.exe` on Windows),
its two licence texts and a short `README.txt`.

What each needs: Windows 10 or later; macOS 11 or later; Linux with glibc 2.28 or
later (RHEL 8, Debian 10, Ubuntu 20.04 and later). There is no download for Intel
Macs, Windows on ARM or Alpine Linux; on those, [use cargo](#with-cargo-instead).

## 2. Check the download

`SHA256SUMS` lists the SHA-256 fingerprint of every archive. Compare the one of the
file you downloaded with it, in a terminal, in the folder you downloaded to:

- **Linux:** `sha256sum -c --ignore-missing SHA256SUMS`. It prints the archive's name
  and `OK`.
- **macOS:** `grep aarch64-apple-darwin SHA256SUMS | shasum -a 256 -c`. It prints
  the archive's name and `OK`.
- **Windows,** in PowerShell:
  `Get-FileHash .\taktsim-<version>-x86_64-pc-windows-msvc.zip`. It prints a long
  hexadecimal hash; it must be the one on the archive's line in `SHA256SUMS`
  (open it with Notepad), ignoring upper and lower case.

If it differs, the file is damaged or not the one the release published: delete it
and download it again; if it differs again, do not run it, and
[open an issue](https://github.com/taktsim/taktsim/issues).

## 3. Unpack

- **Linux and macOS:** `tar -xzf taktsim-<version>-<target>.tar.gz`, then
  `cd taktsim-<version>-<target>`.
- **Windows:** right-click the `.zip` file, **Extract All…**, then open the folder.
  Or, in PowerShell: `tar -xf taktsim-<version>-x86_64-pc-windows-msvc.zip`.

To run `taktsim` from any folder, move it to a folder on your `PATH`:

- **macOS:** `/usr/local/bin` is on the `PATH` from the start; moving the program
  there asks for your password: `sudo mkdir -p /usr/local/bin && sudo mv taktsim
  /usr/local/bin/`. Without administrator rights, use `~/.local/bin` instead, which
  macOS does not search until you add it: `mkdir -p ~/.local/bin && mv taktsim
  ~/.local/bin/ && echo 'export PATH="$HOME/.local/bin:$PATH"' >> ~/.zshrc`, then
  open a new Terminal window.
- **Linux:** `mkdir -p ~/.local/bin && mv taktsim ~/.local/bin/`. Most
  distributions (Debian, Ubuntu, Fedora) put `~/.local/bin` on the `PATH` once it
  exists, from your next login; if `taktsim` is still not found, add
  `export PATH="$HOME/.local/bin:$PATH"` to `~/.bashrc`.
- **Windows:** a folder such as `%USERPROFILE%\bin`, which you add under
  **Settings → System → About → Advanced system settings → Environment Variables**.

## 4. The first run

taktsim's programs are **not signed** yet. Signing would let macOS and Windows
recognise who made the program; until then they warn the first time you run it.
Do the steps below only for a file you downloaded from taktsim's releases page and
checked against `SHA256SUMS` (step 2).

**macOS.** Running `./taktsim --version` in Terminal may show *"taktsim" Not Opened:
Apple could not verify "taktsim" is free of malware* (on macOS 14 and earlier:
*"taktsim" cannot be opened because the developer cannot be verified*). Click
**Done** (or **Cancel**), then either:

- open **System Settings → Privacy & Security**, scroll to **Security**, click
  **Open Anyway** (on macOS 14 and earlier, **Allow Anyway**) beside the message
  about `taktsim`, confirm with your password, and run `./taktsim --version` again
  (click **Open** or **Open Anyway** once more if asked); or
- in Terminal, in the folder with the program, remove the mark macOS put on the
  downloaded file: `xattr -d com.apple.quarantine taktsim`. (If it answers "No such
  xattr", there was no mark, and nothing is needed.)

macOS remembers the choice; later runs do not ask.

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
folder, type `.\taktsim.exe --version`). `taktsim describe` prints every command as
one JSON document, which is also how an agent finds its way. Then
[Try it](try-it.md), from step 2, builds and runs a first line.

## With cargo instead

If you have [Rust](https://rustup.rs) 1.97 or newer:

```sh
cargo install --locked taktsim-cli
```

builds the same program from the published crates, in a few minutes, on any system
Rust supports. `--locked` uses exactly the dependency versions taktsim was tested
with.
