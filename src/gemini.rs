//! Gemini, for the two things the agent cannot do by itself: speak a voice-over, and look at
//! frames. The key is a secret of the plugin's settings: Otake puts it into the request, and
//! this program never holds it.

use base64::Engine as _;
use otake_plugin_sdk::host::http::Request;
use otake_plugin_sdk::{host, json, Error, Result, Value};

use crate::{paths, text};

const API: &str = "https://generativelanguage.googleapis.com/v1beta/models";
/// A voice-over is spoken line by line: a long text makes an answer larger than a plugin
/// takes at once.
const MOST_SPOKEN: usize = 1200;

/// A setting of the plugin, or what stands in for it when it is empty.
pub fn setting(key: &str, otherwise: &str) -> String {
    host::setting(key)
        .ok()
        .flatten()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| otherwise.to_owned())
}

pub fn voice_model() -> String {
    setting("tts_model", "gemini-3.8-flash-tts")
}

pub fn voice() -> String {
    setting("tts_voice", "Kore")
}

pub fn vision_model() -> String {
    setting("vision_model", "gemini-3.8-flash")
}

pub fn generate(model: &str, body: &Value) -> Result<Value> {
    let response = Request::post(format!("{API}/{model}:generateContent"))
        .header("x-goog-api-key", "${secret.gemini_api_key}")
        .json(body)?
        .send()
        .map_err(|e| {
            Error::unavailable(format!(
                "Gemini could not be asked: {}. Is the Gemini API key filled in, in the settings \
                 of the Motion plugin?",
                e.message
            ))
        })?;
    let said: Value = serde_json::from_slice(&response.body).unwrap_or(Value::Null);
    if response.status != 200 {
        let reason = said["error"]["message"]
            .as_str()
            .unwrap_or("no reason given");
        return Err(Error::unavailable(format!(
            "Gemini answered {} for the model {model}: {reason}",
            response.status
        )));
    }
    Ok(said)
}

/// A WAV file from 16-bit samples of one channel.
fn wav(samples: &[u8], rate: u32) -> Vec<u8> {
    let size = samples.len() as u32;
    let mut file = Vec::with_capacity(samples.len() + 44);
    file.extend_from_slice(b"RIFF");
    file.extend_from_slice(&(36 + size).to_le_bytes());
    file.extend_from_slice(b"WAVEfmt ");
    file.extend_from_slice(&16u32.to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes());
    file.extend_from_slice(&rate.to_le_bytes());
    file.extend_from_slice(&(rate * 2).to_le_bytes());
    file.extend_from_slice(&2u16.to_le_bytes());
    file.extend_from_slice(&16u16.to_le_bytes());
    file.extend_from_slice(b"data");
    file.extend_from_slice(&size.to_le_bytes());
    file.extend_from_slice(samples);
    file
}

