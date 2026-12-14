//! Checking, looking at and rendering a project with HyperFrames.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use otake_plugin_sdk::{host, Error, Result, Value};

use crate::project::About;
use crate::{gemini, paths, run, setup, text};

/// The most frames looked at in one call.
const MOST_FRAMES: usize = 8;

/// The JSON a HyperFrames command printed, which may stand after other lines.
fn printed(out: &str) -> Option<Value> {
    let from = out.find('{')?;
    let to = out.rfind('}')?;
    serde_json::from_str(out.get(from..=to)?).ok()
}

/// What the HyperFrames checks say of a project: the errors and warnings, each with where it
/// is and how to mend it.
pub fn check(project: &str) -> Result<String> {
    let folder = paths::project(project)?;
    let done = run::run(
        setup::hyperframes(&folder, &["check", "--json"])?,
        Duration::from_secs(300),
    )?;
    let Some(report) = printed(&done.out) else {
        return Err(Error::unavailable(format!(
            "the check did not finish: {}",
            done.said()
        )));
    };
    if let Some(message) = report["error"]["message"].as_str() {
        return Err(Error::unavailable(format!("the check failed: {message}")));
    }
    let (mut errors, mut warnings, mut lines) = (0, 0, Vec::new());
    for part in [
        "lint", "runtime", "layout", "motion", "contrast", "craft", "audio",
    ] {
        for finding in report[part]["findings"].as_array().into_iter().flatten() {
            let severity = finding["severity"].as_str().unwrap_or("warning");
            match severity {
                "error" => errors += 1,
                "warning" => warnings += 1,
                _ => continue,
            }
            let said = |key: &str| finding[key].as_str().unwrap_or_default();
            let mut line = format!("- {severity}, {part}, {}", said("code"));
            if let Some(time) = finding["time"].as_f64() {
                line.push_str(&format!(" at {time} s"));
            }
            for (key, label) in [("selector", "on"), ("sourceFile", "in")] {
                if !said(key).is_empty() {
                    line.push_str(&format!(" {label} `{}`", said(key)));
                }
            }
            line.push_str(&format!(": {}", said("message")));
            if !said("fixHint").is_empty() {
                line.push_str(&format!(" Fix: {}", said("fixHint")));
            }
            if let Some(colour) = finding["suggestedColor"].as_str() {
                line.push_str(&format!(" A colour that passes: {colour}."));
            }
            lines.push(line);
        }
    }
    lines.truncate(40);
    let head = format!("Check of `{project}`: {errors} error(s), {warnings} warning(s).");
    if lines.is_empty() {
        return Ok(format!("{head} Nothing to mend. Now `motion_look` at it."));
    }
    Ok(format!(
        "{head} Mend every error, and each warning that is not meant.\n{}",
        lines.join("\n")
    ))
}

/// A frame as a JPEG no larger than a model needs to read it.
fn small(frame: &Path) -> Result<Vec<u8>> {
    let jpeg = paths::scratch()?.join(format!(
        "frame-{:x}-{}.jpg",
        host::now(),
        frame.file_stem().unwrap_or_default().to_string_lossy()
    ));
    let mut command = run::command("ffmpeg")?;
    command
        .args(["-v", "error", "-y", "-i"])
        .arg(frame)
        .args([
            "-vf",
            "scale=w=1024:h=1024:force_original_aspect_ratio=decrease",
            "-q:v",
            "4",
        ])
        .arg(&jpeg);
    run::run(command, Duration::from_secs(60))?.checked("making a frame smaller")?;
    let bytes =
        std::fs::read(&jpeg).map_err(|e| Error::internal(format!("cannot read a frame: {e}")))?;
    let _ = std::fs::remove_file(&jpeg);
    Ok(bytes)
}

