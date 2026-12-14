//! Motion: an Otake plugin that brings an agent which makes motion videos for social media.
//!
//! Otake runs the agent with the workspace's chat model. This program is its hands: it keeps
//! the projects, speaks the voice-over and looks at frames with Gemini, and renders with
//! HyperFrames. It is a program of its own and not a module in Otake's sandbox, because it
//! starts Node, a browser and FFmpeg.

mod agent;
mod bikin;
mod gemini;
mod paths;
mod project;
mod render;
mod run;
mod setup;
mod skills;
mod text;

use std::process::Command;
use std::time::Duration;

use otake_plugin_sdk::agents::{self, Agents};
use otake_plugin_sdk::tools::{self, Tools};
use otake_plugin_sdk::views::{self, Action, Block, Context, Outcome, Rendered, Views};
use otake_plugin_sdk::{Describe, Error, Plugin, Result, Value, View};

/// How long the call that starts long work waits for it before it answers that the work goes
/// on: a plugin that answers stays free for its views meanwhile.
const TURN: Duration = Duration::from_secs(45);
/// How long the agent's `wait` waits. A long render is minutes of work, and each wait is one
/// of the steps a run has.
const LONG_TURN: Duration = Duration::from_secs(240);

/// What happens with long work once it is done.
enum After {
    Render(render::Render),
    Install,
    Skills,
}

/// Long work that was started: one at a time.
struct Job {
    what: String,
    running: run::Running,
    after: After,
}

#[derive(Default)]
struct Motion {
    job: Option<Job>,
    bikin: bikin::Bikin,
}

impl Motion {
    /// Starts long work and waits a turn for it.
    fn begin(&mut self, what: &str, command: Command, after: After) -> Result<String> {
        if let Some(job) = &self.job {
            return Err(Error::conflict(format!(
                "Motion is still working on {} ({} s so far). Call `motion_wait` first.",
                job.what,
                job.running.seconds()
            )));
        }
        self.job = Some(Job {
            what: what.to_owned(),
            running: run::Running::start(command)?,
            after,
        });
        self.wait(TURN)
    }

    /// Waits for the work under way, and finishes it when it is done.
    fn wait(&mut self, most: Duration) -> Result<String> {
        let Some(mut job) = self.job.take() else {
            return Ok("Nothing is being worked on.".to_owned());
        };
        let Some(done) = job.running.wait(most)? else {
            let said = format!(
                "Still working on {} ({} s so far). Call `motion_wait` to go on waiting, and \
                 nothing else meanwhile.",
                job.what,
                job.running.seconds()
            );
            self.job = Some(job);
            return Ok(said);
        };
        match job.after {
            After::Render(render) => render::finish(&render, &done),
            After::Install => {
                let done = done.checked("the installation")?;
                Ok(done
                    .out
                    .lines()
                    .last()
                    .unwrap_or("Installed.")
                    .trim()
                    .to_owned())
            }
            After::Skills => {
                done.checked("installing the bikinmotion skills")?;
                let installed: Vec<String> = skills::list()
                    .into_iter()
                    .filter(|skill| skill.from == "bikinmotion")
                    .map(|skill| skill.name)
                    .collect();
                Ok(format!(
                    "The bikinmotion skills are installed: {}.",
                    installed.join(", ")
                ))
            }
        }
    }

    /// What is being worked on, for a person or the agent to read.
    fn working(&self) -> Option<String> {
        self.job
            .as_ref()
            .map(|job| format!("{} ({} s so far)", job.what, job.running.seconds()))
    }