/// How long a WAV file plays, from its `fmt ` and `data` parts.
pub fn seconds(file: &[u8]) -> Option<f64> {
    if file.len() < 12 || &file[..4] != b"RIFF" || &file[8..12] != b"WAVE" {
        return None;
    }
    let number = |at: usize| {
        file.get(at..at + 4)
            .map(|bytes| u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    };
    let (mut at, mut rate, mut data) = (12, None, None);
    while let (Some(name), Some(size)) = (file.get(at..at + 4), number(at + 4)) {
        match name {
            // The bytes a second, after the format, the channels and the sample rate.
            b"fmt " => rate = number(at + 16),
            // A file written as a stream says a size it did not know: the rest is sound.
            b"data" => data = Some((size as usize).min(file.len() - at - 8)),
            _ => {}
        }
        at += 8 + size as usize + (size as usize % 2);
    }
    match (rate, data) {
        (Some(rate), Some(data)) if rate > 0 => Some(data as f64 / f64::from(rate)),
        _ => None,
    }
}

/// Speaks `words` into `assets/voice/<name>.wav` of the project and answers how long it is.
pub fn speak(
    project: &str,
    name: &str,
    words: &str,
    voice_name: &str,
    style: &str,
) -> Result<String> {
    let folder = paths::project(project)?;
    let words = words.trim();
    if words.is_empty() {
        return Err(Error::invalid("there is nothing to say"));
    }
    if words.chars().count() > MOST_SPOKEN {
        return Err(Error::invalid(format!(
            "at most {MOST_SPOKEN} characters are spoken at once: speak the voice-over scene by scene"
        )));
    }
    let name = paths::slug(name)?;
    let voice_name = match voice_name.trim() {
        "" => voice(),
        chosen => chosen.to_owned(),
    };
    // How it is said goes before the words, as Gemini's speech models are told.
    let prompt = match style.trim() {
        "" => words.to_owned(),
        style => format!("{}: {words}", style.trim_end_matches([':', '.'])),
    };
    let said = generate(
        &voice_model(),
        &json!({
            "contents": [{"parts": [{"text": prompt}]}],
            "generationConfig": {
                "responseModalities": ["AUDIO"],
                "speechConfig": {"voiceConfig": {"prebuiltVoiceConfig": {"voiceName": voice_name}}},
            },
        }),
    )?;
    let sound = &said["candidates"][0]["content"]["parts"][0]["inlineData"];
    let Some(encoded) = sound["data"].as_str() else {
        let why = said["candidates"][0]["finishReason"]
            .as_str()
            .or_else(|| said["promptFeedback"]["blockReason"].as_str())
            .unwrap_or("no reason given");
        return Err(Error::unavailable(format!(
            "Gemini answered without sound ({why}). Say it in other words."
        )));
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|_| Error::unavailable("Gemini's sound does not decode"))?;
    let kind = sound["mimeType"].as_str().unwrap_or_default();
    let file = if bytes.starts_with(b"RIFF") {
        bytes
    } else {
        // Bare samples, with their rate in the kind: `audio/L16;codec=pcm;rate=24000`.
        let rate = kind
            .split(';')
            .find_map(|part| part.trim().strip_prefix("rate="))
            .and_then(|rate| rate.parse().ok())
            .unwrap_or(24_000);
        wav(&bytes, rate)
    };
    let length = seconds(&file).ok_or_else(|| {
        Error::unavailable("Gemini's sound is not a sound file this plugin reads")
    })?;
    let path = format!("assets/voice/{name}.wav");
    paths::made(folder.join("assets").join("voice"))?;
    std::fs::write(paths::inside(&folder, &path)?, &file)
        .map_err(|e| Error::internal(format!("cannot keep the voice-over: {e}")))?;
    // The words beside the sound: a later run reads what a clip says without hearing it.
    let _ = std::fs::write(folder.join(format!("assets/voice/{name}.txt")), words);
    Ok(format!(
        "Spoke `{path}` with the voice {voice_name}: {length:.2} s ({}). Give its clip that \
         length, and time the scene to it.",
        text::size(file.len() as u64)
    ))
}

/// Shows pictures to the model that sees, with a question, and answers what it says.
pub fn see(pictures: &[(String, Vec<u8>)], question: &str) -> Result<String> {
    let mut parts = vec![json!({"text": question})];
    for (label, picture) in pictures {
        parts.push(json!({"text": label}));
        parts.push(json!({"inline_data": {
            "mime_type": "image/jpeg",
            "data": base64::engine::general_purpose::STANDARD.encode(picture),
        }}));
    }
    let said = generate(&vision_model(), &json!({"contents": [{"parts": parts}]}))?;
    let answer: Vec<&str> = said["candidates"][0]["content"]["parts"]
        .as_array()
        .map(|parts| {
            parts
                .iter()
                .filter_map(|part| part["text"].as_str())
                .collect()
        })
        .unwrap_or_default();
    if answer.is_empty() {
        return Err(Error::unavailable(
            "the model that looks at frames answered nothing",
        ));
    }
    Ok(answer.join("\n").trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sound_file_says_how_long_it_plays() {
        let two_seconds = wav(&vec![0u8; 24_000 * 2 * 2], 24_000);
        assert_eq!(seconds(&two_seconds), Some(2.0));
        // Written as a stream: the sizes say more than there is.
        let mut streamed = wav(&vec![0u8; 48_000], 24_000);
        streamed[40..44].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(seconds(&streamed), Some(1.0));
        assert_eq!(seconds(b"not a sound file"), None);
    }
}
