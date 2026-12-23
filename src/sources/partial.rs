//! Reads the start of a JSON object that may be cut off or far too long to load.
//!
//! Transcript lines can hold whole images, and a hook event can hold a whole file. The few short fields we need come early,
//! so this walks the text and hands out `"key": "value"` pairs until it ends.

pub struct Pair<'a> {
    /// How many brackets are open around the pair. Fields of the outermost object have depth 1.
    pub depth: usize,
    pub key: &'a str,
    /// As written, escapes included. Good enough for ids, names and types.
    pub value: &'a str,
}

pub struct TextPairs<'a> {
    text: &'a str,
    pos: usize,
    depth: usize,
}

pub fn text_pairs(text: &str) -> TextPairs<'_> {
    TextPairs {
        text,
        pos: 0,
        depth: 0,
    }
}

impl<'a> TextPairs<'a> {
    /// What was left when the pairs ended. It begins with the text that was cut off, if one was.
    pub fn rest(&self) -> &'a str {
        self.text.get(self.pos..).unwrap_or("")
    }

    /// Reads the string that starts at `pos` and moves behind it. None when it is cut off.
    fn string(&mut self) -> Option<&'a str> {
        let bytes = self.text.as_bytes();
        let start = self.pos + 1;
        let mut end = start;
        loop {
            match bytes.get(end)? {
                b'\\' => end += 2,
                b'"' => break,
                _ => end += 1,
            }
        }
        self.pos = end + 1;
        self.text.get(start..end)
    }

    fn next_byte(&mut self) -> Option<u8> {
        let bytes = self.text.as_bytes();
        while bytes.get(self.pos)?.is_ascii_whitespace() {
            self.pos += 1;
        }
        Some(bytes[self.pos])
    }
}

impl<'a> Iterator for TextPairs<'a> {
    type Item = Pair<'a>;

    fn next(&mut self) -> Option<Pair<'a>> {
        loop {
            match self.next_byte()? {
                b'{' | b'[' => {
                    self.depth += 1;
                    self.pos += 1;
                }
                b'}' | b']' => {
                    self.depth = self.depth.saturating_sub(1);
                    self.pos += 1;
                }
                b'"' => {
                    let key = self.string()?;
                    if self.next_byte()? != b':' {
                        continue; // A text inside a list, not a key.
                    }
                    self.pos += 1;
                    if self.next_byte()? == b'"' {
                        let value = self.string()?;
                        return Some(Pair {
                            depth: self.depth,
                            key,
                            value,
                        });
                    }
                }
                _ => self.pos += 1,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(text: &str) -> Vec<(usize, String, String)> {
        text_pairs(text)
            .map(|p| (p.depth, p.key.to_string(), p.value.to_string()))
            .collect()
    }

    #[test]
    fn finds_pairs_with_their_depth_and_stops_at_the_cut() {
        let got = all(
            r#"{ "type" : "user", "n": 1, "list": ["a","b"], "message": {"role":"user","content":[{"tool_use_id":"t-1","content":"cut of"#,
        );
        assert_eq!(
            got,
            [
                (1, "type".to_string(), "user".to_string()),
                (2, "role".to_string(), "user".to_string()),
                (4, "tool_use_id".to_string(), "t-1".to_string()),
            ]
        );
    }

    #[test]
    fn text_that_looks_like_json_stays_text() {
        let got = all(r#"{"say":"{\"type\":\"user\"} \\","type":"é"}"#);
        assert_eq!(got.len(), 2);
        assert_eq!(got[1], (1, "type".to_string(), "é".to_string()));
        for broken in [
            "",
            "{",
            "\"",
            "{\"a",
            "{\"a\"",
            "{\"a\":",
            "{\"a\":\"\\",
            "]]}}",
            "{\"a\":\"\\é",
        ] {
            assert!(all(broken).is_empty(), "{broken:?}");
        }
    }
}
