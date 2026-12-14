//! Pictures made by a model, for what code does not draw well: a scene like a photograph, a
//! textured background, a character.
//!
//! Two makers. The first is the workspace's own chat endpoint, when it also makes pictures on
//! the route OpenAI-compatible servers have for it (`/images/generations`): Otake asks it with
//! the workspace's key, which this program never holds. The second is Gemini's picture model
//! (Nano Banana), with the Gemini key of the plugin's settings. The first is tried when it is
//! there; the second makes the picture when the first cannot.

use base64::Engine as _;
use otake_plugin_sdk::{host, json, Error, Result, Value};

use crate::project::About;
use crate::{gemini, paths, project, run, text};

/// The sizes the picture route of OpenAI-compatible servers takes, with their shapes.
const SIZES: [(&str, f64); 3] = [
    ("1024x1024", 1.0),
    ("1024x1536", 1024.0 / 1536.0),
    ("1536x1024", 1536.0 / 1024.0),
];
/// The shapes Gemini's picture models take.
const SHAPES: [(&str, f64); 10] = [
    ("1:1", 1.0),
    ("2:3", 2.0 / 3.0),
    ("3:2", 3.0 / 2.0),
    ("3:4", 3.0 / 4.0),
    ("4:3", 4.0 / 3.0),
    ("4:5", 4.0 / 5.0),
    ("5:4", 5.0 / 4.0),
    ("9:16", 9.0 / 16.0),
    ("16:9", 16.0 / 9.0),
    ("21:9", 21.0 / 9.0),
];

