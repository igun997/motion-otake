//! What the plugin needs on the machine, and how it installs the part it can install itself:
//! the HyperFrames command line, the browser it renders with, and the HyperFrames skills.

use std::process::Command;
use std::time::Duration;

use otake_plugin_sdk::{Error, Result};

use crate::{paths, run};

/// A program of the system the plugin works with.
pub struct Need {
    pub name: &'static str,
    /// Its version, when it was found.
    pub found: Option<String>,
    /// What is wrong with what was found, when something is.
    pub problem: Option<String>,
    pub what_for: &'static str,
}

impl Need {
    pub fn ok(&self) -> bool {
        self.found.is_some() && self.problem.is_none()
    }

    pub fn state(&self) -> String {
        match (&self.found, &self.problem) {
            (Some(found), None) => found.clone(),
            (Some(found), Some(problem)) => format!("{found}: {problem}"),
            (None, _) => "not found".to_owned(),
        }
    }
}

/// The first line a program answers when asked for its version.
fn version(program: &str, flag: &str) -> Option<String> {
    let mut command = run::command(program).ok()?;
    command.arg(flag);
    let done = run::run(command, Duration::from_secs(15)).ok()?;
    let line = done.out.lines().chain(done.err.lines()).next()?.trim();
    (done.ok() && !line.is_empty()).then(|| line.to_owned())
}

/// The programs of the system, each with what was found.
pub fn needs() -> Vec<Need> {
    let node = version("node", "--version");
    let old = node.as_deref().is_some_and(|found| {
        found
            .trim_start_matches('v')
            .split('.')
            .next()
            .and_then(|major| major.parse::<u32>().ok())
            .is_none_or(|major| major < 22)
    });
    vec![
        Need {
            name: "Node.js",
            found: node,
            problem: old.then(|| "version 22 or later is needed".to_owned()),
            what_for: "runs HyperFrames",
        },
        Need {
            name: "FFmpeg",
            found: version("ffmpeg", "-version").map(|line| {
                line.split_whitespace()
                    .nth(2)
                    .map_or(line.clone(), |number| format!("ffmpeg {number}"))
            }),
            problem: None,
            what_for: "writes the video file",
        },
        Need {
            name: "Python 3",
            found: version("python3", "--version"),
            problem: None,
            what_for: "installs the bikinmotion skills",
        },
        Need {
            name: "Git",
            found: version("git", "--version"),
            problem: None,
            what_for: "fetches the HyperFrames skills",
        },
    ]
}

/// The version of the HyperFrames command line that is installed here.
pub fn cli_version() -> Option<String> {
    let package = paths::cli()
        .join("node_modules")
        .join("hyperframes")
        .join("package.json");
    let text = std::fs::read_to_string(package).ok()?;
    let package: serde_json::Value = serde_json::from_str(&text).ok()?;
    package["version"].as_str().map(str::to_owned)
}

/// Refuses work on a video while the command line is not installed.
pub fn ready() -> Result<()> {
    if cli_version().is_some() && paths::hyperframes().exists() {
        return Ok(());
    }
    Err(Error::unavailable(
        "Motion is not set up on this Otake yet: HyperFrames is not installed. An admin opens \
         Settings, Plugins, Motion in this workspace and chooses Install. Say so, and stop.",
    ))
}

/// One command that installs or updates what the plugin can install itself. It takes a few
/// minutes the first time: the browser alone is a download of some 150 MB.
pub fn install() -> Result<Command> {
    let cli = paths::cli();
    let scratch = paths::scratch()?.join("hyperframes-skills");
    let skills = paths::skills("hyperframes");
    let staged = paths::skills("hyperframes.new");
    let word = |path: &std::path::Path| run::quoted(&path.to_string_lossy());
    let script = format!(
        r#"set -e
mkdir -p {cli}
echo "Installing the HyperFrames command line"
npm install --prefix {cli} --no-audit --no-fund --loglevel=error hyperframes@latest
echo "Making sure there is a browser to render with"
{hyperframes} browser ensure
VERSION="$(node -p 'require(process.argv[1]).version' {package})"
echo "Fetching the HyperFrames skills of version $VERSION"
rm -rf {scratch} {staged}
git -c advice.detachedHead=false clone -q --depth 1 --filter=blob:none --sparse \
  --branch "v$VERSION" https://github.com/heygen-com/hyperframes.git {scratch}
git -C {scratch} sparse-checkout set skills
mkdir -p {parent}
cp -R {fetched} {staged}
rm -rf {skills}
mv {staged} {skills}
rm -rf {scratch}
echo "Installed HyperFrames $VERSION"
"#,
        cli = word(&cli),
        hyperframes = word(&paths::hyperframes()),
        package = word(
            &cli.join("node_modules")
                .join("hyperframes")
                .join("package.json")
        ),
        scratch = word(&scratch),
        staged = word(&staged),
        skills = word(&skills),
        parent = word(&paths::data().join("skills")),
        fetched = word(&scratch.join("skills")),
    );
    let mut command = run::command("sh")?;
    command.arg("-c").arg(script);
    Ok(command)
}

/// The HyperFrames command line with `args`, run in `folder`.
pub fn hyperframes(folder: &std::path::Path, args: &[&str]) -> Result<Command> {
    ready()?;
    let mut command = run::command(paths::hyperframes())?;
    command.args(args).current_dir(folder);
    Ok(command)
}
