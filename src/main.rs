//! Motion: an Otake plugin that brings an agent which makes motion videos for social media.
//!
//! Otake runs the agent with the workspace's chat model. This program is its hands: it keeps
//! the projects, speaks the voice-over and looks at frames with Gemini, and renders with
//! HyperFrames. It is a program of its own and not a module in Otake's sandbox, because it
//! starts Node, a browser and FFmpeg.

mod agent;
mod bikin;
mod gemini;
mod image;
mod media;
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
use otake_plugin_sdk::views::{
    self, Action, Block, Choice, Context, Field, Outcome, Rendered, Views,
};
use otake_plugin_sdk::{host, Describe, Error, Plugin, Result, Value, View};

/// How long the call that starts long work waits for it before it answers that the work goes
/// on: a plugin that answers stays free for its views meanwhile.
const TURN: Duration = Duration::from_secs(20);
/// How long the agent's `wait` waits: long enough that a render costs few of a run's steps,
/// short enough that the plugin's page, which waits its turn behind it, stays close to live.
const LONG_TURN: Duration = Duration::from_secs(30);

/// What happens with long work once it is done.
enum After {
    Render(render::Render),
    Edit(media::Edit),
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
    /// How work ended that a view saw end, kept for the one who waits for it.
    ended: Option<Result<String>>,
    bikin: bikin::Bikin,
    makers: image::Makers,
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
        self.ended = None;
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
            // A view may have seen the work end before the one who started it asked.
            return self
                .ended
                .take()
                .unwrap_or_else(|| Ok("Nothing is being worked on.".to_owned()));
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
            After::Edit(edit) => media::finish(&edit, &done),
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

    /// Finishes work that has ended, without waiting for work that has not. A view calls it:
    /// a render a person started from the page has nobody else who waits for it, and its
    /// video is to be on the page as soon as it is there.
    fn settle(&mut self) {
        if self.job.is_some() {
            let ended = self.wait(Duration::ZERO);
            if self.job.is_none() {
                self.ended = Some(ended);
            }
        }
    }

    /// What is being worked on, for a person or the agent to read.
    fn working(&self) -> Option<String> {
        self.job
            .as_ref()
            .map(|job| format!("{} ({} s so far)", job.what, job.running.seconds()))
    }