    fn status(&self) -> Rendered {
        let needs = setup::needs();
        let cli = setup::cli_version();
        let mut rows: Vec<Vec<String>> = needs
            .iter()
            .map(|need| vec![need.name.to_owned(), need.state(), need.what_for.to_owned()])
            .collect();
        rows.push(vec![
            "HyperFrames".to_owned(),
            cli.clone().unwrap_or_else(|| "not installed".to_owned()),
            "writes and renders the video".to_owned(),
        ]);
        let from = |source: &str| {
            let names: Vec<String> = skills::list()
                .into_iter()
                .filter(|skill| skill.from == source)
                .map(|skill| skill.name)
                .collect();
            if names.is_empty() {
                "not installed".to_owned()
            } else {
                names.join(", ")
            }
        };
        rows.push(vec![
            "HyperFrames skills".to_owned(),
            from("hyperframes"),
            "how a composition is written".to_owned(),
        ]);
        rows.push(vec![
            "bikinmotion skills".to_owned(),
            from("bikinmotion"),
            "how a video is planned; needs the sign-in".to_owned(),
        ]);
        rows.push(vec![
            "Folder for videos".to_owned(),
            render::output().unwrap_or_else(|_| "none handed to Motion".to_owned()),
            "where renders go in this workspace".to_owned(),
        ]);
        let missing: Vec<&str> = needs
            .iter()
            .filter(|need| !need.ok())
            .map(|need| need.name)
            .collect();
        let state = match (&self.working(), missing.is_empty(), &cli) {
            (Some(working), _, _) => format!("Working on {working}."),
            (None, false, _) => format!(
                "Install on the machine that runs Otake first: {}. When Otake does not find a \
                 program that is installed, name its folder in the plugin's settings.",
                missing.join(", ")
            ),
            (None, true, None) => {
                "Choose Install to fetch HyperFrames, its browser and its skills. It takes a \
                 few minutes."
                    .to_owned()
            }
            (None, true, Some(_)) => {
                "Ready. Choose Motion in the Agent page and ask for a video. The Gemini API key \
                 for the voice-over is set in the plugin's settings."
                    .to_owned()
            }
        };
        let action = |id: &str, label: &str, primary: bool| Action {
            id: id.to_owned(),
            label: label.to_owned(),
            confirm: None,
            primary,
        };
        let actions = if self.job.is_some() {
            vec![action("wait", "Check progress", true)]
        } else {
            vec![
                action(
                    "install",
                    if cli.is_some() {
                        "Update HyperFrames"
                    } else {
                        "Install"
                    },
                    cli.is_none(),
                ),
                action("bikinmotion", "Install bikinmotion skills", false),
            ]
        };
        Rendered {
            title: "Motion".to_owned(),
            blocks: vec![
                Block::Text { text: state },
                Block::Table {
                    title: "What Motion works with".to_owned(),
                    columns: vec!["Part".to_owned(), "Found".to_owned(), "For".to_owned()],
                    rows,
                },
            ],
            fields: Vec::new(),
            actions,
        }
    }
}

/// A number a model wrote, which may have come as text.
fn number(args: &Value, key: &str) -> Option<f64> {
    args[key]
        .as_f64()
        .or_else(|| args[key].as_str().and_then(|text| text.trim().parse().ok()))
}

