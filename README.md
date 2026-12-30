# StatusBoard

<p align="center">
  <img src="docs/sprites/banner.gif" width="900" alt="A dozen little pixel characters, each busy with something">
</p>

A native Windows (Rust, Direct2D) panel for a small long screen. It shows what
Claude Code, other AI tools and this PC are working on.

**[Download StatusBoard for Windows](https://github.com/IgorCulafic/StatusBoard/releases/latest)**:
one `.exe`, nothing else to install. [How to use it](#download-and-run).

![The panel on its screen with every character at work](docs/photos/photo-7.jpg)

![The panel in action](docs/video/demo.webp)

## Who's who

Every task gets its own little worker, and the character tells you which AI is on it.

<table>
  <tr>
    <td align="center"><img src="docs/sprites/claude.gif" width="120" alt="Blocky orange character typing"><br><b>Claude</b><br>Claude Code sessions</td>
    <td align="center"><img src="docs/sprites/gpt.gif" width="120" alt="Green robot painting"><br><b>GPT</b><br>Codex and GPT models</td>
    <td align="center"><img src="docs/sprites/gemini.gif" width="120" alt="Blue-violet sparkle stargazing"><br><b>Gemini</b><br>Gemini CLI, Gemma</td>
    <td align="center"><img src="docs/sprites/deepseek.gif" width="120" alt="Whale fishing"><br><b>DeepSeek</b><br>DeepSeek models</td>
    <td align="center"><img src="docs/sprites/mistral.gif" width="120" alt="Sunset-coloured cat playing guitar"><br><b>Mistral</b><br>Mistral, Mixtral, Codestral</td>
  </tr>
  <tr>
    <td align="center"><img src="docs/sprites/qwen.gif" width="120" alt="Capybara making coffee"><br><b>Qwen</b><br>Qwen models</td>
    <td align="center"><img src="docs/sprites/grok.gif" width="120" alt="Astronaut launching a rocket"><br><b>Grok</b><br>Anything called Grok</td>
    <td align="center"><img src="docs/sprites/copilot.gif" width="120" alt="Goggled head soldering"><br><b>Copilot</b><br>Anything called Copilot</td>
    <td align="center"><img src="docs/sprites/llama.gif" width="120" alt="Llama watering a plant"><br><b>Llama</b><br>Any other local model</td>
    <td align="center"><img src="docs/sprites/other.gif" width="120" alt="Blue robot welding"><br><b>Robot</b><br>Builds, renders, downloads and the like</td>
  </tr>
</table>

### What they are telling you

<table>
  <tr>
    <td align="center"><img src="docs/sprites/needs-you.gif" width="120" alt="Character holding up a question mark"><br><b>Needs you</b><br>A session is waiting for your answer</td>
    <td align="center"><img src="docs/sprites/arriving.gif" width="120" alt="Character dropping in with a puff of dust"><br><b>New task</b><br>Something has just started</td>
    <td align="center"><img src="docs/sprites/subagent.gif" width="120" alt="Paler character hammering"><br><b>Helper</b><br>A paler Claude is a subagent</td>
  </tr>
</table>

### What they get up to

What a worker is doing is just for fun: there are 22 pastimes, and each moves on
to another every 14 seconds.

<p align="center">
  <img src="docs/sprites/chores.gif" width="720" alt="All 22 pastimes">
</p>

Hammering, sawing, soldering, welding, typing, painting, laundry, television,
rockets, paperwork, cooking, gardening, weights, sweeping, reading, coffee,
chemistry, fishing, digging, guitar, stargazing and juggling.

## Screenshots

Everyone at work:
![Demo mode with the full crew](docs/screenshots/full-crew.png)

A session needs you:
![A session waiting for an answer](docs/screenshots/needs-you.png)

A session has just finished:
![The green flash when a session finishes](docs/screenshots/session-finished.png)

More photos: [on the desk](docs/photos/photo-3.jpg),
[a finished session](docs/photos/photo-4.jpg),
[up close](docs/photos/photo-1.jpg).

## Download and run

No programming needed. You need Windows 10 or 11.

1. Get `StatusBoard.exe` from the
   [latest release](https://github.com/IgorCulafic/StatusBoard/releases/latest).
2. Move it to a folder where it can stay, for example `Documents\StatusBoard`.
3. Double-click it. The program is not code-signed, so Windows may say it
   "protected your PC": click **More info**, then **Run anyway**.
4. The panel appears on your long screen, or as a strip along the bottom of your
   main one. A blocky character also appears by the clock (you may need to click
   the **^** arrow to see it). Right-click it for the settings.
5. To have it start with Windows, tick **Start with Windows** in that menu.

Nothing to see yet? Tick **Demo mode** in the same menu to watch it with made-up
tasks.

To remove it: untick **Start with Windows**, choose **Exit**, then delete the
`.exe` and the folder `%USERPROFILE%\.statusboard`.

## Build and run

Needs Windows 10 or 11 and [Rust](https://rustup.rs) 1.88 or newer. From the
project folder:

```powershell
powershell -ExecutionPolicy Bypass -File .\build.ps1
```

This builds, tests and installs the program to
`%USERPROFILE%\.statusboard\statusboard.exe`, then starts it from there, so it
keeps working if the source folder moves or its drive is locked.

It picks the widest screen (3:1 or wider) on its own.

## What counts as work

Opening a program does not list it. It has to stay busy:

| Kind | Examples of labels | Listed after |
|---|---|---|
| AI | AI model · Qwen3, Image generation · ComfyUI, AI training, Speech generation, Transcription | 3 s |
| Tools | Rust build, C++ build, Video encode, File transfer, Script, GPU script | 5 s |
| Big apps | 3D work · Blender, Game editor · Unreal (only when working hard, not just open) | 10 s |
| Games | Game · name (from Steam, Epic, GOG, Xbox or Riot folders) | 20 s |
| Anything else | GPU load · name, CPU load · name (15% of the CPU or 40% of the GPU) | 20 s |

Browsers, chat apps, launchers and Windows' own services are never listed. A
game gets no worker, and on its own it reads **BUSY** rather than WORKING.

## Clicking

Click a card, or the worker on it, to go to what it stands for:

| Card | Where the click takes you |
|---|---|
| Claude Code session started in the desktop app | that session, in the app |
| Session in a terminal or VS Code | its window |
| Something a Claude session started | that session |
| A program or script | its window, or the window it was started from |
| llama.cpp, llama-swap, ComfyUI | their web page |
| A job you report yourself | its `open` address or folder |

**NEEDS YOU** goes to the session that is waiting. A terminal with several tabs
comes forward without switching tabs. Demo mode's made-up tasks lead nowhere.

## Tray icon

The blocky character sits in the hidden icons by the clock and turns amber when
something needs you. Hover it for the current status.

- **Left-click:** show or hide the panel. Starting the program again also shows it.
- **Right-click** (or right-click the panel): show/hide, **Screen** (automatic, or
  any connected monitor by name), **Sounds**, always on top, start with Windows,
  demo mode, the jobs folder, exit.

A bar screen is filled completely; on a normal monitor the panel is a strip along
the bottom. If its screen is switched off or unplugged, the panel hides and comes
back with it. **Show panel** borrows the main screen in the meantime. On a PC that
has never had a bar screen, it starts as a strip on the main one.

## Sounds

Off until you tick them under **Sounds** in the menu. A rising chime means a
session finished; a repeated high-low ding means one needs you. Both can be heard
from the same menu. To use your own, put `finished.wav` or `needs-you.wav` in
`%USERPROFILE%\.statusboard\sounds`. Only AI sessions make sounds, not programs
or reported jobs.

## What it shows

| Area | Content | Where it comes from |
|---|---|---|
| Left | Clock and one overall state: working, needs you, all done, all quiet | everything below |
| Middle | Each open Claude Code session: what it is doing, for how long, or that it finished | `~/.claude/sessions` and the transcripts (read only) |
| Right | AI work and heavy load, each labelled with what it is | process list, GPU performance counters |
| Right | llama.cpp, llama-swap, Ollama, ComfyUI | their status pages on 127.0.0.1 |
| Right | CPU, GPU, VRAM, RAM | Windows and NVML |
| Right | GPU and CPU temperature | NVML; HWiNFO or MSI Afterburner |

When a list has more than four entries, turn the mouse wheel over it. It goes
back to the top after 30 seconds, or when a session finishes or needs you.

Only Claude Code sessions on this PC are seen. Claude chat in the app or browser
and cloud sessions are not detected.

## CPU temperature

Windows does not give it to ordinary programs, so one of these has to be
running. Without it the CPU tile says "no temp".

- **HWiNFO:** open the sensor settings, go to the *HWiNFO Gadget* tab, tick
  *Enable reporting to Gadget*, select *CPU Package* and tick *Report value in
  Gadget*. Turn on its auto start.
- **MSI Afterburner:** under *Settings > Monitoring*, tick *CPU temperature*.
  Turn on its start with Windows.

## The workshop

While anything is being worked on, the left column shows one worker per task
(see [Who's who](#whos-who)). More than 12 shows "+N".

Claude Code sessions are read directly, and so are Codex and Gemini CLI logs
while those tools run (built from their source code, not yet tried against the
real tools). Local models are recognised from their process, model file or
server. Anything else, Grok for one, shows up when it reports itself with an
`agent` field (see below). ChatGPT and Gemini in a browser are not detected.

**Demo mode** (right-click menu) replaces real sessions and jobs with made-up
ones that come and go, for showing the panel off or recording it without your
project names on screen.

Claude, Gemini, GPT and the other names and mascots belong to their owners; this
is an unofficial project.

## Report your own jobs

Any script can drop a JSON file in `%USERPROFILE%\.statusboard\jobs`:

```powershell
'{"title":"Audiobook","detail":"chapter 3 of 20","progress":15}' | Set-Content -Encoding utf8 "$HOME\.statusboard\jobs\audiobook.json"
```

Add `"agent"` (`gpt`, `gemini`, `qwen`, `deepseek`, `mistral`, `grok`,
`copilot`, `llama`, `claude`, or a model name) to pick the worker.

Add `"open"` (a web address, or a folder such as `C:\\Renders`) to go there when
the card is clicked. It will not start programs.

`state` can be `working` (default), `waiting`, `done` or `error`. Finished
entries disappear after 10 minutes. Delete the file to remove one sooner.

## Settings

`%USERPROFILE%\.statusboard\config.json`, read at start:

- `monitor`: `"auto"` or a monitor hardware id
- `hidden`: true keeps the panel out of sight; the tray icon stays
- `topmost`, `chime`: true or false
- `done_minutes`: how long a finished Claude turn stays marked
- `watch`: extra process names (no `.exe`) to show even at low load
- `ignore`: process names never to show

## Other commands

- `statusboard.exe --quit` closes the panel
- `statusboard.exe --dump file.txt` writes one sample of the data as text

## Licence

The code is under the [MIT licence](LICENSE). The licence does not cover other
companies' names and mascots.
