//! Changing a file of a project that is not code: footage, sound or a picture is cut, cropped,
//! resized, sped up or slowed down, or made louder or softer, with FFmpeg. And giving a file of
//! a project to the workspace, for the person who wants the changed file itself.

use std::path::Path;
use std::process::Command;

use otake_plugin_sdk::{host, Error, Result};

use crate::{paths, project, render, run, text};

/// What kind of file an ending says it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Video,
    Sound,
    Picture,
}

fn kind(path: &str) -> Option<Kind> {
    let ending = path.rsplit('.').next()?.to_ascii_lowercase();
    match ending.as_str() {
        "mp4" | "mov" | "m4v" | "webm" | "mkv" => Some(Kind::Video),
        "wav" | "mp3" | "m4a" | "aac" | "ogg" | "flac" => Some(Kind::Sound),
        "png" | "jpg" | "jpeg" | "webp" => Some(Kind::Picture),
        _ => None,
    }
}

/// What to change. Whatever is left out stays as it is.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Change {
    /// From which second, and to which.
    pub start: Option<f64>,
    pub end: Option<f64>,
    /// The part to keep, as fractions of the width and the height: left, top, right, bottom.
    pub crop: Option<[f64; 4]>,
    /// How wide it becomes in pixels; the height follows.
    pub width: Option<f64>,
    /// How fast it plays: 2 is twice as fast.
    pub speed: Option<f64>,
    /// How loud: 1 as it is, 0 without sound.
    pub volume: Option<f64>,
}

/// An edit that was started: where its result is.
pub struct Edit {
    pub project: String,
    /// The new file, from the project's folder.
    pub file: String,
}

/// `atempo` takes 0.5 to 2 at a time: a speed outside of that is two of them in a row.
fn tempo(speed: f64) -> String {
    if (0.5..=2.0).contains(&speed) {
        format!("atempo={speed}")
    } else {
        let half = speed.sqrt();
        format!("atempo={half},atempo={half}")
    }
}

/// The arguments FFmpeg gets between its input and its output.
fn arguments(kind: Kind, to: Kind, change: &Change) -> Result<Vec<String>> {
    let mut args = Vec::new();
    let mut seen = Vec::new();
    let mut heard = Vec::new();
    if let Some([left, top, right, bottom]) = change.crop {
        let sound = [left, top, right, bottom]
            .iter()
            .all(|side| (0.0..=1.0).contains(side));
        if !sound || right - left < 0.02 || bottom - top < 0.02 {
            return Err(Error::invalid(
                "crop is [left, top, right, bottom] in fractions of the width and the height, \
                 such as [0.1, 0, 0.9, 1]",
            ));
        }
        seen.push(format!(
            "crop=iw*{:.4}:ih*{:.4}:iw*{left:.4}:ih*{top:.4}",
            right - left,
            bottom - top
        ));
    }
    if let Some(width) = change.width {
        if !(16.0..=7680.0).contains(&width) {
            return Err(Error::invalid("width is in pixels, from 16 to 7680"));
        }
        seen.push(format!("scale={}:-2", (width / 2.0).round() as u32 * 2));
    }
    if let Some(speed) = change.speed {
        if !(0.25..=4.0).contains(&speed) {
            return Err(Error::invalid(
                "speed is from 0.25 (a quarter) to 4 (four times as fast)",
            ));
        }
        if kind == Kind::Picture {
            return Err(Error::invalid("a picture has no speed"));
        }
        seen.push(format!("setpts=PTS/{speed}"));
        heard.push(tempo(speed));
    }
    let silent = change.volume == Some(0.0);
    if let Some(volume) = change.volume.filter(|volume| *volume != 0.0) {
        if !(0.05..=8.0).contains(&volume) {
            return Err(Error::invalid(
                "volume is 0 for no sound, or from 0.05 to 8 (1 leaves it as it is)",
            ));
        }
        heard.push(format!("volume={volume}"));
    }
    if change.volume.is_some() && kind == Kind::Picture {
        return Err(Error::invalid("a picture has no sound"));
    }
    if silent && kind == Kind::Sound {
        return Err(Error::invalid("a sound file without sound is no file"));
    }
    if let (Some(start), Some(end)) = (change.start, change.end) {
        if end - start < 0.05 {
            return Err(Error::invalid("end is after start"));
        }
    }
    if kind == Kind::Picture && (change.start.is_some() || change.end.is_some()) {
        return Err(Error::invalid("a picture has no start and no end"));
    }
    if let Some(end) = change.end {
        // The input was sought to `start`, so what is asked for is a length.
        args.extend([
            "-t".to_owned(),
            format!("{:.3}", end - change.start.unwrap_or(0.0)),
        ]);
    }
    match to {
        Kind::Video => {
            // A frame of a video has even sides.
            seen.push("scale=trunc(iw/2)*2:trunc(ih/2)*2".to_owned());
            args.extend(["-vf".to_owned(), seen.join(",")]);
            // A key frame every second: a composition seeks into footage.
            for arg in [
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-crf",
                "18",
                "-preset",
                "veryfast",
                "-g",
                "30",
                "-movflags",
                "+faststart",
            ] {
                args.push(arg.to_owned());
            }
            if silent {
                args.push("-an".to_owned());
            } else {
                if !heard.is_empty() {
                    args.extend(["-af".to_owned(), heard.join(",")]);
                }
                args.extend(["-c:a".to_owned(), "aac".to_owned()]);
            }
        }
        Kind::Sound => {
            args.push("-vn".to_owned());
            if !heard.is_empty() {
                args.extend(["-af".to_owned(), heard.join(",")]);
            }
        }
        Kind::Picture => {
            if !seen.is_empty() {
                args.extend(["-vf".to_owned(), seen.join(",")]);
            }
            args.extend(["-frames:v".to_owned(), "1".to_owned()]);
        }
    }
    Ok(args)
}

