//! Where the plugin keeps its things on the machine. Everything is below one folder that
//! Otake names for the program: the tools it installs, the skills it fetches, and the projects
//! of each workspace.

use std::path::{Component, Path, PathBuf};

use otake_plugin_sdk::{host, Error, Result};

/// The plugin's own folder. Outside Otake (a test, a run by hand) it is `data` in the folder
/// the program was started in.
pub fn data() -> PathBuf {
    otake_plugin_sdk::native::data().unwrap_or_else(|| PathBuf::from("data"))
}

/// Makes `folder` and answers it.
pub fn made(folder: PathBuf) -> Result<PathBuf> {
    std::fs::create_dir_all(&folder)
        .map_err(|e| Error::internal(format!("cannot make {}: {e}", folder.display())))?;
    Ok(folder)
}

/// The home folder of whoever runs Otake, asked of the system: Otake starts a plugin without
/// the variable that names it.
fn account_home() -> Option<PathBuf> {
    static HOME: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    HOME.get_or_init(|| {
        let asked = std::process::Command::new("sh")
            .arg("-c")
            .arg(r#"eval echo "~$(id -un)""#)
            .stdin(std::process::Stdio::null())
            .output()
            .ok()?;
        let home = PathBuf::from(String::from_utf8(asked.stdout).ok()?.trim());
        (home.is_absolute() && home.is_dir()).then_some(home)
    })
    .clone()
}

/// A folder only its owner can change.
fn private(folder: PathBuf) -> Result<PathBuf> {
    let folder = made(folder)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700));
    }
    Ok(folder)
}

/// The home folder the programs it starts are given: their caches and settings stay here,
/// apart from the account's own. HyperFrames runs a browser from its cache only when nobody
/// else can change the folder or the ones above it, which Otake's data folder does not
/// promise: so it is a folder in the account's cache, and the plugin's own folder only when
/// that cannot be found.
pub fn home() -> Result<PathBuf> {
    match account_home() {
        Some(home) => {
            let cache = home.join(".cache");
            if !cache.is_dir() {
                private(cache.clone())?;
            }
            private(cache.join("otake-motion"))
        }
        None => private(data().join("home")),
    }
}

/// Where the HyperFrames command line is installed.
pub fn cli() -> PathBuf {
    data().join("cli")
}

/// The HyperFrames program, once it is installed.
pub fn hyperframes() -> PathBuf {
    cli().join("node_modules").join(".bin").join("hyperframes")
}

/// Skills that were fetched, by where they come from: `hyperframes`, `bikinmotion`.
pub fn skills(source: &str) -> PathBuf {
    data().join("skills").join(source)
}

/// Files the program writes for a moment.
pub fn scratch() -> Result<PathBuf> {
    made(data().join("tmp"))
}

/// The folder of this workspace's projects. One program serves one workspace, and every
/// workspace has a name of its own here, kept in the plugin's store.
pub fn projects() -> Result<PathBuf> {
    let key = match host::state::get::<String>("home")? {
        Some(key) if name_is_sound(&key) => key,
        _ => {
            let key = format!("{:x}{:x}", host::now(), std::process::id());
            host::state::set("home", &key)?;
            key
        }
    };
    made(data().join("ws").join(key).join("projects"))
}

fn name_is_sound(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 40
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && !name.starts_with('-')
}

/// A project's name as a folder name: lower-case letters, digits and `-`.
pub fn slug(name: &str) -> Result<String> {
    let mut slug = String::new();
    for letter in name.trim().chars() {
        match letter {
            'a'..='z' | '0'..='9' => slug.push(letter),
            'A'..='Z' => slug.push(letter.to_ascii_lowercase()),
            _ if !slug.ends_with('-') && !slug.is_empty() => slug.push('-'),
            _ => {}
        }
    }
    let slug: String = slug.trim_end_matches('-').chars().take(40).collect();
    let slug = slug.trim_end_matches('-').to_owned();
    if name_is_sound(&slug) {
        Ok(slug)
    } else {
        Err(Error::invalid(
            "a project's name has letters or digits, for example `launch-teaser`",
        ))
    }
}

/// The folder of the project `name`, which has to be there.
pub fn project(name: &str) -> Result<PathBuf> {
    let folder = projects()?.join(slug(name)?);
    if folder.join("index.html").is_file() {
        Ok(folder)
    } else {
        Err(Error::not_found(format!(
            "there is no project `{name}`: see `motion_project_list`, or make it with `motion_project_new`"
        )))
    }
}

/// `path` below `root`, for a path a model wrote: relative, with no way out of the folder and
/// not into the folders the tools keep for themselves.
pub fn inside(root: &Path, path: &str) -> Result<PathBuf> {
    let asked = Path::new(path.trim());
    let mut parts = Vec::new();
    for part in asked.components() {
        match part {
            Component::Normal(name) => parts.push(name),
            Component::CurDir => {}
            _ => {
                return Err(Error::invalid(format!(
                    "`{path}` is not a path inside the project"
                )))
            }
        }
    }
    let kept = parts
        .first()
        .and_then(|first| first.to_str())
        .is_some_and(|first| matches!(first, ".hyperframes" | "node_modules" | ".git"));
    if parts.is_empty() || kept {
        return Err(Error::invalid(format!(
            "`{path}` is not a file of the project"
        )));
    }
    Ok(parts
        .iter()
        .fold(root.to_path_buf(), |at, part| at.join(part)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_becomes_a_folder_name() {
        assert_eq!(slug("Launch Teaser 9:16").unwrap(), "launch-teaser-9-16");
        assert_eq!(slug("  --Promo__v2-- ").unwrap(), "promo-v2");
        assert!(slug("???").is_err());
        assert!(slug("").is_err());
    }

    #[test]
    fn a_path_stays_inside_the_project() {
        let root = Path::new("/p");
        assert_eq!(
            inside(root, "assets/./logo.svg").unwrap(),
            Path::new("/p/assets/logo.svg")
        );
        for outside in [
            "../x",
            "/etc/passwd",
            "a/../../x",
            "",
            ".hyperframes/state.json",
            "node_modules/x.js",
        ] {
            assert!(inside(root, outside).is_err(), "{outside}");
        }
    }
}
