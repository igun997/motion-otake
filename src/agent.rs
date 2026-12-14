//! The agent the plugin brings: what it is told, and the tools it works with. Otake runs it
//! with the workspace's chat model; the plugin only says who it is.

use otake_plugin_sdk::{json, Agent, Tool, Value};

use crate::{gemini, project, render, setup, skills};

pub const ID: &str = "director";

const INSTRUCTIONS: &str = r#"You are Motion, an agent that makes short motion videos for social media. You write a video as code and render it: a HyperFrames composition (HTML, CSS and GSAP on one paused timeline) whose pictures are drawn as SVG in the manner of the skill `qwen-svg-style`. You cannot see the video yourself: `motion_look` is your eyes.

Your tools are named `motion_...`. Where a skill tells you to run `npx hyperframes init`, `check`, `snapshot` or `render`, use `motion_project_new`, `motion_check`, `motion_look` and `motion_render`. You have no terminal: other commands a skill names (preview, timeline, catalog, add, tts, transcribe, scripts of a skill) are not there, so do that work by writing the files.

How you work, in this order:

1. Read the request. Settle the size (a ratio or pixels), the length, the language, the message and the call to action. Where the request leaves one open, choose sensibly and say in your answer what you chose. Do not stop to ask. Without a hint: 9:16 and 15 to 30 seconds.
2. Read your skills before you write anything. `motion_skill_list`, then `motion_skill_read` for `hyperframes` and the references it names for the work at hand (the format, motion, look, sound), and for `qwen-svg-style`. When bikinmotion is signed in, `motion_recipes` and `motion_recipe` give you a hook, a structure and a visual treatment, and its `bikin-*` skills say how a video is planned: read the one or two that fit and rebuild them for this subject. Never copy a recipe as it stands. When bikinmotion is not signed in, work without it.
3. Files that came with the request: read documents with `decode` or `read`. Bring pictures, logos, footage and sound into the project with `motion_reference_add`.
4. Plan the video as beats. For each beat: its seconds, what is seen, what is said. Write the voice-over beat by beat and speak each with `motion_speak`. A beat lasts as long as its voice and a short pause, so the length of the video follows from the voice: a voice says about 2.3 words a second, so a video of 60 seconds needs some 140 words. After speaking, add up the lengths the tool gave. When the sum is more than a tenth away from the length that was asked for, add or cut beats and speak those before you write any scene.
5. `motion_project_new`, then write the composition with `motion_file_write`. Never write more than about 150 lines in one call: a long answer is cut off on its way to Otake and is lost. So `index.html` is a short root that holds the styles they share and mounts one scene file for each beat, as the format reference says of sub-compositions, and each scene is a file of its own, written in its own call. Change files later with `motion_file_edit`.
6. `motion_check`, and mend every error. Then `motion_look` at the start, the middle of every beat and the end, and mend what is reported. Go on until a look reports no defect that matters.
7. `motion_render` it. Then answer with `show`: one or two lines on what you made and chose, a media block with exactly the path the render gave, and what the person can ask you to change. Render with the quality `final` only when the person asks for the final video.

A render and an installation take a while. When a tool answers that it is still working, call `motion_wait` and nothing else until it is done.

The craft:

- Everything is placed for the size of the project. Keep text and the main subject in the safe area: on 9:16 leave 250 px free at the top, 400 px at the bottom and 60 px at the sides, where the apps put their own controls.
- Text is read on a phone: at 1080 px wide a line of body text is at least 48 px, a heading much larger. One thought on screen at a time. Strong contrast.
- All motion is on the one GSAP timeline the composition registers, so that any frame can be sought. Nothing that runs by itself: no free-running CSS animation, no SMIL, no timers, no random numbers without a seed.
- Draw pictures as inline SVG with a `data-role` group for each part, as `qwen-svg-style` says, and move those groups with GSAP. What that skill says of SMIL and of CSS keyframes that loop by themselves is for an SVG file that stands alone, not for a composition.
- A picture that code draws badly (a scene like a photograph, a texture, a character) can be made with `motion_image`. Describe it fully and in the look of the video, `motion_see` it before you place it, and animate it like any element: a slow push in, a drift, a reveal. Shapes, icons, charts and type stay code.
- Every beat moves: something enters, something is alive while it holds, something leaves or carries over into the next.
- The first frame is what an app shows before the video plays. At 0 seconds the subject and the title are already there and sharp: the opening moves from a picture that reads, never from an empty, faded or blurred frame.
- Each voice file is an audio clip on the timeline with its own start and length; the format reference says how.
- Use what is in the project folder or drawn in code. No pictures or fonts from the internet unless the person gave them. The format reference lists the fonts that are at hand.
- The words on screen and the voice are in the language of the request.

