//! Just enough HTTP for the devws page: one request per connection, read
//! whole, and one response with the headers every answer carries.

use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;
use std::io::{BufRead, Read, Write};

/// The most a request may carry: an answer may carry an image of the
/// user's for each of a round's eight references, each at most 10 MB.
pub const MAX_BODY: usize = 90 * 1024 * 1024;
const MAX_HEAD: usize = 16 * 1024;

/// The page's own policy: its script file, its images, nothing from
/// elsewhere.
pub const PAGE_POLICY: &str = "default-src 'none'; img-src 'self' data: blob:; style-src 'unsafe-inline'; script-src 'self'; connect-src 'self'; frame-src 'self'; form-action 'self'; base-uri 'none'";

/// A mockup or SVG: no scripts, no network, its own sandbox even when opened
/// on its own.
pub const MOCKUP_POLICY: &str = "default-src 'none'; img-src 'self' data:; style-src 'unsafe-inline' data:; font-src data:; sandbox";

#[derive(Debug, PartialEq)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub content_type: String,
    pub body: Vec<u8>,
}

impl Request {
    /// The path without its query.
    pub fn route(&self) -> &str {
        self.path.split('?').next().unwrap_or("")
    }
}

#[derive(Debug, PartialEq)]
pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub policy: &'static str,
    pub location: Option<String>,
    /// A file name: the browser saves the body under it, not shows it.
    pub download: Option<String>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn page(status: u16, body: String) -> Self {
        Response {
            status,
            content_type: "text/html; charset=utf-8",
            policy: PAGE_POLICY,
            location: None,
            download: None,
            body: body.into_bytes(),
        }
    }

    pub fn not_found() -> Self {
        Response::page(404, "not found".to_string())
    }

    pub fn back_to(location: String) -> Self {
        Response {
            status: 303,
            content_type: "text/plain",
            policy: PAGE_POLICY,
            location: Some(location),
            download: None,
            body: Vec::new(),
        }
    }

    pub fn script(text: &str) -> Self {
        Response {
            status: 200,
            content_type: "text/javascript; charset=utf-8",
            policy: PAGE_POLICY,
            location: None,
            download: None,
            body: text.as_bytes().to_vec(),
        }
    }

    pub fn json(value: &serde_json::Value) -> Self {
        Response {
            status: 200,
            content_type: "application/json",
            policy: PAGE_POLICY,
            location: None,
            download: None,
            body: value.to_string().into_bytes(),
        }
    }
}

pub fn read_request(stream: &mut impl BufRead) -> Result<Request> {
    let mut head = Vec::new();
    loop {
        let mut line = Vec::new();
        let read = stream.take(MAX_HEAD as u64).read_until(b'\n', &mut line)?;
        ensure!(read > 0, "the connection closed");
        head.extend_from_slice(&line);
        ensure!(head.len() <= MAX_HEAD, "the request's head is too long");
        if line == b"\r\n" || line == b"\n" {
            break;
        }
    }
    let head = String::from_utf8(head).context("the request's head is not text")?;
    let mut lines = head.lines();
    let mut first = lines.next().unwrap_or("").split_whitespace();
    let method = first.next().unwrap_or("").to_string();
    let path = first.next().unwrap_or("").to_string();
    let (mut length, mut content_type) = (0usize, String::new());
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        match name.trim().to_ascii_lowercase().as_str() {
            "content-length" => length = value.trim().parse().context("a wrong Content-Length")?,
            "content-type" => content_type = value.trim().to_string(),
            _ => {}
        }
    }
    ensure!(length <= MAX_BODY, "the request is too large");
    let mut body = vec![0u8; length];
    stream.read_exact(&mut body)?;
    Ok(Request {
        method,
        path,
        content_type,
        body,
    })
}

pub fn write_response(mut stream: impl Write, response: &Response) -> Result<()> {
    let reason = match response.status {
        200 => "OK",
        303 => "See Other",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        _ => "Error",
    };
    let mut head = format!(
        "HTTP/1.1 {} {reason}\r\nContent-Type: {}\r\nContent-Length: {}\r\nContent-Security-Policy: {}\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nCache-Control: no-store\r\nX-Frame-Options: SAMEORIGIN\r\nConnection: close\r\n",
        response.status,
        response.content_type,
        response.body.len(),
        response.policy
    );
    if let Some(location) = &response.location {
        head.push_str(&format!("Location: {location}\r\n"));
    }
    if let Some(name) = &response.download {
        // Only what a header and the quotes allow stays in the name.
        let name: String = name
            .chars()
            .filter(|character| character.is_ascii_alphanumeric() || "._-".contains(*character))
            .collect();
        head.push_str(&format!(
            "Content-Disposition: attachment; filename=\"{name}\"\r\n"
        ));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(&response.body)?;
    stream.flush()?;
    Ok(())
}

#[derive(Debug)]
pub struct Part {
    pub name: String,
    pub body: Vec<u8>,
}

fn find(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    haystack
        .get(from..)?
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|position| position + from)
}

