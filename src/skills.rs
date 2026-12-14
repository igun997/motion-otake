//! The skills the agent reads before it works: how to write a HyperFrames composition, how to
//! draw in SVG, how a video is planned. One is part of the plugin (the SVG one, the author's
//! own). The others belong to their makers and are fetched on each installation: HyperFrames'
//! from its public repository, bikinmotion's with the account that is signed in. None of
//! those is kept in this repository.

use std::path::{Path, PathBuf};

use include_dir::{include_dir, Dir};
use otake_plugin_sdk::{Error, Result};

use crate::{paths, text};

static BUNDLED: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/skills");

/// Where fetched skills come from, by the folder they are kept in.
const FETCHED: [&str; 2] = ["hyperframes", "bikinmotion"];

pub struct Skill {
    pub name: String,
    pub about: String,
    /// `motion` for a skill of the plugin, else the folder it was fetched into.
    pub from: &'static str,
    folder: Option<PathBuf>,
}

/// The `name` and `description` a skill file says of itself in its first lines.
fn front(skill: &str) -> (Option<String>, String) {
    let mut lines = skill.lines();
    if lines.next().map(str::trim) != Some("---") {
        return (None, String::new());
    }
    let (mut name, mut about) = (None, String::new());
    let mut within = false;
    for line in lines {
        if line.trim() == "---" {
            break;
        }
        let value = |rest: &str| rest.trim().trim_matches(['"', '\'']).to_owned();
        if let Some(rest) = line.strip_prefix("name:") {
            name = Some(value(rest));
            within = false;
        } else if let Some(rest) = line.strip_prefix("description:") {
            about = value(rest);
            // A description folded over the next lines (`>` or `|`).
            within = matches!(about.as_str(), "" | ">" | "|" | ">-" | "|-");
            if within {
                about.clear();
            }
        } else if within && line.starts_with([' ', '\t']) {
            if !about.is_empty() {
                about.push(' ');
            }
            about.push_str(line.trim());
        } else {
            within = false;
        }
    }
    (name, about)
}

/// Every skill there is, the plugin's own first.
pub fn list() -> Vec<Skill> {
    let mut skills = Vec::new();
    for folder in BUNDLED.dirs() {
        let Some(file) = folder.get_file(folder.path().join("SKILL.md")) else {
            continue;
        };
        let (name, about) = front(file.contents_utf8().unwrap_or_default());
        let fallback = folder.path().to_string_lossy().into_owned();
        skills.push(Skill {
            name: name.unwrap_or(fallback),
            about,
            from: "motion",
            folder: None,
        });
    }
    for source in FETCHED {
        let Ok(folders) = std::fs::read_dir(paths::skills(source)) else {
            continue;
        };
        let mut found: Vec<Skill> = folders
            .flatten()
            .filter_map(|entry| {
                let folder = entry.path();
                let skill = std::fs::read_to_string(folder.join("SKILL.md")).ok()?;
                let (name, about) = front(&skill);
                Some(Skill {
                    name: name.unwrap_or_else(|| entry.file_name().to_string_lossy().into_owned()),
                    about,
                    from: source,
                    folder: Some(folder),
                })
            })
            .collect();
        found.sort_by(|a, b| a.name.cmp(&b.name));
        skills.extend(found);
    }
    skills
}

/// The text files below `folder`, as paths from it.
fn files_on_disk(folder: &Path, below: &str, found: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = if below.is_empty() {
            name.clone()
        } else {
            format!("{below}/{name}")
        };
        if entry.path().is_dir() {
            if !name.starts_with('.') && name != "node_modules" {
                files_on_disk(&entry.path(), &path, found);
            }
        } else if text::readable(&name) {
            found.push(path);
        }
    }
}

fn files_bundled(folder: &Dir<'_>, root: &Path, found: &mut Vec<String>) {
    for file in folder.files() {
        if let Ok(path) = file.path().strip_prefix(root) {
            found.push(path.to_string_lossy().replace('\\', "/"));
        }
    }
    for inner in folder.dirs() {
        files_bundled(inner, root, found);
    }
}

/// One file of a skill, in parts when it is long. `SKILL.md` ends with the other files of the
/// skill, which it refers to by their paths.
pub fn read(skill: &str, file: &str, part: usize) -> Result<String> {
    let wanted = skill.trim();
    let Some(found) = list().into_iter().find(|known| known.name == wanted) else {
        return Err(Error::not_found(format!(
            "there is no skill `{wanted}`: see `motion_skill_list`"
        )));
    };
    let file = match file.trim() {
        "" => "SKILL.md",
        file => file,
    };
    let (content, mut others) = match &found.folder {
        Some(folder) => {
            let path = paths::inside(folder, file)?;
            let content = std::fs::read_to_string(&path).map_err(|_| {
                Error::not_found(format!("the skill `{wanted}` has no text file `{file}`"))
            })?;
            let mut others = Vec::new();
            files_on_disk(folder, "", &mut others);
            (content, others)
        }
        None => {
            let folder = BUNDLED
                .dirs()
                .find(|folder| {
                    folder
                        .get_file(folder.path().join("SKILL.md"))
                        .and_then(|skill| skill.contents_utf8())
                        .is_some_and(|skill| front(skill).0.as_deref() == Some(wanted))
                })
                .ok_or_else(|| Error::internal("a skill of the plugin is gone"))?;
            // A path a model wrote: checked like any other, against a folder that is not there.
            let checked = paths::inside(Path::new(""), file)?;
            let content = folder
                .get_file(folder.path().join(checked))
                .and_then(|file| file.contents_utf8())
                .ok_or_else(|| {
                    Error::not_found(format!("the skill `{wanted}` has no text file `{file}`"))
                })?
                .to_owned();
            let mut others = Vec::new();
            files_bundled(folder, folder.path(), &mut others);
            (content, others)
        }
    };
    if file != "SKILL.md" {
        return Ok(text::part(&content, part));
    }
    others.retain(|other| other != "SKILL.md");
    others.sort();
    others.truncate(150);
    let listing = if others.is_empty() {
        String::new()
    } else {
        format!(
            "\n\n---\nOther files of this skill, read with `motion_skill_read` and `file`:\n{}",
            others.join("\n")
        )
    };
    Ok(text::part(&format!("{content}{listing}"), part))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skill_says_its_name_and_what_it_is_for() {
        let (name, about) = front("---\nname: a-skill\ndescription: \"Does a thing.\"\n---\n# A");
        assert_eq!(name.as_deref(), Some("a-skill"));
        assert_eq!(about, "Does a thing.");
        let (_, folded) =
            front("---\nname: b\ndescription: >\n  First line\n  second line.\nx: 1\n---\n");
        assert_eq!(folded, "First line second line.");
        assert_eq!(front("# No front matter"), (None, String::new()));
    }

    #[test]
    fn the_svg_skill_is_part_of_the_plugin() {
        let skills = list();
        let svg = skills
            .iter()
            .find(|skill| skill.name == "qwen-svg-style")
            .expect("the bundled skill");
        assert_eq!(svg.from, "motion");
        let skill = read("qwen-svg-style", "", 1).expect("its text");
        assert!(skill.contains("CodeVideo"));
        assert!(skill.contains("references/format.md"), "{skill}");
        let format = read("qwen-svg-style", "references/format.md", 1).expect("a reference");
        assert!(format.contains("data-role"));
        assert!(read("qwen-svg-style", "../../Cargo.toml", 1).is_err());
        assert!(read("no-such-skill", "", 1).is_err());
    }
}
