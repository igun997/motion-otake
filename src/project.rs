//! A video is a project: a HyperFrames folder in the plugin's own data folder. The agent
//! writes its files through the tools here; nothing of a project is in the workspace until a
//! render puts a video there.

use std::path::{Path, PathBuf};
use std::time::Duration;

use otake_plugin_sdk::{host, tools, Error, Result};
use serde::{Deserialize, Serialize};

use crate::{paths, run, setup, text};

/// The largest text file the agent writes in one call.
const MOST_TEXT: usize = 600_000;
/// The shorter side of a size given as a ratio.
const SHORT_SIDE: f64 = 1080.0;

/// What a project is, kept beside its files.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct About {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// Where the last render is in the workspace, once there is one.
    #[serde(default)]
    pub rendered: Option<String>,
    /// Where the frames of the last look are in the workspace, as one picture.
    #[serde(default)]
    pub frames: Option<String>,
}

impl About {
    pub fn load(folder: &Path) -> About {
        std::fs::read_to_string(folder.join("motion.json"))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or(About {
                width: 1920,
                height: 1080,
                fps: 30,
                rendered: None,
                frames: None,
            })
    }

    pub fn save(&self, folder: &Path) -> Result<()> {
        let text =
            serde_json::to_string_pretty(self).map_err(|e| Error::internal(e.to_string()))?;
        std::fs::write(folder.join("motion.json"), text)
            .map_err(|e| Error::internal(format!("cannot keep the project's size: {e}")))
    }
}

fn even(side: f64) -> u32 {
    let side = side.round().clamp(240.0, 4096.0) as u32;
    side - side % 2
}

/// A size in pixels from what a person or a model wrote: `1080x1350`, a ratio such as `9:16`
/// (the shorter side is 1080), or a word for a common one.
pub fn size(asked: &str) -> Result<(u32, u32)> {
    let asked = asked.trim().to_ascii_lowercase();
    let asked = match asked.as_str() {
        "" | "vertical" | "portrait" | "story" | "reel" | "shorts" | "tiktok" => "9:16",
        "landscape" | "horizontal" | "wide" | "youtube" => "16:9",
        "square" => "1:1",
        "feed" => "4:5",
        other => other,
    };
    let numbers = |by: char| {
        let (a, b) = asked.split_once(by)?;
        let (a, b) = (a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?);
        (a > 0.0 && b > 0.0).then_some((a, b))
    };
    if let Some((width, height)) = numbers('x').or_else(|| numbers('×')) {
        if width < 240.0 || height < 240.0 || width > 4096.0 || height > 4096.0 {
            return Err(Error::invalid(
                "each side of a video is between 240 and 4096 pixels",
            ));
        }
        return Ok((even(width), even(height)));
    }
    if let Some((a, b)) = numbers(':').or_else(|| numbers('/')) {
        if a / b > 4.0 || b / a > 4.0 {
            return Err(Error::invalid(
                "a ratio is at most 4 to 1: give the size in pixels for a wider one",
            ));
        }
        return Ok(if a >= b {
            (even(SHORT_SIDE * a / b), even(SHORT_SIDE))
        } else {
            (even(SHORT_SIDE), even(SHORT_SIDE * b / a))
        });
    }
    Err(Error::invalid(
        "give the size as a ratio (`9:16`, `1:1`, `4:5`, `16:9`) or in pixels (`1080x1350`)",
    ))
}