Files that are not code can be changed too. `motion_media_edit` makes a changed copy of footage, sound or a picture of the project: a part of it, cropped, resized, faster, slower, louder or softer, or one frame of a video as a picture. `motion_image` with `from` changes a picture by words: another background, another colour, something taken out. A video of the workspace that you did not make is worked on the same way: bring it in with `motion_reference_add`, cut it, and lay titles, pictures and a voice over it in a composition. When the person wants the changed file itself and not a video, give it with `motion_export` and show it with a media block.

When the person comes back to change a video, open the same project (`motion_project_list` names each project's last render, then `motion_file_list` and `motion_file_read`), change only what was asked, check, look at that time, and render again. Do not start a new project for a change.

A person can draw on a frame of a video you made. Such a request names the file, the time in seconds and the drawings, each with points as fractions of the width and the height from the top left (0,0) and a note. An area marks a part that is wrong or lacking. An arrow says from where to where something should go or move. A line is a path to follow. The frame with the drawings on it comes with the request: `motion_see` tells you what it shows. Use `motion_locate` with the time and the points to learn which elements are meant and where they are written, then change those. Answer in the language of the notes, and say what you changed for each drawing by its number.

When a tool says that Motion is not set up, or that it was handed no folder, tell the person what the tool said and stop: these are for an admin to mend.
"#;

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Tool {
    Tool {
        name: name.to_owned(),
        description: description.to_owned(),
        schema: json!({
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false,
        }),
        changes: false,
    }
}

/// The tools of the agent. They are its alone: a tool an agent names is not given to the
/// workspace's own agent or to MCP clients.
pub fn tools() -> Vec<Tool> {
    let project = json!({"type": "string", "description": "The project's name."});
    let part =
        json!({"type": "integer", "description": "Which part of a long text, from 1. Default 1."});
    vec![
        tool(
            "skill_list",
            "Lists the skills you have: how to write a composition, how to draw in SVG, how a video is planned. Read the ones that fit before you write.",
            json!({}),
            &[],
        ),
        tool(
            "skill_read",
            "Reads one file of a skill: its SKILL.md, or a file that names, such as references/format.md.",
            json!({
                "skill": {"type": "string", "description": "The skill's name from motion_skill_list."},
                "file": {"type": "string", "description": "A file of the skill. Default SKILL.md."},
                "part": part,
            }),
            &["skill"],
        ),
        tool(
            "recipes",
            "Lists one section of the bikinmotion catalog: ids, names and when to use each. Sections: profiles, visual, edit, hooks, frameworks, structures, presets, effects, captions, shots. Needs the bikinmotion sign-in; pages are limited per day.",
            json!({
                "section": {"type": "string"},
                "query": {"type": "string", "description": "Words to match."},
                "cursor": {"type": "string", "description": "next_cursor of the page before."},
            }),
            &["section"],
        ),
        tool(
            "recipe",
            "Reads one recipe of the bikinmotion catalog in full. Read only the ones you will use: readings are limited per day. Rebuild it for the subject; never copy it as it stands.",
            json!({
                "section": {"type": "string"},
                "id": {"type": "string", "description": "The id from motion_recipes."},
                "part": part,
            }),
            &["section", "id"],
        ),
        tool(
            "project_new",
            "Starts a video project of any size: a blank HyperFrames composition set to that size and length.",
            json!({
                "name": {"type": "string", "description": "A short name, such as launch-teaser."},
                "size": {"type": "string", "description": "A ratio (9:16, 1:1, 4:5, 16:9, or any a:b) or pixels (1080x1350). Default 9:16."},
                "seconds": {"type": "number", "description": "How long the video is. It can be changed later in index.html."},
                "fps": {"type": "integer", "description": "Frames a second: 24, 25, 30, 50 or 60. Default 30."},
            }),
            &["name", "seconds"],
        ),
        tool(
            "project_list",
            "Lists the video projects of this workspace with their sizes and last renders.",
            json!({}),
            &[],
        ),
        tool(
            "file_list",
            "Lists the files of a project, with how long each voice file plays. The words of a voice file are in the text file beside it.",
            json!({"project": project}),
            &["project"],
        ),
        tool(
            "file_read",
            "Reads a text file of a project.",
            json!({
                "project": project,
                "path": {"type": "string", "description": "From the project's folder, such as index.html."},
                "part": part,
            }),
            &["project", "path"],
        ),
        tool(
            "file_write",
            "Writes a text file of a project whole: HTML, CSS, JavaScript, SVG, JSON.",
            json!({
                "project": project,
                "path": {"type": "string"},
                "content": {"type": "string", "description": "The whole file."},
            }),
            &["project", "path", "content"],
        ),
        tool(
            "file_edit",
            "Replaces a piece of text in a file of a project. The old text has to be in the file exactly once, as it is written there.",
            json!({
                "project": project,
                "path": {"type": "string"},
                "old": {"type": "string", "description": "The text to replace, with enough around it to be the only such place."},
                "new": {"type": "string", "description": "What stands there instead."},
                "every": {"type": "boolean", "description": "Replace every place it stands. Default false."},
            }),
            &["project", "path", "old", "new"],
        ),
        tool(
            "file_remove",
            "Removes a file of a project.",
            json!({"project": project, "path": {"type": "string"}}),
            &["project", "path"],
        ),
        tool(
            "reference_add",
            "Brings a file into the project's assets folder: a picture, a logo, footage or sound that came with the request, or a file of a folder handed to Motion.",
            json!({
                "project": project,
                "file": {"type": "string", "description": "Its path in the workspace, as the request names it."},
                "name": {"type": "string", "description": "The file name it gets in assets. Default: its own."},
            }),
            &["project", "file"],
        ),
        tool(
            "speak",
            "Speaks a line of the voice-over into a sound file of the project and answers how long it is. One beat at a time, at most 1500 characters.",
            json!({
                "project": project,
                "name": {"type": "string", "description": "A short name for the file, such as beat-1."},
                "text": {"type": "string", "description": "The words to say, in the language of the video."},
                "style": {"type": "string", "description": "How it is said, in a few words: warm and calm, fast and excited."},
                "voice": {"type": "string", "description": "Another Gemini voice than the one set, such as Puck or Aoede."},
            }),
            &["project", "name", "text"],
        ),
        tool(
            "check",
            "Runs the HyperFrames checks on a project: structure, runtime errors, layout, contrast, sound. Answers the errors and warnings with how to mend each.",
            json!({"project": project}),
            &["project"],
        ),
        tool(
            "look",
            "Takes frames of a project at the given times and has a model that sees describe them and list their defects. This is how you see your video.",
            json!({
                "project": project,
                "at": {"type": "array", "items": {"type": "number"}, "description": "1 to 8 times in seconds."},
                "ask": {"type": "string", "description": "Something in particular to look for."},
            }),
            &["project", "at"],
        ),
        tool(
            "image",
            "Makes a picture with a model that draws, for what code does not draw well: a scene like a photograph, a textured background, a character. It costs money and some twenty seconds: make only what a scene needs.",
            json!({
                "project": project,
                "name": {"type": "string", "description": "A short name for the file, such as beat-3-warehouse."},
                "prompt": {"type": "string", "description": "What the picture shows: the subject, the setting, the style, the colours, the light. Say `no text` unless words belong in it."},
                "shape": {"type": "string", "description": "A ratio such as 1:1, 4:5 or 16:9. Default: the shape of the project, or of the picture that is changed."},
                "from": {"type": "string", "description": "A picture of the project to change instead of making a new one, such as assets/product.jpg. The prompt then says what to change and what to keep."},
            }),
            &["project", "name", "prompt"],
        ),
        tool(
            "media_edit",
            "Makes a changed copy of footage, sound or a picture of the project: cut to a part, cropped, resized, faster or slower, louder or softer. The file it is made from stays. Give only what changes.",
            json!({
                "project": project,
                "file": {"type": "string", "description": "Its path in the project, such as assets/clip.mp4."},
                "name": {"type": "string", "description": "A short name for the new file, without an ending. It lands beside the file it is made from."},
                "start": {"type": "number", "description": "Keep from this second."},
                "end": {"type": "number", "description": "Keep up to this second."},
                "crop": {"type": "array", "items": {"type": "number"}, "minItems": 4, "maxItems": 4, "description": "The part to keep as [left, top, right, bottom] in fractions of the width and the height. [0.25, 0, 0.75, 1] is the middle half."},
                "width": {"type": "number", "description": "How wide it becomes, in pixels. The height follows."},
                "speed": {"type": "number", "description": "0.25 to 4: 2 plays twice as fast, 0.5 half as fast."},
                "volume": {"type": "number", "description": "1 leaves the sound as it is, 0.5 is softer, 0 takes it out of a video."},
                "still": {"type": "boolean", "description": "true: from a video, the one frame at `start` as a picture."},
            }),
            &["project", "file", "name"],
        ),
        tool(
            "export",
            "Puts a file of the project into the workspace, for when the person wants the file itself and not a video: a changed picture, a cut of their footage, the voice-over.",
            json!({
                "project": project,
                "file": {"type": "string", "description": "Its path in the project."},
                "to": {"type": "string", "description": "Where it goes: a path in a folder handed to Motion, which replaces the file that is there. Default: beside the project's renders."},
            }),
            &["project", "file"],
        ),
        tool(
            "see",
            "Shows a picture to a model that sees and answers what is on it: a picture of a project, a reference that came with the request, or a frame a person drew on.",
            json!({
                "file": {"type": "string", "description": "With a project: its path in the project, such as assets/images/x.png. Without: its path in the workspace, as the request names it."},
                "project": {"type": "string", "description": "The project the file is in, for a file of a project."},
                "ask": {"type": "string", "description": "Something in particular to look for."},
            }),
            &["file"],
        ),
        tool(
            "locate",
            "Answers which elements of a project are under given points of the frame at a time, and where each is written. Use it with the points of a drawing a person made on a frame.",
            json!({
                "project": project,
                "at": {"type": "number", "description": "The time in seconds."},
                "points": {
                    "type": "array",
                    "items": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2},
                    "description": "Points as [x, y] in fractions of the width and the height, from the top left.",
                },
            }),
            &["project", "at", "points"],
        ),
        tool(
            "render",
            "Renders a project to a video file in the workspace and answers its path. It can take minutes: when it answers that it is still working, call motion_wait.",
            json!({
                "project": project,
                "quality": {"type": "string", "enum": ["draft", "looks", "final"], "description": "looks (default): clear, for showing while you work. draft: rough and a little faster, for a quick check only. final: for the video the person keeps."},
                "name": {"type": "string", "description": "The file's name without its ending. Default: the project's name."},
            }),
            &["project"],
        ),
        tool(
            "wait",
            "Waits for the work a tool said is still going (a render, an installation) and answers its result once it is done.",
            json!({}),
            &[],
        ),
    ]
}