/// Takes frames of a project at `times` and has the model that sees say what is on them and
/// what is wrong with them. This is how an agent that writes a video sees it.
pub fn look(project: &str, times: &[f64], question: &str) -> Result<String> {
    let folder = paths::project(project)?;
    let about = About::load(&folder);
    if times.is_empty() || times.len() > MOST_FRAMES {
        return Err(Error::invalid(format!(
            "name 1 to {MOST_FRAMES} times in seconds to look at"
        )));
    }
    if times.iter().any(|time| !(0.0..=3600.0).contains(time)) {
        return Err(Error::invalid(
            "a time is in seconds from the start of the video",
        ));
    }
    let at = times
        .iter()
        .map(|time| format!("{}", (time * 1000.0).round() / 1000.0))
        .collect::<Vec<_>>()
        .join(",");
    let done = run::run(
        setup::hyperframes(&folder, &["snapshot", "--at", &at, "--no-end", "--json"])?,
        Duration::from_secs(300),
    )?;
    let taken = printed(&done.out);
    // The frames as one picture go to the workspace: the page of the plugin shows a person
    // what the agent just looked at. Without a folder to put it in, the look goes on.
    if let Some(sheet) = taken
        .as_ref()
        .and_then(|said| said["contactSheets"][0].as_str())
    {
        if let (Ok(output), Ok(slug)) = (output(), paths::slug(project)) {
            let to = format!("{output}/{slug}/{slug}-frames.jpg");
            if host::files::store(&to, sheet).is_ok() {
                let mut kept = About::load(&folder);
                kept.frames = Some(to);
                let _ = kept.save(&folder);
            }
        }
    }
    let frames: Vec<(f64, String)> = taken
        .and_then(|said| said["frames"].as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|frame| Some((frame["time"].as_f64()?, frame["path"].as_str()?.to_owned())))
        .collect();
    if frames.is_empty() {
        return Err(Error::unavailable(format!(
            "no frame could be taken: {}. Run `motion_check` and mend what it finds.",
            done.said()
        )));
    }
    let mut pictures = Vec::new();
    for (time, frame) in &frames {
        pictures.push((format!("Frame at {time} s:"), small(Path::new(frame))?));
    }
    let asked = match question.trim() {
        "" => String::new(),
        question => format!("\n\nThe agent also asks: {question}"),
    };
    let prompt = format!(
        "These are frames of a motion video of {}x{} pixels, each after a line that says its \
         time. An agent wrote this video as code and cannot see it: you are its eyes. For each \
         frame say plainly what is on screen: the text as it is written, the shapes and \
         pictures and where they stand, the colours. Then list every defect you see: text cut \
         off or outside the frame, elements that overlap and should not, text too small to read \
         on a phone or with poor contrast, an empty or unfinished frame, things out of line, a \
         picture that did not load, something that looks like a placeholder. Say where each \
         defect is. Do not praise. When a frame has no defect, say so in one line.{asked}",
        about.width, about.height
    );
    let seen = gemini::see(&pictures, &prompt)?;
    Ok(text::part(&seen, 1))
}

/// Shows a picture to the model that sees: a file of a project (a picture that was made or
/// brought in), one that came with the request (a reference, a frame a person drew on), or
/// one of a folder handed to the plugin.
pub fn see(project: &str, path: &str, question: &str) -> Result<String> {
    let path = path.trim().trim_start_matches('/');
    let place = if project.trim().is_empty() {
        let lent = otake_plugin_sdk::tools::attached()
            .into_iter()
            .find(|attached| attached.path == path)
            .map(|attached| attached.file);
        host::files::locate(lent.as_deref().unwrap_or(path)).map_err(|e| {
            Error::not_found(format!(
                "`{path}` is neither a file that came with this request nor in a folder handed \
                 to Motion ({}). For a file of a project, name the project too.",
                e.message
            ))
        })?
    } else {
        let file = paths::inside(&paths::project(project)?, path)?;
        if !file.is_file() {
            return Err(Error::not_found(format!(
                "the project has no file `{path}`"
            )));
        }
        file.to_string_lossy().into_owned()
    };
    let picture = small(Path::new(&place))?;
    let asked = match question.trim() {
        "" => String::new(),
        question => format!("\n\nThe agent asks: {question}"),
    };
    let prompt = format!(
        "An agent that makes motion videos was handed this picture and cannot see it: you are \
         its eyes. Say plainly what is on it: the text as written, the things shown and where \
         they stand, the colours and the style. When somebody drew on it (numbered outlines, \
         arrows, lines in a bright colour), say for each number what it marks or points at, \
         and from where to where an arrow or a line runs.{asked}"
    );
    let seen = gemini::see(&[(format!("The picture `{path}`:"), picture)], &prompt)?;
    Ok(text::part(&seen, 1))
}

/// A point on a frame, as fractions of its width and its height from the top left.
pub type Point = (f64, f64);

/// Where in the project's files an element with this selector is written.
fn written(folder: &Path, selector: &str) -> Option<String> {
    let name = selector.rsplit([' ', '>']).next()?.trim();
    let needle = match name.split_at_checked(1)? {
        ("#", id) => format!("id=\"{id}\""),
        (".", class) => class.split('.').next()?.to_owned(),
        _ => return None,
    };
    let mut files = Vec::new();
    collect(folder, "", &mut files);
    for file in files {
        let Ok(content) = std::fs::read_to_string(folder.join(&file)) else {
            continue;
        };
        if let Some(line) = content.lines().position(|line| line.contains(&needle)) {
            return Some(format!("{file} line {}", line + 1));
        }
    }
    None
}