impl Tools for Motion {
    fn call(&mut self, name: &str, args: &Value) -> Result<String> {
        let text = |key: &str| args[key].as_str().unwrap_or_default();
        let part = number(args, "part").map_or(1, |part| part.max(1.0) as usize);
        match name {
            "skill_list" => Ok(skills::list()
                .iter()
                .map(|skill| format!("- {} ({}): {}", skill.name, skill.from, skill.about))
                .collect::<Vec<_>>()
                .join("\n")),
            "skill_read" => skills::read(text("skill"), text("file"), part),
            "recipes" => self
                .bikin
                .recipes(text("section"), text("query"), text("cursor")),
            "recipe" => self.bikin.recipe(text("section"), text("id"), part),
            "project_new" => project::new(
                text("name"),
                text("size"),
                number(args, "seconds").unwrap_or(15.0),
                number(args, "fps").map_or(30, |fps| fps as u32),
            ),
            "project_list" => project::list(),
            "file_list" => project::files(text("project")),
            "file_read" => project::read(text("project"), text("path"), part),
            "file_write" => project::write(text("project"), text("path"), text("content")),
            "file_edit" => project::edit(
                text("project"),
                text("path"),
                text("old"),
                text("new"),
                args["every"].as_bool().unwrap_or(false),
            ),
            "file_remove" => project::remove(text("project"), text("path")),
            "reference_add" => project::reference(text("project"), text("file"), text("name")),
            "speak" => gemini::speak(
                text("project"),
                text("name"),
                text("text"),
                text("voice"),
                text("style"),
            ),
            "check" => render::check(text("project")),
            "look" => {
                let times: Vec<f64> = args["at"]
                    .as_array()
                    .map(|times| times.iter().filter_map(Value::as_f64).collect())
                    .or_else(|| number(args, "at").map(|time| vec![time]))
                    .unwrap_or_default();
                render::look(text("project"), &times, text("ask"))
            }
            "render" => {
                let (command, render) =
                    render::start(text("project"), text("quality"), text("name"))?;
                let what = format!("the render of `{}`", render.project);
                self.begin(&what, command, After::Render(render))
            }
            "see" => render::see(text("file"), text("ask")),
            "locate" => {
                let points: Vec<render::Point> = args["points"]
                    .as_array()
                    .map(|points| {
                        points
                            .iter()
                            .filter_map(|point| Some((point[0].as_f64()?, point[1].as_f64()?)))
                            .collect()
                    })
                    .unwrap_or_default();
                render::locate(text("project"), number(args, "at").unwrap_or(0.0), &points)
            }
            "wait" => self.wait(LONG_TURN),
            other => Err(Error::not_found(format!("Motion has no tool `{other}`"))),
        }
    }
}

impl Views for Motion {
    fn render(&mut self, view: &str, _: &Context) -> Result<Rendered> {
        match view {
            "status" => Ok(self.status()),
            other => Err(Error::not_found(format!("Motion has no view `{other}`"))),
        }
    }

    fn action(&mut self, view: &str, action: &str, _: &Context) -> Result<Outcome> {
        if view != "status" {
            return Err(Error::not_found(format!("Motion has no view `{view}`")));
        }
        let said = match action {
            "install" => {
                let missing: Vec<&str> = setup::needs()
                    .iter()
                    .filter(|need| !need.ok())
                    .map(|need| need.name)
                    .collect();
                if !missing.is_empty() {
                    return Err(Error::unavailable(format!(
                        "install these on the machine that runs Otake first: {}",
                        missing.join(", ")
                    )));
                }
                self.begin("the installation", setup::install()?, After::Install)?
            }
            "bikinmotion" => {
                let command = self.bikin.update()?;
                self.begin(
                    "the installation of the bikinmotion skills",
                    command,
                    After::Skills,
                )?
            }
            "wait" => self.wait(Duration::from_secs(20))?,
            other => return Err(Error::not_found(format!("Motion has no action `{other}`"))),
        };
        // While the work goes on the view says so; its answer is the message once it is done.
        Ok(Outcome {
            message: self.job.is_none().then_some(said),
            view: Some(self.status()),
        })
    }
}

impl Agents for Motion {
    fn brief(&mut self, _: &str) -> Result<String> {
        Ok(agent::brief(self.working().as_deref()))
    }
}

impl Plugin for Motion {
    fn describe(&mut self) -> Result<Describe> {
        Ok(Describe {
            tools: agent::tools(),
            views: vec![View {
                id: "status".to_owned(),
                title: "Motion".to_owned(),
                place: "settings".to_owned(),
            }],
            agents: vec![agent::director()],
            ..Describe::default()
        })
    }

    fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        if let Some(answer) = tools::dispatch(self, method, &params) {
            return answer;
        }
        if let Some(answer) = views::dispatch(self, method, &params) {
            return answer;
        }
        if let Some(answer) = agents::dispatch(self, method, &params) {
            return answer;
        }
        Err(Error::not_found(format!("Motion has no method `{method}`")))
    }
}

fn main() {
    otake_plugin_sdk::native::serve::<Motion>();
}
