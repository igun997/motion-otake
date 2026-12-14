# Motion for Otake

A plugin for [Otake](https://github.com/igun997/otake) that brings an agent which makes short
motion videos for social media.

- You ask for a video in the Agent page: what it is about, how long, which shape. The agent
  plans it, writes it as code, checks it, looks at frames of it, and renders it into a folder
  of your workspace. The answer plays the video.
- Any shape: a ratio (`9:16`, `1:1`, `4:5`, `16:9`, or any `a:b`) or a size in pixels
  (`1080x1350`).
- A voice-over, spoken by Gemini. The length of each scene follows its voice.
- The video is a [HyperFrames](https://github.com/heygen-com/hyperframes) composition: HTML,
  CSS and GSAP on one timeline, with pictures drawn as SVG.
- Files that come with a request (a logo, a picture, footage, a document) are used in the
  video.
- Pictures that code draws badly (a scene like a photograph, a texture, a character) are made
  by a model: the workspace's own chat endpoint when it makes pictures, else Gemini's Nano
  Banana.
- Footage, sound and pictures you gave can be changed: cut to a part, cropped, resized, sped
  up, slowed down, made louder or softer, and a picture changed by words. The agent gives the
  changed file back when that is what you asked for.
- **Motion** in the sidebar is its own page: the video being worked on, the frames the agent
  looked at last, and what is going on now, with the talk with the agent beside it.
- You show what is wrong by drawing on a frame of the result: an area, an arrow or a line, each
  with a note. The agent finds the elements under your drawing and changes them.

The agent is not the workspace's own agent. It has its own instructions, its own tools and its
own thread, and Otake runs it with the workspace's chat model. Needs Otake 0.14.1 or later.

## What it needs

On the machine that runs Otake:

| Program | For |
|---|---|
| Node.js 22 or later | runs HyperFrames |
| FFmpeg | writes the video file |
| Python 3 | installs the bikinmotion skills |
| Git | fetches the HyperFrames skills |

A browser to render with is fetched by HyperFrames when the machine has none.

This plugin is a program, not a module in Otake's sandbox: it starts Node, a browser and
FFmpeg. It runs with the rights of whoever runs Otake, and Otake says so before you install it.

## Set up

1. In Otake open **Settings, Plugin marketplace** and install **Motion**.
2. In the plugin's settings paste a **Gemini API key** (from
   [Google AI Studio](https://aistudio.google.com/apikey)). It pays for the voice-over and for
   looking at frames.
3. In the workspace open **Settings, Plugins**, switch Motion on, and hand it a folder: that
   is where videos go.
4. In the same place choose **Install**. It fetches HyperFrames, its browser and its skills,
   and takes a few minutes the first time. The table shows what was found.
5. Open **Motion** in the sidebar and ask for a video in the chat beside the page. (Or open
   the **Agent** page and choose **Motion** in the composer.)

The chat model has to be one that stays on a long job: a video is some dozens of steps. Set a
model for Motion alone in **Settings, Agent** when the workspace's own is a small one.

### Pictures

`motion_image` asks the workspace's chat endpoint first, on the route OpenAI-compatible
servers have for pictures (`/images/generations`). Otake sends that request with the
workspace's key. Name the model in the plugin's settings (**Picture model of the workspace's
chat endpoint**, for example `cx/gpt-6-luna` or `gpt-image-1`); with none named the workspace's
chat model is tried once. When the endpoint makes no pictures, Gemini's picture model does
(`gemini-3.1-flash-image`, Nano Banana), with the Gemini key.

### bikinmotion (optional)

With a [bikinmotion](https://bikinmotion.id) account the agent also reads its catalog of hooks,
structures and visual treatments, and its skills on how a video is planned.

1. In **Settings, Plugins**, Motion, choose **Sign in**. Otake registers itself with
   bikinmotion and sends you there to allow it. There is no client id to fill in.
2. Choose **Install bikinmotion skills**.

What the agent can read is what the plan of that account opens.

## Skills

The agent reads skills before it writes.

| Skill | From | Kept where |
|---|---|---|
| `qwen-svg-style` | this repository (the author's own) | in the plugin |
| `hyperframes` and its companions | the HyperFrames repository, at the version of the installed command line | fetched on each installation |
| `bikin-*` | bikinmotion, with the account that is signed in | installed on each installation by bikinmotion's own updater |

Only the first is part of this repository. The catalog of bikinmotion is read through its own
tools, one item at a time, and never stored.

## What goes where

- **Projects** (the code of each video) are in the plugin's own folder on the machine, apart
  for each workspace. They go when the plugin is removed.
- **Videos** you asked for are written into the folder of the workspace you handed to Motion,
  as `<folder>/<project>/<name>.mp4`, and have their history there like any file.
- **Caches** of HyperFrames (its browser, fonts) and of npm are in `~/.cache/otake-motion` of
  the account that runs Otake. HyperFrames runs a browser only from a folder nobody else can
  change, which is why they are not in Otake's data folder.

Through Otake the plugin reaches `generativelanguage.googleapis.com` (Gemini),
`bikinmotion.id`, and the chat endpoint of the workspace it is switched on in (for pictures). The Gemini key is put into the request by Otake and never read by the
plugin. As a program it also reaches, by itself, the npm registry and GitHub when it installs,
and whatever a composition loads when it renders (GSAP comes from a CDN).

## Settings

| Setting | |
|---|---|
| Gemini API key | secret |
| Voice model | default `gemini-3.8-flash-tts` |
| Voice | a Gemini voice name, default `Kore` |
| Model that looks at frames | default `gemini-3.8-flash` |
| Picture model of the workspace's chat endpoint | empty: the chat model is tried, then Gemini |
| Gemini picture model | default `gemini-3.1-flash-image` |
| Folders with node, ffmpeg, python3 and git | when Otake does not find them, for example `/opt/homebrew/bin` |

## The agent's tools

| Tool | What it does |
|---|---|
| `skill_list`, `skill_read` | the skills, and one file of one |
| `recipes`, `recipe` | the bikinmotion catalog, one item at a time |
| `project_new`, `project_list` | a project: its name, size, length and frame rate |
| `file_list`, `file_read`, `file_write`, `file_edit`, `file_remove` | the files of a project |
| `reference_add` | brings a file of the request into the project |
| `speak` | a line of the voice-over, and how long it is |
| `check` | what the HyperFrames checks find |
| `look` | frames at given times, described by a model that sees |
| `image` | a picture made by a model, or a picture of the project changed by words |
| `media_edit` | a changed copy of footage, sound or a picture: cut, cropped, resized, faster, slower, louder, softer |
| `export` | a file of the project, put into the workspace |
| `see` | a picture of the project or of the request, described the same way |
| `locate` | the elements under the points of a drawing |
| `render` | the video, into the workspace: clear while it is worked on, final when you ask for it |
| `wait` | waits for a render, an edit or an installation that is still going |

These tools are the agent's alone: the workspace's own agent and MCP clients are not given
them.

## Building

```sh
cargo test
cargo build --release
```

A release is a tag `v<version>` that matches `plugin.toml`: the workflow builds the program for
Linux (x86_64) and macOS (Apple silicon) and publishes it with `plugin.toml` and `SHA256SUMS`,
which is what Otake installs from.

## License

MIT. HyperFrames is Apache-2.0 and belongs to HeyGen. The bikinmotion catalog and skills
belong to bikinmotion.