/// Starts a project: the blank HyperFrames composition, set to the size, the frame rate and
/// the length asked for.
pub fn new(name: &str, asked: &str, seconds: f64, fps: u32) -> Result<String> {
    setup::ready()?;
    let slug = paths::slug(name)?;
    let (width, height) = size(asked)?;
    if !matches!(fps, 24 | 25 | 30 | 50 | 60) {
        return Err(Error::invalid("the frame rate is 24, 25, 30, 50 or 60"));
    }
    if !(1.0..=600.0).contains(&seconds) {
        return Err(Error::invalid("a video is between 1 and 600 seconds long"));
    }
    let projects = paths::projects()?;
    let folder = projects.join(&slug);
    if folder.exists() {
        return Err(Error::conflict(format!(
            "there is a project `{slug}` already: open it, or choose another name"
        )));
    }
    let made = run::run(
        setup::hyperframes(
            &projects,
            &["init", &slug, "--skip-skills", "--non-interactive"],
        )?,
        Duration::from_secs(120),
    )?;
    if !made.ok() || !folder.join("index.html").is_file() {
        let _ = std::fs::remove_dir_all(&folder);
        return Err(Error::unavailable(format!(
            "HyperFrames could not start the project: {}",
            made.said()
        )));
    }
    // The blank composition is 1920 by 1080 and ten seconds long.
    let index = folder.join("index.html");
    let blank = std::fs::read_to_string(&index)
        .map_err(|e| Error::internal(format!("cannot read the new composition: {e}")))?;
    let length = format!("{}", (seconds * 100.0).round() / 100.0);
    let sized = blank
        .replace(
            "width=1920, height=1080",
            &format!("width={width}, height={height}"),
        )
        .replace("width: 1920px", &format!("width: {width}px"))
        .replace("height: 1080px", &format!("height: {height}px"))
        .replace("data-width=\"1920\"", &format!("data-width=\"{width}\""))
        .replace("data-height=\"1080\"", &format!("data-height=\"{height}\""))
        .replace(
            "data-duration=\"10\"",
            &format!("data-duration=\"{length}\""),
        );
    std::fs::write(&index, sized)
        .map_err(|e| Error::internal(format!("cannot write the composition: {e}")))?;
    // Notes for coding agents that work in a terminal: this agent has the skills instead.
    for note in ["AGENTS.md", "CLAUDE.md"] {
        let _ = std::fs::remove_file(folder.join(note));
    }
    About {
        width,
        height,
        fps,
        rendered: None,
        frames: None,
    }
    .save(&folder)?;
    Ok(format!(
        "Made the project `{slug}`: {width}x{height} pixels, {fps} frames a second, {length} s. \
         Its composition is `index.html`: read it with `motion_file_read`, then write the video into it."
    ))
}

/// When something of a project was last written: the newest of its composition, what is kept
/// about it, and its scenes.
fn touched(folder: &Path) -> std::time::SystemTime {
    let scenes = std::fs::read_dir(folder.join("compositions"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path());
    [folder.join("index.html"), folder.join("motion.json")]
        .into_iter()
        .chain(scenes)
        .filter_map(|file| std::fs::metadata(file).ok()?.modified().ok())
        .max()
        .unwrap_or(std::time::UNIX_EPOCH)
}

/// The projects of this workspace by name, the one worked on last first.
pub fn all() -> Result<Vec<(String, About)>> {
    let mut found = Vec::new();
    if let Ok(folders) = std::fs::read_dir(paths::projects()?) {
        for entry in folders.flatten() {
            let folder = entry.path();
            if folder.join("index.html").is_file() {
                found.push((
                    touched(&folder),
                    entry.file_name().to_string_lossy().into_owned(),
                    About::load(&folder),
                ));
            }
        }
    }
    found.sort_by_key(|found| std::cmp::Reverse(found.0));
    Ok(found
        .into_iter()
        .map(|(_, name, about)| (name, about))
        .collect())
}

/// The projects of this workspace, newest first.
pub fn list() -> Result<String> {
    let lines: Vec<String> = all()?
        .into_iter()
        .take(40)
        .map(|(name, about)| {
            let rendered = about.rendered.map_or_else(
                || "not rendered yet".to_owned(),
                |path| format!("last render: {path}"),
            );
            format!(
                "- {name}: {}x{}, {} fps, {rendered}",
                about.width, about.height, about.fps
            )
        })
        .collect();
    if lines.is_empty() {
        return Ok("There is no project yet. Make one with `motion_project_new`.".to_owned());
    }
    Ok(lines.join("\n"))
}

fn walk(folder: &Path, below: &str, found: &mut Vec<(String, u64)>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if matches!(
            name.as_str(),
            ".hyperframes" | "node_modules" | ".git" | "motion.json"
        ) {
            continue;
        }
        let path = if below.is_empty() {
            name
        } else {
            format!("{below}/{name}")
        };
        match entry.metadata() {
            Ok(meta) if meta.is_dir() => walk(&entry.path(), &path, found),
            Ok(meta) => found.push((path, meta.len())),
            Err(_) => {}
        }
    }
}

