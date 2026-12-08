taktsim @VERSION@ for @TARGET@
==============================

taktsim simulates a production line from a model in a text file: what comes
out, where work piles up, with an error bar. This archive holds the program
`taktsim` (`taktsim.exe` on Windows), its two licence texts and this file.
Nothing else is needed: no Rust, no installer.

First steps, in a terminal, in this folder:

    ./taktsim --version             (Windows: .\taktsim.exe --version)
    ./taktsim describe              every command, as one JSON document
    ./taktsim validate line.yaml    check a model
    ./taktsim run line.yaml         run it

The program is not signed, so macOS and Windows warn the first time it runs:

- macOS: "Apple could not verify taktsim". Click Done, then System Settings >
  Privacy & Security > "Open Anyway" ("Allow Anyway" on macOS 14 and
  earlier). Or, in Terminal, in this folder:
      xattr -d com.apple.quarantine taktsim
- Windows: SmartScreen, "Windows protected your PC". Click "More info", then
  "Run anyway". Or, in PowerShell, in this folder:
      Unblock-File .\taktsim.exe

To call it from anywhere, put it in a folder on your PATH:
- macOS: /usr/local/bin, which is on the PATH from the start:
      sudo mkdir -p /usr/local/bin && sudo mv taktsim /usr/local/bin/
- Linux: ~/.local/bin, which most distributions put on the PATH once it
  exists, from your next login:
      mkdir -p ~/.local/bin && mv taktsim ~/.local/bin/
The install page below has the other ways, and Windows.

How to check the download against SHA256SUMS, and the rest of the install:
https://taktsim.github.io/taktsim/install.html

A first model and what to look for: https://taktsim.github.io/taktsim/try-it.html
Source and documentation: https://github.com/taktsim/taktsim

Licensed under the MIT licence or the Apache License 2.0, at your option:
LICENSE-MIT and LICENSE-APACHE.