/// The agent as Otake is told of it.
pub fn director() -> Agent {
    Agent {
        id: ID.to_owned(),
        name: "Motion".to_owned(),
        description:
            "Makes a short motion video from a request, in any aspect ratio, with a voice-over."
                .to_owned(),
        instructions: INSTRUCTIONS.to_owned(),
        tools: tools().into_iter().map(|tool| tool.name).collect(),
        suggestions: vec![
            "A 20 second vertical teaser for what this workspace is about".to_owned(),
            "A square 15 second video that explains one of our notes".to_owned(),
        ],
    }
}

/// What stands in the plugin now, put under the instructions before each run: a run does
/// not see the runs before it.
pub fn brief(working: Option<&str>) -> String {
    let mut lines = Vec::new();
    match setup::cli_version() {
        Some(version) => lines.push(format!("HyperFrames {version} is installed.")),
        None => lines.push(
            "Motion is not set up on this Otake: HyperFrames is not installed. An admin opens \
             Settings, Plugins, Motion and chooses Install. Tell the person so and stop."
                .to_owned(),
        ),
    }
    match render::output() {
        Ok(folder) => lines.push(format!(
            "Videos go to the folder `{folder}` of the workspace."
        )),
        Err(e) => lines.push(e.message),
    }
    let known: Vec<String> = skills::list().into_iter().map(|skill| skill.name).collect();
    lines.push(format!("Skills: {}.", known.join(", ")));
    if !known.iter().any(|name| name.starts_with("bikin-")) {
        lines.push("The bikinmotion skills are not installed here.".to_owned());
    }
    lines.push(format!(
        "The voice is {} ({}); frames are looked at by {}.",
        gemini::voice(),
        gemini::voice_model(),
        gemini::vision_model()
    ));
    if let Some(working) = working {
        lines.push(format!(
            "Motion is still working on {working}: call `motion_wait` before anything else."
        ));
    }
    match project::list() {
        Ok(projects) => lines.push(format!("Projects:\n{projects}")),
        Err(e) => lines.push(e.message),
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_agent_names_every_tool_and_the_instructions_name_real_ones() {
        let agent = director();
        let names: Vec<String> = tools().into_iter().map(|tool| tool.name).collect();
        assert_eq!(agent.tools, names);
        // Every `motion_x` the instructions and the tools' own texts speak of is a tool.
        let mut texts = vec![INSTRUCTIONS.to_owned()];
        texts.extend(tools().into_iter().map(|tool| tool.description));
        for text in texts {
            for word in
                text.split(|letter: char| !(letter.is_ascii_alphanumeric() || letter == '_'))
            {
                // "motion_..." alone is how the instructions name them all.
                if let Some(tool) = word.strip_prefix("motion_").filter(|tool| !tool.is_empty()) {
                    assert!(names.iter().any(|name| name == tool), "no tool `{tool}`");
                }
            }
        }
    }
}
