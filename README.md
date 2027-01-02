# StatusBoard

<p align="center">
  <img src="docs/sprites/banner.gif" width="900" alt="A dozen little pixel characters, each busy with something">
</p>

A native panel (written in Rust) that shows what Claude Code, other AI tools and
your computers are working on. It was made for a small long screen, but it also
fits along any edge of an ordinary one, or fills it. It runs on Windows, Linux and
macOS, on Intel, AMD and ARM processors.

**[Download StatusBoard](https://github.com/IgorCulafic/StatusBoard/releases/latest)**
and see [how to use it](#download-and-run). On Windows, the CPU temperature also
needs [a free monitoring tool](#cpu-temperature).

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
    <td align="center"><img src="docs/sprites/grok.gif" width="120" alt="Astronaut launching a rocket"><br><b>Grok</b><br>Grok's command line and models</td>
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

What a worker is doing is just for fun: there are 30 pastimes, and each moves on
to another every 14 seconds.

<p align="center">
  <img src="docs/sprites/chores.gif" width="720" alt="All 30 pastimes">
</p>

Hammering, sawing, soldering, welding, typing, painting, laundry, television,
rockets, paperwork, cooking, gardening, weights, sweeping, reading, coffee,
chemistry, fishing, digging, guitar, stargazing, juggling, eavesdropping,
wiretapping, spying, hacking, sleeping, detective work, safe-cracking and hiding
in a box.

Some of them are up to no good:

<table>
  <tr>
    <td align="center"><img src="docs/sprites/eavesdropping.gif" width="180" alt="Character holding a glass to a wall"><br><b>Eavesdropping</b></td>
    <td align="center"><img src="docs/sprites/wiretapping.gif" width="180" alt="Character in headphones at a tape recorder"><br><b>Wiretapping</b></td>
    <td align="center"><img src="docs/sprites/spying.gif" width="180" alt="Character with binoculars behind a bush"><br><b>Spying</b></td>
    <td align="center"><img src="docs/sprites/hacking.gif" width="180" alt="Hooded character in a grinning mask at a computer"><br><b>Hacking</b></td>
  </tr>
  <tr>
    <td align="center"><img src="docs/sprites/sleeping.gif" width="180" alt="Character asleep in a nightcap"><br><b>Sleeping</b></td>
    <td align="center"><img src="docs/sprites/detecting.gif" width="180" alt="Character following footprints with a magnifying glass"><br><b>Detective work</b></td>
    <td align="center"><img src="docs/sprites/safe-cracking.gif" width="180" alt="Character turning the dial of a safe"><br><b>Safe-cracking</b></td>
    <td align="center"><img src="docs/sprites/hiding.gif" width="180" alt="Character under a cardboard box while a guard walks by"><br><b>Hiding in a box</b></td>
  </tr>
</table>

## On any screen

Right-click the panel and choose **Position**:

![The panel down the side of a screen, and filling one](docs/screenshots/layouts.png)

| Position | What it does |
|---|---|
| Automatic | fills a long screen, or makes a strip along the bottom of an ordinary one |
| Left side, Right side | a tall bar, clear of the taskbar |
| Top, Bottom | a strip |
| Whole screen | everything, large |
| Window | floats where you put it |

Drag the panel's inner edge to make it wider or narrower, or pick a **Size** in the
menu. On Windows, **Keep other windows clear of it** (under Position) makes
maximised windows stop at the panel, as they do at the taskbar.

## Several computers

One panel can show more than one computer: what each is doing, its load, memory
and temperatures, and how many watts its graphics card draws.

1. On the computer with the panel, right-click it and choose **Computers > Add a
   computer**. That copies a code.
2. Get the code to the other computer and copy it there. Open StatusBoard on it,
   right-click and choose **Computers > Paste a code**.
3. Do the same again, with a new code, for each further computer.

If there is room, all of them are shown at once. If not, click the names above the
meters to switch, or choose under **Computers** what to show. A computer that is
off or out of reach says when it was last seen.

A computer without a screen can send too:

```sh
./statusboard --share SB1-...     # the code; remembered, so leave it out next time
```

**What is sent:** the computer's name, the titles, folder names and current step
of AI sessions, the names of running jobs, and the meters. Not your files, and not
what is said in a session. The panel cannot control the other computer, and a card
from another computer opens nothing.

**How it is kept private:** it goes straight from one computer to the other,
encrypted with a key that is only in the code, so treat a code like a password. It
works on a home or office network and over Tailscale; addresses on the open
internet are refused. An unused code expires after a day. **Remove** in the same
menu cuts a computer off. Without any code made, the panel does not listen at all.

The computer with the panel uses TCP port 47440. Windows may ask whether
StatusBoard may use the network: allow *private* networks.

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

No programming needed. Pick your file from the
[latest release](https://github.com/IgorCulafic/StatusBoard/releases/latest):

| Your computer | File |
|---|---|
| Windows 10 or 11 | `StatusBoard.exe` |
| Windows on ARM | `StatusBoard-arm64.exe` |
| Linux, Intel or AMD | `statusboard-linux-x64.tar.gz` |
| Linux on 64-bit ARM, such as a Raspberry Pi | `statusboard-linux-arm64.tar.gz` |
| Mac with Apple silicon | `StatusBoard-macos-arm64.zip` |
| Mac with an Intel processor | `StatusBoard-macos-x64.zip` |

The panel shows what runs on the computer it is on, plus any
[others you add](#several-computers). So a Raspberry Pi with a long screen can show
your PC's work.

### Windows

1. Move the `.exe` to a folder where it can stay, for example
   `Documents\StatusBoard`.
2. Double-click it. The program is not code-signed, so Windows may say it
   "protected your PC": click **More info**, then **Run anyway**.
3. The panel appears on your long screen, or as a strip along the bottom of your
   main one. A blocky character also appears by the clock (you may need to click
   the **^** arrow to see it). Right-click it for the settings.
4. To have it start with Windows, tick **Start with Windows** in that menu.
5. For the CPU temperature, see [CPU temperature](#cpu-temperature).

### Linux

```sh
tar -xzf statusboard-linux-x64.tar.gz
./statusboard
```

The panel fills your long screen, or opens as a normal window if there is none.
Right-click it for the settings, including its position and **Start at login**. On
Wayland a program cannot choose its own place, so the sides, top and bottom need
X11. For sounds it uses
`paplay`, `pw-play` or `aplay`. For a click to bring another program forward it
needs `xdotool`, and that only works on X11, not Wayland.

### macOS

1. Unzip the file and move `StatusBoard` to Applications.
2. The app has no paid developer signature, so the first time macOS will refuse
   to open it. Open **System Settings > Privacy & Security** and choose **Open
   Anyway**.
3. Right-click the panel for the settings, including **Start at login**.

Nothing to see yet? Tick **Demo mode** in the menu to watch it with made-up tasks.

To remove it: untick the start-up setting, quit it from the menu, then delete the
program and the `.statusboard` folder in your home folder.

## How the systems differ

| | Windows | Linux | macOS |
|---|---|---|---|
| Settings menu | tray icon or right-click | right-click | right-click |
| Click a card | goes to it | links and folders; windows on X11 with `xdotool` | links and folders; brings the app forward |
| CPU temperature | needs a monitoring tool | built in | built in, where the Mac reports it |
| GPU | load, VRAM and temperature (NVIDIA) | NVIDIA the same; AMD too | load only |
| GPU use per program | any make | NVIDIA | not available |

## Build and run

Needs [Rust](https://rustup.rs) 1.88 or newer. On Windows, from the project
folder:

```powershell
powershell -ExecutionPolicy Bypass -File .\build.ps1
```

This builds, tests and installs the program to
`%USERPROFILE%\.statusboard\statusboard.exe`, then starts it from there, so it
keeps working if the source folder moves or its drive is locked.

On Linux and macOS:

```sh
cargo build --release
./target/release/statusboard
```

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

On Windows, the blocky character sits in the hidden icons by the clock and turns
amber when something needs you. Hover it for the current status.

- **Left-click:** show or hide the panel. Starting the program again also shows it.
- **Right-click** (or right-click the panel): show/hide, **Screen** (automatic, or
  any connected monitor by name), **Position**, **Size**, **Computers**, **Sounds**, always on top, start with Windows,
  demo mode, the jobs folder, exit.

With **Position** on automatic, a bar screen is filled completely; on a normal
monitor the panel is a strip along the bottom. If its screen is switched off or unplugged, the panel hides and comes
back with it. **Show panel** borrows the main screen in the meantime. On a PC that
has never had a bar screen, it starts as a strip on the main one.

Linux and macOS have no tray icon: right-click the panel instead.

## Sounds

Off until you tick them under **Sounds** in the menu. A rising chime means a
session finished; a repeated high-low ding means one needs you. Both can be heard
from the same menu. To use your own, put `finished.wav` or `needs-you.wav` in
`.statusboard/sounds` in your home folder. Only AI sessions make sounds, not programs
or reported jobs.

## What it shows

| Area | Content | Where it comes from |
|---|---|---|
| Left | Clock and one overall state: working, needs you, all done, all quiet | everything below |
| Middle | Each open Claude Code session: what it is doing, for how long, or that it finished | `~/.claude/sessions` and the transcripts (read only) |
| Right | AI work and heavy load, each labelled with what it is | process list, GPU performance counters |
| Right | llama.cpp, llama-swap, Ollama, ComfyUI | their status pages on 127.0.0.1 |
| Right | CPU, GPU, VRAM, RAM | the system and NVML |
| Right | GPU and CPU temperature | the graphics driver; on Windows, a monitoring tool |

When a list is longer than its space, turn the mouse wheel over it. It goes
back to the top after 30 seconds, or when a session finishes or needs you.

Only Claude Code sessions on this PC and on computers you have added are seen. Claude chat in the app or browser
and cloud sessions are not detected.

## CPU temperature

Linux and macOS report it themselves. **Windows does not give it to ordinary
programs**, so one of these free tools has to be running. Without one, the CPU
tile says **set up temp** and a click on it brings you here.

| Tool | What to do |
|---|---|
| [HWiNFO](https://www.hwinfo.com/download/) | In the sensor settings, open the *HWiNFO Gadget* tab, tick *Enable reporting to Gadget*, select *CPU Package* and tick *Report value in Gadget*. |
| [MSI Afterburner](https://www.msi.com/Landing/afterburner/graphics-cards) | Under *Settings > Monitoring*, tick *CPU temperature*. |
| [Core Temp](https://www.alcpu.com/CoreTemp/) | Just run it. |
| [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/releases) | Turn on *Options > Remote Web Server > Run* and leave the port at 8085. If your firewall allows it, others on your network can read your sensors too. |

Whichever you choose, turn on its start with Windows. HWiNFO and Afterburner
have been tried; Core Temp and LibreHardwareMonitor support follows their
published formats and has not been tried against the real programs.

## The workshop

While anything is being worked on, the left column shows one worker per task
(see [Who's who](#whos-who)). More than 12 shows "+N".

Claude Code sessions are read directly, and so are those of Codex, Gemini CLI and
Grok's command line while those tools run (built from their source code, not yet
tried against the real tools). Local models are recognised from their process,
model file or server. Anything else shows up when it reports itself with an
`agent` field (see below). ChatGPT and Gemini in a browser are not detected.

**Demo mode** (right-click menu) replaces real sessions and jobs with made-up
ones that come and go, for showing the panel off or recording it without your
project names on screen.

Claude, Gemini, GPT and the other names and mascots belong to their owners; this
is an unofficial project.

## Report your own jobs

Any script can drop a JSON file in `.statusboard/jobs` in your home folder. In
PowerShell:

```powershell
'{"title":"Audiobook","detail":"chapter 3 of 20","progress":15}' | Set-Content -Encoding utf8 "$HOME\.statusboard\jobs\audiobook.json"
```

Or on Linux and macOS:

```sh
echo '{"title":"Audiobook","detail":"chapter 3 of 20","progress":15}' > ~/.statusboard/jobs/audiobook.json
```

Add `"agent"` (`gpt`, `gemini`, `qwen`, `deepseek`, `mistral`, `grok`,
`copilot`, `llama`, `claude`, or a model name) to pick the worker.

Add `"open"` (a web address, or a folder such as `C:\\Renders`) to go there when
the card is clicked. It will not start programs.

`state` can be `working` (default), `waiting`, `done` or `error`. Finished
entries disappear after 10 minutes. Delete the file to remove one sooner.

## Settings

`.statusboard/config.json` in your home folder, read at start:

- `monitor`: `"auto"`, or the monitor picked in the menu
- `hidden`: true keeps the panel out of sight; the tray icon stays
- `topmost`, `chime`: true or false
- `position`: `"auto"`, `"full"`, `"left"`, `"right"`, `"top"`, `"bottom"` or `"window"`
- `side_width`, `strip_height`: how wide it is at a side, and how high at the top or
  bottom
- `text_size`: 1 is normal, 1.25 a quarter larger
- `reserve`: true keeps other windows clear of it (Windows)
- `view`: `"auto"`, `"all"`, `"this"`, or the computer picked in the menu
- `done_minutes`: how long a finished Claude turn stays marked
- `watch`: extra process names (no `.exe`) to show even at low load
- `ignore`: process names never to show

The other computers and their keys are in `.statusboard/links.json`. Keep that file
to yourself.

## Other commands

- `statusboard --quit` closes the panel
- `statusboard --invite` prints a code for another computer
- `statusboard --share <code>` sends to that panel without opening one here
- `statusboard --dump file.txt` writes one sample of the data as text
- `statusboard --render panel.png` (Linux and macOS) draws one frame to a picture;
  `--size 400x1040` sets its size

## Licence

The code is under the [MIT licence](LICENSE). The licence does not cover other
companies' names and mascots.
