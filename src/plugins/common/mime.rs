//! Minimal MIME message parser compatible with the parts of `email.message`
//! used by the userdata plugins (`get_content_type`, `get_filename`,
//! `get_payload(decode=True)` and `walk()`).

use std::collections::HashMap;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MimePart {
    pub headers: Vec<(String, String)>,
    pub content_type: String,
    pub content_type_params: HashMap<String, String>,
    pub disposition_params: HashMap<String, String>,
    pub raw_body: Vec<u8>,
    pub payload: Vec<u8>,
    pub parts: Vec<MimePart>,
}

fn parse_params(value: &str) -> HashMap<String, String> {
    let mut params = HashMap::new();
    // Split on ';' outside quotes.
    let mut segments: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut escape = false;
    for ch in value.chars() {
        if escape {
            current.push(ch);
            escape = false;
            continue;
        }
        if ch == '\\' && in_quotes {
            escape = true;
            current.push(ch);
            continue;
        }
        if ch == '"' {
            in_quotes = !in_quotes;
            current.push(ch);
            continue;
        }
        if ch == ';' && !in_quotes {
            segments.push(current.clone());
            current.clear();
        } else {
            current.push(ch);
        }
    }
    segments.push(current);

    for segment in segments {
        let Some((key, raw_value)) = segment.split_once('=') else {
            continue;
        };
        let key = key.trim().to_lowercase();
        if key.is_empty() {
            continue;
        }
        let mut value = raw_value.trim().to_string();
        if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
            value = value[1..value.len() - 1]
                .replace("\\\"", "\"")
                .replace("\\\\", "\\");
        }
        params.insert(key, value);
    }
    params
}

fn split_header_body(raw: &str) -> (&str, &str) {
    let mut best: Option<(usize, usize)> = None;
    for (sep, sep_len) in [("\r\n\r\n", 4usize), ("\n\n", 2usize)] {
        if let Some(pos) = raw.find(sep) {
            if best.map(|(p, _)| pos < p).unwrap_or(true) {
                best = Some((pos, sep_len));
            }
        }
    }
    if let Some((pos, sep_len)) = best {
        return (&raw[..pos], &raw[pos + sep_len..]);
    }
    // No blank line: a line that is not a header starts the body (email
    // parser behaviour for messages like "just a body").
    let mut offset = 0usize;
    for line in raw.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        let is_header = trimmed.starts_with(' ') || trimmed.starts_with('\t') || trimmed.contains(':');
        if !trimmed.is_empty() && !is_header {
            return (&raw[..offset], &raw[offset..]);
        }
        offset += line.len();
    }
    (raw, "")
}

fn decode_transfer_encoding(body: &[u8], encoding: &str) -> Vec<u8> {
    use base64::Engine;
    match encoding.trim().to_ascii_lowercase().as_str() {
        "base64" => {
            let cleaned: Vec<u8> = body
                .iter()
                .copied()
                .filter(|b| !b.is_ascii_whitespace())
                .collect();
            base64::engine::general_purpose::STANDARD
                .decode(&cleaned)
                .unwrap_or_else(|_| body.to_vec())
        }
        "quoted-printable" => decode_quoted_printable(body),
        _ => body.to_vec(),
    }
}

