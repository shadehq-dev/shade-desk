//! What the site's RustFS bucket holds, as the window's Files list shows it: one folder level at a time (S3's
//! `ListObjectsV2` with `/` as the delimiter), and deleting one object. Asked with the `curl` in RustFS's image, which
//! signs the request (`--aws-sigv4`) with the keys on its stdin, as `files::prepare` sets the bucket's policy.

use crate::command::{finish, output_within, quiet};
use crate::container::Container;
use crate::site::FILES_BUCKET;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// How long RustFS may take to answer one request (curl's `--max-time`); `docker exec` gets ten seconds more before it
/// is stopped.
pub const CURL_SECONDS: u64 = 20;

/// How many entries one folder shows at most.
pub const MAX_KEYS: usize = 1000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Object {
    /// Its whole key, `media/2026/a.jpg`.
    pub key: String,
    /// The last part of the key.
    pub name: String,
    pub size: u64,
    /// As S3 says it: `2026-11-27T10:00:00.000Z`.
    pub modified: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    /// Its whole prefix, ending with `/`.
    pub prefix: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listing {
    pub prefix: String,
    pub folders: Vec<Folder>,
    pub objects: Vec<Object>,
    /// More than `MAX_KEYS` are there; the rest is not shown.
    pub cut: bool,
}

fn plain(text: &str) -> bool {
    !text.chars().any(char::is_control) && text.split('/').all(|part| part != "." && part != "..")
}

/// An object's key: not empty, no folder, no `.` or `..` part, no control characters, at most 1024 bytes.
pub fn check_key(key: &str) -> Result<()> {
    let ok = !key.is_empty() && !key.starts_with('/') && !key.ends_with('/') && key.len() <= 1024 && plain(key);
    ok.then_some(())
        .ok_or_else(|| Error::new(format!("\"{key}\" is not an object in the bucket")))
}

/// A folder's prefix: empty (the bucket's top) or a path ending with `/`.
pub fn check_prefix(prefix: &str) -> Result<()> {
    let ok = prefix.is_empty()
        || (prefix.ends_with('/') && !prefix.starts_with('/') && prefix.len() <= 1024 && plain(prefix));
    ok.then_some(())
        .ok_or_else(|| Error::new(format!("\"{prefix}\" is not a folder in the bucket")))
}

/// `text` percent-encoded as S3 signs it: unreserved characters as they are, `/` too when `slash`.
pub fn encode(text: &str, slash: bool) -> String {
    let mut encoded = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) || (slash && byte == b'/') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// The text of XML: its five entities and numeric ones read back.
fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let after = &rest[at..];
        let Some(end) = after.find(';') else {
            out.push_str(after);
            return out;
        };
        let entity = &after[1..end];
        let known = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => entity
                .strip_prefix("#x")
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .or_else(|| entity.strip_prefix('#').and_then(|dec| dec.parse().ok()))
                .and_then(char::from_u32),
        };
        match known {
            Some(character) => {
                out.push(character);
                rest = &after[end + 1..];
            }
            None => {
                out.push('&');
                rest = &after[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Each `<tag>…</tag>` in `xml`, in order.
fn elements<'a>(xml: &'a str, tag: &str) -> Vec<&'a str> {
    let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
    let mut found = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find(&open) {
        let inner = &rest[start + open.len()..];
        let Some(end) = inner.find(&close) else {
            break;
        };
        found.push(&inner[..end]);
        rest = &inner[end + close.len()..];
    }
    found
}

fn text_of(xml: &str, tag: &str) -> String {
    elements(xml, tag)
        .first()
        .map(|text| unescape(text))
        .unwrap_or_default()
}

fn last_part(path: &str) -> String {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// S3's `ListBucketResult` for `prefix`: its folders (`CommonPrefixes`) and objects, sorted by name.
pub fn parse_listing(prefix: &str, xml: &str) -> Result<Listing> {
    if !xml.contains("<ListBucketResult") {
        return Err(Error::new(format!(
            "RustFS did not list the bucket: {}",
            xml.chars().take(300).collect::<String>()
        )));
    }
    let mut folders: Vec<Folder> = elements(xml, "CommonPrefixes")
        .into_iter()
        .map(|common| text_of(common, "Prefix"))
        .map(|prefix| Folder {
            name: last_part(&prefix),
            prefix,
        })
        .collect();
    let mut objects: Vec<Object> = elements(xml, "Contents")
        .into_iter()
        .map(|contents| {
            let key = text_of(contents, "Key");
            Object {
                name: last_part(&key),
                size: text_of(contents, "Size").parse().unwrap_or(0),
                modified: text_of(contents, "LastModified"),
                key,
            }
        })
        // The folder itself, when something made it as an empty object.
        .filter(|object| object.key != prefix)
        .collect();
    folders.sort_by_key(|folder| folder.name.to_lowercase());
    objects.sort_by_key(|object| object.name.to_lowercase());
    Ok(Listing {
        prefix: prefix.to_string(),
        folders,
        objects,
        cut: text_of(xml, "IsTruncated") == "true",
    })
}

/// A signed request to the RustFS in `container`: its body and HTTP status.
fn signed(container: &Container, method: &str, url: &str, what: &str) -> Result<(String, u16)> {
    let user = container
        .secrets
        .iter()
        .map(|(_, value)| value.as_str())
        .collect::<Vec<_>>()
        .join(":");
    let mut command = quiet("docker");
    command
        .args(["exec", "-i", &container.name, "curl", "-sS", "-K", "-"])
        .args(["--max-time", &CURL_SECONDS.to_string()])
        .args(["--aws-sigv4", "aws:amz:us-east-1:s3", "-X", method])
        .args(["-w", "\n%{http_code}", url]);
    let output = output_within(
        &mut command,
        format!("user = \"{user}\"\n").into_bytes(),
        Duration::from_secs(CURL_SECONDS + 10),
        what,
    )?;
    let answer = finish(Ok(output), what)?;
    let (body, status) = answer.rsplit_once('\n').unwrap_or(("", answer.as_str()));
    Ok((body.to_string(), status.trim().parse().unwrap_or(0)))
}

/// One folder of the bucket. Blocking.
pub fn list(container: &Container, prefix: &str) -> Result<Listing> {
    check_prefix(prefix)?;
    let url = format!(
        "http://127.0.0.1:9000/{FILES_BUCKET}?delimiter=%2F&list-type=2&max-keys={MAX_KEYS}&prefix={}",
        encode(prefix, false)
    );
    let (body, status) = signed(container, "GET", &url, "listing the bucket")?;
    if status != 200 {
        return Err(Error::new(format!("RustFS answered {status} to the listing: {body}")));
    }
    parse_listing(prefix, &body)
}

/// Puts one object into the bucket, its bytes on curl's stdin (the signing config goes through a temp file, so
/// stdin is the body). Blocking.
pub fn put(container: &Container, key: &str, data: &[u8]) -> Result<()> {
    check_key(key)?;
    let url = format!("http://127.0.0.1:9000/{FILES_BUCKET}/{}", encode(key, true));
    let config = std::env::temp_dir().join(format!("shade-desk-upload-{}.cfg", crate::secrets::random_hex(8)?));
    let user = container
        .secrets
        .iter()
        .map(|(_, value)| value.as_str())
        .collect::<Vec<_>>()
        .join(":");
    std::fs::write(&config, format!("user = \"{user}\"\n"))
        .map_err(|error| Error::new(format!("writing {}: {error}", config.display())))?;
    let mut command = quiet("docker");
    command
        .args([
            "exec",
            "-i",
            &container.name,
            "curl",
            "-sS",
            "-K",
            &config.to_string_lossy(),
        ])
        .args(["--max-time", &CURL_SECONDS.to_string()])
        .args(["--aws-sigv4", "aws:amz:us-east-1:s3", "-X", "PUT"])
        .args(["--data-binary", "@-"])
        .args(["-w", "\n%{http_code}", &url]);
    let output = output_within(
        &mut command,
        data.to_vec(),
        Duration::from_secs(CURL_SECONDS + 10),
        "uploading to the bucket",
    );
    let _ = std::fs::remove_file(&config);
    let output = output?;
    let answer = finish(Ok(output), "uploading to the bucket")?;
    let (_, status) = answer.rsplit_once('\n').unwrap_or(("", answer.as_str()));
    let status = status.trim().parse().unwrap_or(0);
    if !(200..300).contains(&status) {
        return Err(Error::new(format!("RustFS answered {status} to uploading {key}")));
    }
    Ok(())
}

/// Deletes one object. Blocking.
pub fn delete(container: &Container, key: &str) -> Result<()> {
    check_key(key)?;
    let url = format!("http://127.0.0.1:9000/{FILES_BUCKET}/{}", encode(key, true));
    let (body, status) = signed(container, "DELETE", &url, "deleting from the bucket")?;
    if status != 204 && status != 200 {
        return Err(Error::new(format!(
            "RustFS answered {status} to deleting {key}: {body}"
        )));
    }
    Ok(())
}