fn collect(folder: &Path, below: &str, found: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name == "node_modules" || name == "renders" {
            continue;
        }
        let path = if below.is_empty() {
            name.clone()
        } else {
            format!("{below}/{name}")
        };
        if entry.path().is_dir() {
            collect(&entry.path(), &path, found);
        } else if name.ends_with(".html") || name.ends_with(".svg") {
            found.push(path);
        }
    }
}

/// The elements of a listing whose boxes hold `point`, the smallest first.
fn under(elements: &[Value], point: Point) -> Vec<&Value> {
    let side = |element: &Value, at: usize| element["box"][at].as_f64().unwrap_or(0.0);
    let area = |element: &Value| {
        (side(element, 2) - side(element, 0)) * (side(element, 3) - side(element, 1))
    };
    let mut found: Vec<&Value> = elements
        .iter()
        .filter(|element| {
            side(element, 0) <= point.0
                && point.0 <= side(element, 2)
                && side(element, 1) <= point.1
                && point.1 <= side(element, 3)
        })
        .collect();
    found.sort_by(|a, b| area(a).total_cmp(&area(b)));
    found
}

/// Which elements of a project are under the points of a drawing at a time: how the agent
/// learns what a person marked.
pub fn locate(project: &str, time: f64, points: &[Point]) -> Result<String> {
    let folder = paths::project(project)?;
    if points.is_empty() || points.len() > 40 {
        return Err(Error::invalid(
            "name 1 to 40 points, each as [x, y] in fractions",
        ));
    }
    if points
        .iter()
        .any(|(x, y)| !(0.0..=1.0).contains(x) || !(0.0..=1.0).contains(y))
    {
        return Err(Error::invalid(
            "a point is [x, y] in fractions of the width and the height, from 0 to 1",
        ));
    }
    let listing = paths::scratch()?.join(format!("elements-{:x}.json", host::now()));
    let at = format!("{}", (time * 1000.0).round() / 1000.0);
    let done = run::run(
        setup::hyperframes(
            &folder,
            &[
                "snapshot",
                "--at",
                &at,
                "--no-end",
                "--elements",
                &listing.to_string_lossy(),
                "--json",
            ],
        )?,
        Duration::from_secs(300),
    )?;
    let listed = std::fs::read_to_string(&listing)
        .ok()
        .and_then(|listed| serde_json::from_str::<Value>(&listed).ok());
    let _ = std::fs::remove_file(&listing);
    let Some(elements) =
        listed.and_then(|listed| listed["frames"][0]["elements"].as_array().cloned())
    else {
        return Err(Error::unavailable(format!(
            "the frame could not be read: {}",
            done.said()
        )));
    };
    let describe = |element: &Value| {
        let said = |key: &str| element[key].as_str().unwrap_or_default();
        let side = |at: usize| element["box"][at].as_f64().unwrap_or(0.0);
        let selector = said("selector");
        let place = written(&folder, selector)
            .map_or_else(String::new, |place| format!(", written in {place}"));
        format!(
            "`{selector}` ({} {}, \"{}\", x {:.2} to {:.2}, y {:.2} to {:.2}{place})",
            said("kind"),
            said("tag"),
            said("label").chars().take(60).collect::<String>(),
            side(0),
            side(2),
            side(1),
            side(3)
        )
    };
    let mut lines = vec![format!("At {at} s of `{project}`:")];
    let mut named = Vec::new();
    for point in points {
        let found = under(&elements, *point);
        let mut shown: Vec<String> = Vec::new();
        for element in found.iter().take(4) {
            let selector = element["selector"].as_str().unwrap_or_default().to_owned();
            if shown
                .iter()
                .any(|known| known.starts_with(&format!("`{selector}`")))
            {
                continue;
            }
            shown.push(if named.contains(&selector) {
                format!("`{selector}`")
            } else {
                named.push(selector);
                describe(element)
            });
        }
        lines.push(format!(
            "- ({:.2}, {:.2}): {}",
            point.0,
            point.1,
            if shown.is_empty() {
                "nothing but the background".to_owned()
            } else {
                shown.join("; ")
            }
        ));
    }
    Ok(lines.join("\n"))
}