/// The command that makes a changed copy of a file of a project.
///
/// `name` is the new file's name without an ending. A video gives an MP4; sound and pictures
/// keep their kind. With `still`, a video gives the one frame at `start` as a picture.
pub fn start(
    project: &str,
    path: &str,
    name: &str,
    change: &Change,
    still: bool,
) -> Result<(Command, Edit)> {
    let folder = paths::project(project)?;
    let from = paths::inside(&folder, path)?;
    if !from.is_file() {
        return Err(Error::not_found(format!(
            "there is no `{path}` in the project: see `motion_file_list`"
        )));
    }
    let kind = kind(path).ok_or_else(|| {
        Error::invalid(format!(
            "`{path}` is not footage, sound or a picture this tool changes"
        ))
    })?;
    let to = match (kind, still) {
        (Kind::Video, true) => Kind::Picture,
        (_, true) => return Err(Error::invalid("only a video gives a still")),
        (kind, false) => kind,
    };
    if *change == Change::default() && !still {
        return Err(Error::invalid(
            "say what to change: start, end, crop, width, speed or volume",
        ));
    }
    let ending = match to {
        Kind::Video => "mp4".to_owned(),
        Kind::Picture if still => "jpg".to_owned(),
        _ => path
            .rsplit('.')
            .next()
            .unwrap_or("bin")
            .to_ascii_lowercase(),
    };
    let below = match Path::new(path.trim()).parent().and_then(Path::to_str) {
        Some(below) if !below.is_empty() => below.to_owned(),
        _ => "assets".to_owned(),
    };
    let file = format!("{below}/{}.{ending}", paths::slug(name)?);
    let out = paths::inside(&folder, &file)?;
    if out == from {
        return Err(Error::invalid(
            "give the changed file a name of its own: the one it is made from stays",
        ));
    }
    let mut command = run::command("ffmpeg")?;
    command.args(["-v", "error", "-y"]);
    if let Some(start) = change.start {
        if start < 0.0 {
            return Err(Error::invalid("start is not before 0"));
        }
        command.args(["-ss", &format!("{start:.3}")]);
    }
    let mut change = change.clone();
    if still {
        // One frame: there is nothing to play, so no end, no speed and no sound.
        change.end = None;
        change.speed = None;
        change.volume = None;
    }
    command.arg("-i").arg(&from);
    command.args(arguments(kind, to, &change)?);
    command.arg(&out);
    let _ = std::fs::remove_file(&out);
    Ok((
        command,
        Edit {
            project: paths::slug(project)?,
            file,
        },
    ))
}