/// The files of a project with their sizes.
pub fn files(project: &str) -> Result<String> {
    let folder = paths::project(project)?;
    let about = About::load(&folder);
    let mut found = Vec::new();
    walk(&folder, "", &mut found);
    found.sort();
    let lines: Vec<String> = found
        .iter()
        .take(300)
        .map(|(path, bytes)| {
            // A sound file says how long it plays: a scene is timed to its voice.
            let length = path
                .ends_with(".wav")
                .then(|| std::fs::read(folder.join(path)).ok())
                .flatten()
                .and_then(|file| crate::gemini::seconds(&file))
                .map_or_else(String::new, |seconds| format!(", {seconds:.2} s"));
            format!("- {path} ({}{length})", text::size(*bytes))
        })
        .collect();
    Ok(format!(
        "{project}: {}x{}, {} fps\n{}",
        about.width,
        about.height,
        about.fps,
        lines.join("\n")
    ))
}

fn file(project: &str, path: &str) -> Result<PathBuf> {
    paths::inside(&paths::project(project)?, path)
}

/// A text file of a project, in parts when it is long.
pub fn read(project: &str, path: &str, part: usize) -> Result<String> {
    let file = file(project, path)?;
    if !text::readable(path) {
        let bytes = std::fs::metadata(&file)
            .map_err(|_| Error::not_found(format!("the project has no file `{path}`")))?
            .len();
        return Ok(format!(
            "`{path}` is not text ({}). Use `motion_look` to see how it shows in the video.",
            text::size(bytes)
        ));
    }
    let content = std::fs::read_to_string(&file)
        .map_err(|_| Error::not_found(format!("the project has no text file `{path}`")))?;
    Ok(text::part(&content, part))
}

/// Writes a text file of a project whole.
pub fn write(project: &str, path: &str, content: &str) -> Result<String> {
    let file = file(project, path)?;
    if !text::readable(path) {
        return Err(Error::invalid(format!(
            "`{path}` is not a kind of text file a composition is made of"
        )));
    }
    if content.len() > MOST_TEXT {
        return Err(Error::invalid(
            "the file is too large to write at once: split the composition into scenes",
        ));
    }
    if let Some(parent) = file.parent() {
        paths::made(parent.to_path_buf())?;
    }
    std::fs::write(&file, content)
        .map_err(|e| Error::internal(format!("cannot write `{path}`: {e}")))?;
    Ok(format!(
        "Wrote `{path}` ({} lines).",
        content.lines().count()
    ))
}

/// Replaces `old` with `new` in a text file. `old` has to be there exactly once, unless every
/// place is meant.
pub fn edit(project: &str, path: &str, old: &str, new: &str, every: bool) -> Result<String> {
    let file = file(project, path)?;
    let content = std::fs::read_to_string(&file)
        .map_err(|_| Error::not_found(format!("the project has no text file `{path}`")))?;
    if old.is_empty() {
        return Err(Error::invalid("say which text to replace"));
    }
    let places = content.matches(old).count();
    match places {
        0 => {
            return Err(Error::invalid(format!(
                "`{path}` does not have that text. Read the file again and copy the text as it is there."
            )))
        }
        1 => {}
        _ if every => {}
        many => {
            return Err(Error::invalid(format!(
                "that text is in `{path}` {many} times: give more of the lines around it, or set `every`"
            )))
        }
    }
    std::fs::write(&file, content.replace(old, new))
        .map_err(|e| Error::internal(format!("cannot write `{path}`: {e}")))?;
    Ok(format!("Changed `{path}` in {places} place(s)."))
}