/// The boundary of a `multipart/form-data` request, when it is one.
pub fn boundary(request: &Request) -> Option<String> {
    request
        .content_type
        .split(';')
        .find_map(|part| part.trim().strip_prefix("boundary="))
        .map(|boundary| boundary.trim_matches('"').to_string())
}

/// The parts of a `multipart/form-data` body.
pub fn multipart(body: &[u8], boundary: &str) -> Vec<Part> {
    let delimiter = format!("--{boundary}").into_bytes();
    let mut parts = Vec::new();
    let Some(mut start) = find(body, &delimiter, 0) else {
        return parts;
    };
    loop {
        start += delimiter.len();
        if body.get(start..start + 2) == Some(b"--") {
            break;
        }
        let Some(head_end) = find(body, b"\r\n\r\n", start) else {
            break;
        };
        let Some(next) = find(body, &delimiter, head_end) else {
            break;
        };
        let head = String::from_utf8_lossy(&body[start..head_end]);
        let name = head
            .split(';')
            .find_map(|field| field.trim().strip_prefix("name="))
            .map(|name| {
                name.split(['\r', '\n'])
                    .next()
                    .unwrap_or("")
                    .trim_matches('"')
                    .to_string()
            })
            .unwrap_or_default();
        let end = next.saturating_sub(2).max(head_end + 4);
        parts.push(Part {
            name,
            body: body[head_end + 4..end].to_vec(),
        });
        start = next;
    }
    parts
}

/// The fields of an `application/x-www-form-urlencoded` body.
pub fn form_fields(body: &[u8]) -> BTreeMap<String, String> {
    String::from_utf8_lossy(body)
        .split('&')
        .filter_map(|pair| {
            let (name, value) = pair.split_once('=')?;
            Some((decode(name), decode(value)))
        })
        .collect()
}

/// `text` for a URL's query: letters, digits and `-._~` stay, every other
/// byte is `%XX`.
pub fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (byte as char).to_string()
            }
            byte => format!("%{byte:02X}"),
        })
        .collect()
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => out.push(b' '),
            b'%' if index + 2 < bytes.len() => {
                match u8::from_str_radix(&text[index + 1..index + 3], 16) {
                    Ok(byte) => {
                        out.push(byte);
                        index += 2;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            byte => out.push(byte),
        }
        index += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufReader;

    #[test]
    fn a_request_is_read_from_the_wire() {
        let wire = "POST /team/t/answer/G9 HTTP/1.1\r\nHost: x\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: 11\r\n\r\nv_r1=reject";
        let request = read_request(&mut BufReader::new(wire.as_bytes())).unwrap();
        assert_eq!(request.method, "POST");
        assert_eq!(request.route(), "/team/t/answer/G9");
        assert_eq!(request.body, b"v_r1=reject");
        let huge = format!(
            "POST / HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
            MAX_BODY + 1
        );
        assert!(read_request(&mut BufReader::new(huge.as_bytes())).is_err());
    }

    #[test]
    fn forms_and_parts_are_read() {
        let fields = form_fields(b"c_r1=less+shadow%21&comment=");
        assert_eq!(fields["c_r1"], "less shadow!");
        assert_eq!(fields["comment"], "");
        let body = b"--B\r\nContent-Disposition: form-data; name=\"note_0\"\r\n\r\ncalm\r\n--B\r\nContent-Disposition: form-data; name=\"image\"; filename=\"a.png\"\r\n\r\nPNG\r\n--B--\r\n";
        let parts = multipart(body, "B");
        assert_eq!(parts.len(), 2);
        assert_eq!(
            (parts[0].name.as_str(), parts[0].body.as_slice()),
            ("note_0", &b"calm"[..])
        );
        assert_eq!(parts[1].body, b"PNG");
        assert_eq!(
            escape("<a href=\"x\">'"),
            "&lt;a href=&quot;x&quot;&gt;&#39;"
        );
    }
}