/// The name of a render's quality as HyperFrames knows it.
pub fn quality(asked: &str) -> Result<&'static str> {
    match asked.trim().to_ascii_lowercase().as_str() {
        // Without a word: clear enough to judge the video by. A draft is rough.
        "" | "looks" | "good" | "preview" => Ok("looks"),
        "draft" | "rough" => Ok("draft"),
        "final" | "delivery" => Ok("delivery"),
        _ => Err(Error::invalid("the quality is `draft`, `looks` or `final`")),
    }
}

/// A render of a project that was asked for: where it is written and where it goes.
pub struct Render {
    pub project: String,
    /// The file in the project, from its folder.
    pub file: String,
    /// Where it goes in the workspace.
    pub to: String,
}

/// The folder of the workspace the videos go to: the first one handed to the plugin, or a
/// folder `Motion` when the whole workspace was.
pub fn output() -> Result<String> {
    let handed = host::files::folders()?;
    match handed.first().map(|folder| folder.trim_matches('/')) {
        Some("") => Ok("Motion".to_owned()),
        Some(folder) => Ok(folder.to_owned()),
        None => Err(Error::unavailable(
            "Motion was handed no folder of this workspace to put videos in. An admin opens \
             Settings, Plugins, Motion and hands it a folder. Say so, and stop.",
        )),
    }
}

/// The command that renders a project, and what to do with the file when it is done.
pub fn start(project: &str, asked: &str, name: &str) -> Result<(Command, Render)> {
    let folder = paths::project(project)?;
    let about = About::load(&folder);
    let quality = quality(asked)?;
    let slug = paths::slug(project)?;
    let name = match name.trim() {
        // Every render before the final one is the same file: a person follows one video.
        "" if quality != "delivery" => format!("{slug}-draft"),
        "" => slug.clone(),
        name => paths::slug(name)?,
    };
    let file = format!("renders/{name}.mp4");
    let to = format!("{}/{slug}/{name}.mp4", output()?);
    paths::made(folder.join("renders"))?;
    let _ = std::fs::remove_file(folder.join(&file));
    let fps = about.fps.to_string();
    let command = setup::hyperframes(
        &folder,
        &[
            "render",
            "--quality",
            quality,
            "--fps",
            &fps,
            "--output",
            &file,
        ],
    )?;
    Ok((
        command,
        Render {
            project: slug,
            file,
            to,
        },
    ))
}

/// Takes a finished render into the workspace and answers where it is.
pub fn finish(render: &Render, done: &run::Done) -> Result<String> {
    let folder = paths::project(&render.project)?;
    let file = folder.join(&render.file);
    let bytes = std::fs::metadata(&file).map(|meta| meta.len()).unwrap_or(0);
    if !done.ok() || bytes == 0 {
        return Err(Error::unavailable(format!(
            "the render failed: {}. Run `motion_check` and mend what it finds.",
            done.said()
        )));
    }
    host::files::store(&render.to, &file.to_string_lossy())?;
    let mut about = About::load(&folder);
    about.rendered = Some(render.to.clone());
    about.save(&folder)?;
    let said = crate::project::probe(&file).map_or_else(String::new, |said| format!("{said}, "));
    Ok(format!(
        "Rendered `{}` ({said}{}). It is in the workspace: show it to the person with a media \
         block whose path is exactly that.",
        render.to,
        text::size(bytes)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_json_of_a_command_is_found_after_other_lines() {
        let said = printed("[hyperframes] starting\n{\"ok\": true, \"frames\": []}\n").unwrap();
        assert_eq!(said["ok"], true);
        assert!(printed("no json here").is_none());
    }

    #[test]
    fn the_smallest_element_under_a_point_comes_first() {
        let elements = vec![
            serde_json::json!({"selector": "#scene", "box": [0.0, 0.0, 1.0, 1.0]}),
            serde_json::json!({"selector": "#title", "box": [0.4, 0.4, 0.6, 0.5]}),
            serde_json::json!({"selector": "#logo", "box": [0.8, 0.8, 0.9, 0.9]}),
        ];
        let found: Vec<&str> = under(&elements, (0.5, 0.45))
            .iter()
            .map(|element| element["selector"].as_str().unwrap())
            .collect();
        assert_eq!(found, ["#title", "#scene"]);
        assert_eq!(under(&elements, (0.1, 0.1)).len(), 1);
    }

    #[test]
    fn a_quality_has_three_names() {
        assert_eq!(quality("").unwrap(), "looks");
        assert_eq!(quality("draft").unwrap(), "draft");
        assert_eq!(quality("Final").unwrap(), "delivery");
        assert!(quality("4k").is_err());
    }
}