/// Removes a file of a project.
pub fn remove(project: &str, path: &str) -> Result<String> {
    let file = file(project, path)?;
    if path.trim().trim_start_matches("./") == "index.html" {
        return Err(Error::invalid("a project keeps its `index.html`"));
    }
    std::fs::remove_file(&file)
        .map_err(|_| Error::not_found(format!("the project has no file `{path}`")))?;
    Ok(format!("Removed `{path}`."))
}

/// What ffprobe says of a media file, in one line.
pub fn probe(file: &Path) -> Option<String> {
    let mut command = run::command("ffprobe").ok()?;
    command
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration:stream=codec_type,width,height",
            "-of",
            "json",
        ])
        .arg(file);
    let done = run::run(command, Duration::from_secs(30)).ok()?;
    let said: serde_json::Value = serde_json::from_str(&done.out).ok()?;
    let mut parts = Vec::new();
    let streams = said["streams"].as_array().cloned().unwrap_or_default();
    if let Some(video) = streams
        .iter()
        .find(|stream| stream["codec_type"] == "video")
    {
        if let (Some(width), Some(height)) = (video["width"].as_u64(), video["height"].as_u64()) {
            parts.push(format!("{width}x{height}"));
        }
    }
    if streams.iter().any(|stream| stream["codec_type"] == "audio") {
        parts.push("with sound".to_owned());
    }
    if let Some(seconds) = said["format"]["duration"]
        .as_str()
        .and_then(|seconds| seconds.parse::<f64>().ok())
        .filter(|seconds| *seconds > 0.05)
    {
        parts.push(format!("{seconds:.2} s"));
    }
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// Brings a file into a project's `assets` folder: one that came with the request, or one of
/// a folder the workspace handed to the plugin.
pub fn reference(project: &str, path: &str, name: &str) -> Result<String> {
    let folder = paths::project(project)?;
    let path = path.trim().trim_start_matches('/');
    // A file that came with the request is lent under a name of its own for this call.
    let lent = tools::attached()
        .into_iter()
        .find(|attached| attached.path == path)
        .map(|attached| attached.file);
    let place = host::files::locate(lent.as_deref().unwrap_or(path)).map_err(|e| {
        Error::not_found(format!(
            "`{path}` is neither a file that came with this request nor in a folder handed to \
             Motion ({})",
            e.message
        ))
    })?;
    let base = match name.trim() {
        "" => path.rsplit('/').next().unwrap_or(path),
        name => name,
    };
    let kept: String = base
        .chars()
        .map(|letter| match letter {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '.' | '-' | '_' => letter,
            _ => '-',
        })
        .collect();
    let to = format!("assets/{}", kept.trim_matches(['-', '.']));
    let file = paths::inside(&folder, &to)?;
    paths::made(folder.join("assets"))?;
    std::fs::copy(&place, &file)
        .map_err(|e| Error::internal(format!("cannot copy `{path}` into the project: {e}")))?;
    let bytes = std::fs::metadata(&file).map(|meta| meta.len()).unwrap_or(0);
    let about = probe(&file).map_or_else(String::new, |about| format!(", {about}"));
    Ok(format!(
        "`{path}` is in the project as `{to}` ({}{about}). Use that path in the composition.",
        text::size(bytes)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_is_read_from_a_ratio_pixels_or_a_word() {
        assert_eq!(size("9:16").unwrap(), (1080, 1920));
        assert_eq!(size("16:9").unwrap(), (1920, 1080));
        assert_eq!(size("1:1").unwrap(), (1080, 1080));
        assert_eq!(size("4:5").unwrap(), (1080, 1350));
        assert_eq!(size("21:9").unwrap(), (2520, 1080));
        assert_eq!(size("3/4").unwrap(), (1080, 1440));
        assert_eq!(size("1080x1350").unwrap(), (1080, 1350));
        assert_eq!(size(" 721 x 1281 ").unwrap(), (720, 1280));
        assert_eq!(size("vertical").unwrap(), (1080, 1920));
        assert_eq!(size("square").unwrap(), (1080, 1080));
        assert_eq!(size("").unwrap(), (1080, 1920));
        assert!(size("100x100").is_err());
        assert!(size("9000x1080").is_err());
        assert!(size("10:1").is_err());
        assert!(size("big").is_err());
    }
}
