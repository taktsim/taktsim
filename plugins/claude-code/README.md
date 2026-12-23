# taktsim for Claude Code

A plugin that tells Claude when to use [taktsim](https://github.com/taktsim/taktsim)
and how to begin, so you can ask about your production line in your own words:

> Our saw takes 40 seconds a part and the welder 45, with room for 5 parts between
> them. Would room for 20 help?

**Not released yet.** You can try it from this folder; it is not in any marketplace, and
it may still change.

It is two skills, each a page of instructions: `simulate` answers questions, and `view`
shows the line moving and takes you to a station at a moment. It adds no program, no server and no
permissions. Claude runs the `taktsim` command as you would, and if the command is
missing, it asks you before installing it.

## Install

In a terminal, on Linux or a Mac:

```sh
git clone --depth 1 https://github.com/taktsim/taktsim.git
mkdir -p ~/.claude/skills
rm -rf ~/.claude/skills/taktsim
cp -r taktsim/plugins/claude-code ~/.claude/skills/taktsim
```

On Windows, in PowerShell:

```powershell
git clone --depth 1 https://github.com/taktsim/taktsim.git
New-Item -ItemType Directory -Force "$HOME\.claude\skills"
Remove-Item -Recurse -Force -ErrorAction Ignore "$HOME\.claude\skills\taktsim"
Copy-Item -Recurse taktsim\plugins\claude-code "$HOME\.claude\skills\taktsim"
```

Then start a new Claude Code session. To update, run `git -C taktsim pull` where you
cloned it, and then the last two lines above again. To remove the plugin, delete the
folder `.claude/skills/taktsim` in your home folder.

To try it for one session without installing it, start Claude Code with
`claude --plugin-dir taktsim/plugins/claude-code`.

## Use

Ask your question. Claude finds the right skill by itself; `/taktsim:simulate` and
`/taktsim:view` call them by name.

To see the line, ask "show me what holds the line up". In a local session of Claude Code
Desktop it opens in the browser pane, elsewhere in your browser. This needs taktsim 0.4.0
or newer.