/// The entry of `known` whose shape (width over height) is nearest to `shape`.
fn nearest(known: &[(&'static str, f64)], shape: f64) -> &'static str {
    known
        .iter()
        .min_by(|a, b| {
            (a.1.ln() - shape.ln())
                .abs()
                .total_cmp(&(b.1.ln() - shape.ln()).abs())
        })
        .map_or("1:1", |found| found.0)
}

/// Which makers this program found it cannot use, so that it does not ask them again for
/// every picture of a video.
#[derive(Default)]
pub struct Makers {
    /// Why the workspace's endpoint makes no pictures, once it said so.
    endpoint_refused: Option<String>,
}

/// A picture as its bytes, and who made it.
struct Made {
    bytes: Vec<u8>,
    by: String,
}

fn decoded(encoded: &str) -> Result<Vec<u8>> {
    base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|_| Error::unavailable("the picture that came back does not decode"))
}

/// One request to the workspace's chat endpoint, which Otake sends with the workspace's key
/// (Otake 0.14.1 and later; an older one does not know the call).
fn ask_endpoint(path: &str, body: &Value) -> Result<(u16, Vec<u8>)> {
    let mut answer = host::call("model.request", json!({"path": path, "body": body}))?;
    let status = answer["status"].as_u64().unwrap_or(0) as u16;
    let body = match (answer["body"].take(), answer["body_base64"].take()) {
        (Value::String(text), _) => text.into_bytes(),
        (_, Value::String(encoded)) => decoded(&encoded)?,
        _ => Vec::new(),
    };
    Ok((status, body))
}

impl Makers {
    /// The workspace's chat endpoint, asked for a picture. `Ok(None)`: it makes none, and
    /// why is remembered.
    fn endpoint(&mut self, prompt: &str, shape: f64) -> Result<Option<Made>> {
        let named = gemini::setting("image_model", "");
        // A model the admin named is always tried; the chat model only until it refuses.
        if named.is_empty() && self.endpoint_refused.is_some() {
            return Ok(None);
        }
        let mut body = json!({"prompt": prompt, "n": 1, "size": nearest(&SIZES, shape)});
        if !named.is_empty() {
            body["model"] = json!(named);
        }
        let (status, answer) = match ask_endpoint("/images/generations", &body) {
            Ok(answered) => answered,
            // An Otake before 0.14.1, or a workspace without a chat model.
            Err(e) => {
                self.endpoint_refused = Some(e.message);
                return Ok(None);
            }
        };
        let said: Value = serde_json::from_slice(&answer).unwrap_or(Value::Null);
        let picture = &said["data"][0];
        let by = if named.is_empty() {
            "the workspace's chat endpoint".to_owned()
        } else {
            format!("{named} of the workspace's chat endpoint")
        };
        if status == 200 {
            if let Some(encoded) = picture["b64_json"].as_str() {
                return Ok(Some(Made {
                    bytes: decoded(encoded)?,
                    by,
                }));
            }
            if let Some(address) = picture["url"].as_str() {
                return Ok(Some(Made {
                    bytes: fetched(address)?,
                    by,
                }));
            }
        }
        let reason = said["error"]["message"]
            .as_str()
            .map_or_else(|| format!("it answered {status}"), str::to_owned);
        self.endpoint_refused = Some(run::tail(&reason, 200));
        Ok(None)
    }

    /// Makes a picture for a project and keeps it in `assets/images`. With `from`, a picture
    /// of the project is changed as the prompt says.
    pub fn make(
        &mut self,
        project: &str,
        name: &str,
        prompt: &str,
        asked: &str,
        from: &str,
    ) -> Result<String> {
        let folder = paths::project(project)?;
        let prompt = prompt.trim();
        if prompt.is_empty() {
            return Err(Error::invalid("say what the picture shows"));
        }
        if prompt.chars().count() > 4000 {
            return Err(Error::invalid(
                "a picture is described in at most 4000 characters",
            ));
        }
        let name = paths::slug(name)?;
        let asked = match asked.trim() {
            "" => None,
            asked => Some(project::size(asked)?),
        };
        let ratio = |(width, height): (u32, u32)| f64::from(width) / f64::from(height);
        if !from.trim().is_empty() {
            // A picture is changed by Gemini: the picture route of a chat endpoint takes
            // words only. It keeps its shape unless another was asked for.
            let source = std::fs::read(paths::inside(&folder, from)?).map_err(|_| {
                Error::not_found(format!(
                    "there is no `{from}` in the project: see `motion_file_list`"
                ))
            })?;
            let made = nano_banana(prompt, asked.map(ratio), Some(&source))?;
            return keep(&folder, &name, &made);
        }
        // Without a shape of its own a picture has the project's.
        let shape = ratio(asked.unwrap_or_else(|| {
            let about = About::load(&folder);
            (about.width, about.height)
        }));
        let made = match self.endpoint(prompt, shape)? {
            Some(made) => made,
            None => nano_banana(prompt, Some(shape), None).map_err(|e| {
                let first = self
                    .endpoint_refused
                    .as_deref()
                    .map_or_else(String::new, |why| {
                        format!(" The workspace's chat endpoint made none either: {why}.")
                    });
                Error::unavailable(format!("{}{first}", e.message))
            })?,
        };
        keep(&folder, &name, &made)
    }
}

/// What kind of picture bytes are: its ending and its media type.
fn kind(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some(("png", "image/png")),
        [0xff, 0xd8, ..] => Some(("jpg", "image/jpeg")),
        [b'R', b'I', b'F', b'F', ..] => Some(("webp", "image/webp")),
        _ => None,
    }
}

/// Keeps a picture in a project's `assets/images` and says where it is.
fn keep(folder: &std::path::Path, name: &str, made: &Made) -> Result<String> {
    let (ending, _) = kind(&made.bytes)
        .ok_or_else(|| Error::unavailable("what came back is not a picture this plugin knows"))?;
    let path = format!("assets/images/{name}.{ending}");
    paths::made(folder.join("assets").join("images"))?;
    let file = paths::inside(folder, &path)?;
    std::fs::write(&file, &made.bytes)
        .map_err(|e| Error::internal(format!("cannot keep the picture: {e}")))?;
    let about = project::probe(&file).map_or_else(String::new, |about| format!("{about}, "));
    Ok(format!(
        "Made `{path}` ({about}{}) with {}. Look at it with `motion_see` (give the project \
         and this path) before you place it, and make it again in other words when it is \
         not what the scene needs.",
        text::size(made.bytes.len() as u64),
        made.by
    ))
}

/// A picture a server answered with an address instead of the bytes. The address is signed
/// and carries no key, so the program fetches it itself.
fn fetched(address: &str) -> Result<Vec<u8>> {
    if !address.starts_with("https://") {
        return Err(Error::unavailable(
            "the picture's address is not an https address",
        ));
    }
    let file = paths::scratch()?.join(format!("picture-{:x}", host::now()));
    let mut command = run::command("curl")?;
    command
        .args([
            "-fsSL",
            "--max-time",
            "120",
            "--max-filesize",
            "33554432",
            "-o",
        ])
        .arg(&file)
        .arg(address);
    run::run(command, std::time::Duration::from_secs(130))?.checked("fetching the picture")?;
    let bytes = std::fs::read(&file)
        .map_err(|e| Error::internal(format!("cannot read the picture: {e}")))?;
    let _ = std::fs::remove_file(&file);
    Ok(bytes)
}

/// The most a picture to change may weigh: it travels to Gemini inside the request.
const MOST_SOURCE: usize = 5 * 1024 * 1024;

/// Gemini's picture model. With `source`, that picture is changed as the prompt says; without
/// a shape it keeps its own.
fn nano_banana(prompt: &str, shape: Option<f64>, source: Option<&[u8]>) -> Result<Made> {
    let model = gemini::setting("gemini_image_model", "gemini-3.1-flash-image");
    let mut parts = Vec::new();
    if let Some(source) = source {
        let (_, media) = kind(source)
            .ok_or_else(|| Error::invalid("only a PNG, JPEG or WebP picture can be changed"))?;
        if source.len() > MOST_SOURCE {
            return Err(Error::invalid(
                "the picture is larger than 5 MB: make it smaller first with \
                 `motion_media_edit` and a width",
            ));
        }
        let data = base64::engine::general_purpose::STANDARD.encode(source);
        parts.push(json!({"inlineData": {"mimeType": media, "data": data}}));
    }
    parts.push(json!({"text": prompt}));
    let mut config = json!({"responseModalities": ["IMAGE"]});
    if let Some(shape) = shape {
        config["imageConfig"] = json!({"aspectRatio": nearest(&SHAPES, shape)});
    }
    let said = gemini::generate(
        &model,
        &json!({"contents": [{"parts": parts}], "generationConfig": config}),
    )?;
    let encoded = said["candidates"][0]["content"]["parts"]
        .as_array()
        .and_then(|parts| {
            parts
                .iter()
                .find_map(|part| part["inlineData"]["data"].as_str())
        });
    let Some(encoded) = encoded else {
        let why = said["candidates"][0]["finishReason"]
            .as_str()
            .or_else(|| said["promptFeedback"]["blockReason"].as_str())
            .unwrap_or("no reason given");
        return Err(Error::unavailable(format!(
            "Gemini made no picture ({why}). Describe it in other words."
        )));
    };
    Ok(Made {
        bytes: decoded(encoded)?,
        by: format!("{model} of Gemini"),
    })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use otake_plugin_sdk::host::testing::with_host;

    use super::*;

    #[test]
    fn a_shape_gets_the_nearest_size_a_maker_takes() {
        assert_eq!(nearest(&SIZES, 9.0 / 16.0), "1024x1536");
        assert_eq!(nearest(&SIZES, 16.0 / 9.0), "1536x1024");
        assert_eq!(nearest(&SIZES, 1.1), "1024x1024");
        assert_eq!(nearest(&SHAPES, 1080.0 / 1350.0), "4:5");
        assert_eq!(nearest(&SHAPES, 0.5), "9:16");
        assert_eq!(nearest(&SHAPES, 2.4), "21:9");
    }

    const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 1, 2, 3];
    const JPEG: &[u8] = &[0xff, 0xd8, 0xff, 4, 5, 6];

    /// A host with a setting or two, a chat endpoint that answers `endpoint`, and Gemini.
    fn host(
        image_model: &'static str,
        endpoint: Value,
        seen: Rc<RefCell<Vec<String>>>,
    ) -> impl FnMut(&str, Value) -> Result<Value> {
        let encode = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
        move |method, params| match method {
            "settings.get" => Ok(match params["key"].as_str() {
                Some("image_model") => json!(image_model),
                _ => Value::Null,
            }),
            "model.request" => {
                seen.borrow_mut().push(format!(
                    "endpoint {} {} {}",
                    params["path"].as_str().unwrap(),
                    params["body"]["size"].as_str().unwrap(),
                    params["body"]["model"].as_str().unwrap_or("-")
                ));
                Ok(endpoint.clone())
            }
            "http.request" => {
                let url = params["url"].as_str().unwrap();
                assert!(
                    url.contains("gemini-3.1-flash-image:generateContent"),
                    "{url}"
                );
                let asked: Value = serde_json::from_str(params["body"].as_str().unwrap()).unwrap();
                seen.borrow_mut().push(format!(
                    "gemini {} {}",
                    asked["generationConfig"]["imageConfig"]["aspectRatio"]
                        .as_str()
                        .unwrap_or("as it is"),
                    asked["contents"][0]["parts"][0]["inlineData"]["mimeType"]
                        .as_str()
                        .unwrap_or("words")
                ));
                let body = json!({"candidates": [{"content": {"parts": [
                    {"inlineData": {"mimeType": "image/jpeg", "data": encode(JPEG)}},
                ]}}]});
                Ok(json!({"status": 200, "headers": {}, "body": body.to_string()}))
            }
            other => panic!("not expected: {other}"),
        }
    }

    #[test]
    fn the_workspaces_endpoint_makes_the_picture_when_it_can() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let encoded = base64::engine::general_purpose::STANDARD.encode(PNG);
        let answer =
            json!({"status": 200, "body": json!({"data": [{"b64_json": encoded}]}).to_string()});
        let made = with_host(host("cx/painter", answer, seen.clone()), || {
            Makers::default().endpoint("a cat", 9.0 / 16.0)
        })
        .expect("asked")
        .expect("a picture");
        assert_eq!(made.bytes, PNG);
        assert_eq!(made.by, "cx/painter of the workspace's chat endpoint");
        assert_eq!(
            *seen.borrow(),
            ["endpoint /images/generations 1024x1536 cx/painter"]
        );
    }

    #[test]
    fn a_chat_endpoint_that_makes_no_pictures_is_asked_once() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let refusal = json!({"status": 400, "body": json!({"error": {"message": "not an image model"}}).to_string()});
        with_host(host("", refusal, seen.clone()), || {
            let mut makers = Makers::default();
            assert!(makers.endpoint("a cat", 1.0).expect("asked").is_none());
            assert_eq!(
                makers.endpoint_refused.as_deref(),
                Some("not an image model")
            );
            // The second picture goes straight to the other maker.
            assert!(makers.endpoint("a dog", 1.0).expect("not asked").is_none());
            let made = nano_banana("a dog", Some(1080.0 / 1920.0), None).expect("Gemini's picture");
            assert_eq!(made.bytes, JPEG);
            assert_eq!(made.by, "gemini-3.1-flash-image of Gemini");
            // A picture that is changed travels with the words and keeps its shape.
            nano_banana("make the sky red", None, Some(PNG)).expect("the changed picture");
            assert!(nano_banana("x", None, Some(b"not a picture")).is_err());
        });
        assert_eq!(
            *seen.borrow(),
            [
                "endpoint /images/generations 1024x1024 -",
                "gemini 9:16 words",
                "gemini as it is image/png"
            ]
        );
    }
}
