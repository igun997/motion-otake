//! Text handed to the agent: long texts go in parts, since a tool's answer is cut after
//! 12,000 characters.

/// The characters of one part.
pub const PART: usize = 9000;

/// Part `number` (from 1) of `text`, with a line that says how many parts there are.
pub fn part(text: &str, number: usize) -> String {
    let count = text.chars().count();
    if count <= PART {
        return text.to_owned();
    }
    let parts = count.div_ceil(PART);
    let number = number.clamp(1, parts);
    let piece: String = text.chars().skip((number - 1) * PART).take(PART).collect();
    let more = if number < parts {
        format!(" Ask for part {} to read on.", number + 1)
    } else {
        String::new()
    };
    format!("[Part {number} of {parts}.{more}]\n\n{piece}")
}

/// Whether a file of this name is text a model can read.
pub fn readable(name: &str) -> bool {
    let ending = name
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(
        ending.as_str(),
        "md" | "txt"
            | "json"
            | "html"
            | "htm"
            | "css"
            | "js"
            | "mjs"
            | "ts"
            | "svg"
            | "py"
            | "yaml"
            | "yml"
            | "toml"
            | "csv"
            | "srt"
            | "vtt"
            | "xml"
    )
}

/// A size as people read it.
pub fn size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{} KB", bytes.div_ceil(1024))
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_text_comes_in_parts() {
        let text = "é".repeat(PART * 2 + 10);
        let first = part(&text, 1);
        assert!(first.starts_with("[Part 1 of 3. Ask for part 2 to read on.]"));
        assert_eq!(first.matches('é').count(), PART);
        let last = part(&text, 9);
        assert!(last.starts_with("[Part 3 of 3.]"));
        assert_eq!(last.matches('é').count(), 10);
        assert_eq!(part("short", 4), "short");
    }
}