/// Says what an edit made.
pub fn finish(edit: &Edit, done: &run::Done) -> Result<String> {
    let folder = paths::project(&edit.project)?;
    let file = folder.join(&edit.file);
    let bytes = std::fs::metadata(&file).map(|meta| meta.len()).unwrap_or(0);
    if !done.ok() || bytes == 0 {
        let _ = std::fs::remove_file(&file);
        return Err(Error::unavailable(format!(
            "FFmpeg could not make it: {}",
            done.said()
        )));
    }
    let about = project::probe(&file).map_or_else(String::new, |about| format!("{about}, "));
    Ok(format!(
        "Made `{}` ({about}{}). The file it was made from is as it was.",
        edit.file,
        text::size(bytes)
    ))
}

/// Puts a file of a project into the workspace: beside the project's renders, or at `to`,
/// a path in a folder handed to Motion, which replaces what is there.
pub fn export(project: &str, path: &str, to: &str) -> Result<String> {
    let folder = paths::project(project)?;
    let file = paths::inside(&folder, path)?;
    if !file.is_file() {
        return Err(Error::not_found(format!(
            "there is no `{path}` in the project: see `motion_file_list`"
        )));
    }
    let to = match to.trim().trim_matches('/') {
        "" => format!(
            "{}/{}/{}",
            render::output()?,
            paths::slug(project)?,
            path.trim().rsplit('/').next().unwrap_or(path)
        ),
        to => to.to_owned(),
    };
    host::files::store(&to, &file.to_string_lossy())?;
    Ok(format!(
        "`{path}` is in the workspace as `{to}`. A picture, a video or sound is shown to the \
         person with a media block whose path is exactly that."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn joined(kind: Kind, to: Kind, change: &Change) -> String {
        arguments(kind, to, change).expect("sound").join(" ")
    }

    #[test]
    fn a_cut_and_a_crop_of_footage_become_ffmpeg_arguments() {
        let change = Change {
            start: Some(2.0),
            end: Some(6.5),
            crop: Some([0.25, 0.0, 0.75, 1.0]),
            width: Some(1081.0),
            ..Change::default()
        };
        let said = joined(Kind::Video, Kind::Video, &change);
        assert!(said.starts_with("-t 4.500 -vf crop=iw*0.5000:ih*1.0000:iw*0.2500:ih*0.0000,scale=1082:-2,scale=trunc(iw/2)*2:trunc(ih/2)*2 "), "{said}");
        assert!(said.ends_with("-c:a aac"), "{said}");
    }

    #[test]
    fn speed_and_loudness_change_sound_too() {
        let fast = Change {
            speed: Some(4.0),
            volume: Some(0.5),
            ..Change::default()
        };
        assert_eq!(
            joined(Kind::Sound, Kind::Sound, &fast),
            "-vn -af atempo=2,atempo=2,volume=0.5"
        );
        let mute = Change {
            volume: Some(0.0),
            ..Change::default()
        };
        assert!(joined(Kind::Video, Kind::Video, &mute).ends_with("-an"));
        assert!(arguments(Kind::Sound, Kind::Sound, &mute).is_err());
    }

    #[test]
    fn what_a_file_cannot_take_is_refused() {
        let speed = Change {
            speed: Some(2.0),
            ..Change::default()
        };
        assert!(arguments(Kind::Picture, Kind::Picture, &speed).is_err());
        let inside_out = Change {
            crop: Some([0.8, 0.0, 0.2, 1.0]),
            ..Change::default()
        };
        assert!(arguments(Kind::Picture, Kind::Picture, &inside_out).is_err());
        let backwards = Change {
            start: Some(5.0),
            end: Some(3.0),
            ..Change::default()
        };
        assert!(arguments(Kind::Video, Kind::Video, &backwards).is_err());
        assert_eq!(kind("assets/Clip.MOV"), Some(Kind::Video));
        assert_eq!(kind("notes.txt"), None);
    }
}