    /// The plugin's own page: the video being worked on with its last render and the frames
    /// the agent looked at last, what is going on now, and the other projects. Otake puts the
    /// talk with the agent beside it.
    fn studio(&self) -> Rendered {
        let projects = project::all().unwrap_or_default();
        let there = |path: &str| matches!(host::files::stat(path), Ok(Some(_)));
        let state = match (&self.job, setup::cli_version()) {
            (Some(job), _) => {
                let said = job
                    .running
                    .saying()
                    .map_or_else(String::new, |line| format!(" {line}"));
                format!(
                    "Working on {}: {} s so far.{said}",
                    job.what,
                    job.running.seconds()
                )
            }
            (None, _) if matches!(self.ended, Some(Err(_))) => {
                let why = self
                    .ended
                    .as_ref()
                    .and_then(|ended| ended.as_ref().err())
                    .map_or_else(String::new, |e| e.message.clone());
                format!("The last work did not end well: {}", run::tail(&why, 400))
            }
            (None, None) => "Motion is not set up on this Otake yet. An admin opens Settings, \
                             Plugins, Motion and chooses Install."
                .to_owned(),
            (None, Some(_)) if projects.is_empty() => {
                "No video yet. Ask Motion for one in the chat beside this page: what it is \
                 about, how long, and which shape."
                    .to_owned()
            }
            (None, Some(_)) => "Play the video, and say what to change in the chat beside this \
                                page. To show where, stop at a frame and choose Mark up."
                .to_owned(),
        };
        let mut blocks = vec![Block::Text { text: state }];
        if let Some((name, about)) = projects.first() {
            blocks.push(Block::Text {
                text: format!(
                    "{name}: {} by {} pixels, {} frames a second.",
                    about.width, about.height, about.fps
                ),
            });
            if let Some(video) = about.rendered.as_deref().filter(|path| there(path)) {
                blocks.push(Block::Media {
                    path: video.to_owned(),
                });
            }
            if let Some(frames) = about.frames.as_deref().filter(|path| there(path)) {
                blocks.push(Block::Text {
                    text: "The frames the agent looked at last:".to_owned(),
                });
                blocks.push(Block::Media {
                    path: frames.to_owned(),
                });
            }
        }
        if projects.len() > 1 {
            blocks.push(Block::Table {
                title: "Projects".to_owned(),
                columns: vec![
                    "Project".to_owned(),
                    "Size".to_owned(),
                    "Last render".to_owned(),
                ],
                rows: projects
                    .iter()
                    .take(30)
                    .map(|(name, about)| {
                        vec![
                            name.clone(),
                            format!("{}x{}", about.width, about.height),
                            about
                                .rendered
                                .clone()
                                .unwrap_or_else(|| "none yet".to_owned()),
                        ]
                    })
                    .collect(),
            });
        }
        let action = |id: &str, label: &str, primary: bool| Action {
            id: id.to_owned(),
            label: label.to_owned(),
            confirm: None,
            primary,
        };
        let (fields, actions) = match (&self.job, projects.first()) {
            (Some(_), _) => (Vec::new(), vec![action("wait", "Check progress", true)]),
            (None, Some((newest, _))) => {
                let mut choose = Field::new("select", "project", "Project", newest.clone());
                choose.options = projects
                    .iter()
                    .take(50)
                    .map(|(name, _)| Choice {
                        value: name.clone(),
                        label: name.clone(),
                    })
                    .collect();
                (
                    vec![choose],
                    vec![
                        action("looks", "Render again", false),
                        action("final", "Render the final video", false),
                    ],
                )
            }
            (None, None) => (Vec::new(), Vec::new()),
        };
        Rendered {
            title: "Motion".to_owned(),
            blocks,
            fields,
            actions,
            // While something is being worked on the page follows it.
            refresh: self.job.is_some().then_some(5),
        }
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
            refresh: self.job.is_some().then_some(5),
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
            "image" => self.makers.make(
                text("project"),
                text("name"),
                text("prompt"),
                text("shape"),
                text("from"),
            ),
            "media_edit" => {
                let side = |index: usize| args["crop"][index].as_f64();
                let change = media::Change {
                    start: number(args, "start"),
                    end: number(args, "end"),
                    crop: match (side(0), side(1), side(2), side(3)) {
                        (Some(left), Some(top), Some(right), Some(bottom)) => {
                            Some([left, top, right, bottom])
                        }
                        _ if args["crop"].is_null() => None,
                        _ => {
                            return Err(Error::invalid(
                                "crop is four numbers: [left, top, right, bottom]",
                            ))
                        }
                    },
                    width: number(args, "width"),
                    speed: number(args, "speed"),
                    volume: number(args, "volume"),
                };
                let (command, edit) = media::start(
                    text("project"),
                    text("file"),
                    text("name"),
                    &change,
                    args["still"].as_bool().unwrap_or(false),
                )?;
                let what = format!("the change of `{}`", text("file"));
                self.begin(&what, command, After::Edit(edit))
            }
            "export" => media::export(text("project"), text("file"), text("to")),
            "see" => render::see(text("project"), text("file"), text("ask")),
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
        self.settle();
        match view {
            "status" => Ok(self.status()),
            "studio" => Ok(self.studio()),
            other => Err(Error::not_found(format!("Motion has no view `{other}`"))),
        }
    }

    fn action(&mut self, view: &str, action: &str, context: &Context) -> Result<Outcome> {
        let said = match (view, action) {
            ("status", "install") => {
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
            ("status", "bikinmotion") => {
                let command = self.bikin.update()?;
                self.begin(
                    "the installation of the bikinmotion skills",
                    command,
                    After::Skills,
                )?
            }
            ("studio", "looks" | "final") => {
                let (command, render) = render::start(context.text("project"), action, "")?;
                let what = format!("the render of `{}`", render.project);
                self.begin(&what, command, After::Render(render))?
            }
            ("status" | "studio", "wait") => self.wait(Duration::from_secs(20))?,
            _ => {
                return Err(Error::not_found(format!(
                    "Motion has no action `{action}` in `{view}`"
                )))
            }
        };
        // While the work goes on the view says so; its answer is the message once it is done.
        // What is said to the agent names its tools: a person is told without them.
        let said = said
            .split(" It is in the workspace:")
            .next()
            .unwrap_or_default()
            .to_owned();
        Ok(Outcome {
            message: self.job.is_none().then_some(said),
            view: Some(if view == "studio" {
                self.studio()
            } else {
                self.status()
            }),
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
            views: vec![
                View {
                    id: "status".to_owned(),
                    title: "Motion".to_owned(),
                    place: "settings".to_owned(),
                },
                View {
                    id: "studio".to_owned(),
                    title: "Motion".to_owned(),
                    place: "page".to_owned(),
                },
            ],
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