fn decode_quoted_printable(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < data.len() {
        if data[i] == b'=' {
            if i + 1 < data.len() && data[i + 1] == b'\n' {
                i += 2;
                continue;
            }
            if i + 2 < data.len() && data[i + 1] == b'\r' && data[i + 2] == b'\n' {
                i += 3;
                continue;
            }
            if i + 2 < data.len() {
                let hi = (data[i + 1] as char).to_digit(16);
                let lo = (data[i + 2] as char).to_digit(16);
                if let (Some(hi), Some(lo)) = (hi, lo) {
                    out.push(((hi << 4) | lo) as u8);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(data[i]);
        i += 1;
    }
    out
}

fn strip_trailing_newline(block: &[u8]) -> Vec<u8> {
    if block.ends_with(b"\r\n") {
        block[..block.len() - 2].to_vec()
    } else if block.ends_with(b"\n") {
        block[..block.len() - 1].to_vec()
    } else {
        block.to_vec()
    }
}

impl MimePart {
    /// Parse a raw RFC 822/MIME message.
    pub fn parse_message(raw: &str) -> Self {
        let (headers_text, body_text) = split_header_body(raw);

        let mut headers: Vec<(String, String)> = Vec::new();
        for line in headers_text.split('\n') {
            let line = line.trim_end_matches('\r');
            if line.is_empty() {
                continue;
            }
            if line.starts_with(' ') || line.starts_with('\t') {
                if let Some((_, value)) = headers.last_mut() {
                    value.push(' ');
                    value.push_str(line.trim());
                }
                continue;
            }
            if let Some((name, value)) = line.split_once(':') {
                headers.push((name.trim().to_lowercase(), value.trim().to_string()));
            }
        }

        let header_value = |name: &str| -> Option<&str> {
            headers
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.as_str())
        };

        let mut content_type_params = HashMap::new();
        let content_type = match header_value("content-type") {
            Some(value) => {
                let mut parts = value.splitn(2, ';');
                let ct = parts.next().unwrap_or("").trim().to_lowercase();
                if let Some(rest) = parts.next() {
                    content_type_params = parse_params(rest);
                }
                if ct.is_empty() {
                    "text/plain".to_string()
                } else {
                    ct
                }
            }
            None => "text/plain".to_string(),
        };

        let disposition_params = match header_value("content-disposition") {
            Some(value) => {
                let rest = value.splitn(2, ';').nth(1).unwrap_or("");
                parse_params(rest)
            }
            None => HashMap::new(),
        };

        let encoding = header_value("content-transfer-encoding").unwrap_or("7bit");
        let raw_body = body_text.as_bytes().to_vec();
        let payload = decode_transfer_encoding(&raw_body, encoding);

        let mut parts = Vec::new();
        if content_type.starts_with("multipart/") {
            if let Some(boundary) = content_type_params.get("boundary") {
                if !boundary.is_empty() {
                    parts = parse_multipart(body_text, boundary);
                }
            }
        }

        Self {
            headers,
            content_type,
            content_type_params,
            disposition_params,
            raw_body,
            payload,
            parts,
        }
    }

    pub fn content_type(&self) -> &str {
        &self.content_type
    }

    pub fn filename(&self) -> Option<&str> {
        self.disposition_params
            .get("filename")
            .or_else(|| self.content_type_params.get("name"))
            .map(String::as_str)
    }

    pub fn payload(&self) -> &[u8] {
        &self.payload
    }

    /// Return this part followed by all descendants in document order
    /// (mirrors `email.message.Message.walk()`).
    pub fn walk(&self) -> Vec<&MimePart> {
        let mut out = vec![self];
        for part in &self.parts {
            out.extend(part.walk());
        }
        out
    }

    pub fn is_multipart(&self) -> bool {
        !self.parts.is_empty()
    }
}

fn parse_multipart(body: &str, boundary: &str) -> Vec<MimePart> {
    let delimiter = format!("--{boundary}");
    let closing = format!("--{boundary}--");
    let bytes = body.as_bytes();
    let mut parts = Vec::new();
    let mut current: Vec<&[u8]> = Vec::new();
    let mut seen_boundary = false;
    let mut closed = false;

    let mut start = 0usize;
    while start <= bytes.len() {
        let (line, next_start) = match bytes[start..].iter().position(|&b| b == b'\n') {
            Some(rel) => (&bytes[start..start + rel + 1], start + rel + 1),
            None => {
                if start >= bytes.len() {
                    break;
                }
                (&bytes[start..], bytes.len() + 1)
            }
        };
        let trimmed = trim_ascii_end(line);
        let trimmed_str = String::from_utf8_lossy(trimmed);
        let is_delim = trimmed_str == delimiter;
        let is_close = trimmed_str == closing || trimmed_str.starts_with(&format!("{closing} "));

        if is_delim || is_close {
            if seen_boundary && !current.is_empty() {
                let joined: Vec<u8> = current.concat();
                let block = strip_trailing_newline(&joined);
                let block_str = String::from_utf8_lossy(&block);
                parts.push(MimePart::parse_message(&block_str));
            }
            current.clear();
            seen_boundary = true;
            if is_close {
                closed = true;
                break;
            }
        } else if seen_boundary {
            current.push(line);
        }
        start = next_start;
        if start > bytes.len() {
            break;
        }
    }

    if seen_boundary && !closed && !current.is_empty() {
        let joined: Vec<u8> = current.concat();
        let block = strip_trailing_newline(&joined);
        let block_str = String::from_utf8_lossy(&block);
        parts.push(MimePart::parse_message(&block_str));
    }

    parts
}

fn trim_ascii_end(data: &[u8]) -> &[u8] {
    let mut end = data.len();
    while end > 0 && matches!(data[end - 1], b' ' | b'\t' | b'\r' | b'\n') {
        end -= 1;
    }
    &data[..end]
}
