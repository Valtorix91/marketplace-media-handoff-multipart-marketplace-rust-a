use crate::marketplace_handoff::{CompletedPart, SellerAsset, UploadPlan};
use std::fmt;
use std::process::Command;
use std::thread;
use std::time::Duration;

const BASE_URL: &str = "https://api.infrai.cc";
const MAX_ATTEMPTS: u32 = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InfraiError {
    MissingApiKey,
    Transport(String),
    InvalidEnvelope(String),
    Rejected {
        code: String,
        message: String,
        status: u16,
    },
}

impl fmt::Display for InfraiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingApiKey => write!(f, "INFRAI_API_KEY is not set"),
            Self::Transport(message) => write!(f, "transport error: {message}"),
            Self::InvalidEnvelope(message) => write!(f, "invalid response envelope: {message}"),
            Self::Rejected {
                code,
                message,
                status,
            } => write!(f, "request rejected ({status}, {code}): {message}"),
        }
    }
}

impl std::error::Error for InfraiError {}

#[derive(Debug, Clone)]
pub struct InfraiClient {
    api_key: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MultipartSession {
    pub upload_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresignedPart {
    pub url: String,
    pub method: String,
}

#[derive(Debug)]
struct Response {
    status: u16,
    retry_after: Option<u64>,
    body: String,
}

impl InfraiClient {
    pub fn from_env() -> Result<Self, InfraiError> {
        let api_key = std::env::var("INFRAI_API_KEY").map_err(|_| InfraiError::MissingApiKey)?;
        Ok(Self { api_key })
    }

    pub async fn abort_upload(&self, upload_id: &str) -> Result<(), InfraiError> {
        self.call(
            "DELETE",
            &format!("/v1/storage/multipart/abort/{}", segment(upload_id)),
            None,
        )?;
        Ok(())
    }

    pub async fn delete_bucket(&self, bucket: &str) -> Result<(), InfraiError> {
        self.call(
            "DELETE",
            &format!("/v1/storage/bucket/delete/{}", segment(bucket)),
            None,
        )?;
        Ok(())
    }

    pub async fn create_bucket(&self, name: &str) -> Result<(), InfraiError> {
        self.call(
            "POST",
            "/v1/storage/bucket/create",
            Some(&format!(r#"{{"name":"{}"}}"#, escape(name))),
        )?;
        Ok(())
    }

    // Canonical call: infrai.storage.multipart.create
    pub async fn create_upload(
        &self,
        bucket: &str,
        asset: &SellerAsset,
        plan: &UploadPlan,
    ) -> Result<MultipartSession, InfraiError> {
        let path = format!("/v1/storage/multipart/create/{}", segment(bucket));
        let body = format!(
            r#"{{"key":"{}","content_type":"{}","idempotency_key":"{}"}}"#,
            escape(&plan.object_key),
            escape(&asset.content_type),
            escape(&plan.idempotency_key)
        );
        let data = self.call("POST", &path, Some(&body))?;
        Ok(MultipartSession {
            upload_id: json_string(&data, "upload_id")?,
        })
    }

    pub async fn presign_part(
        &self,
        upload_id: &str,
        part_number: u32,
    ) -> Result<PresignedPart, InfraiError> {
        let path = format!(
            "/v1/storage/multipart/presign_part/{}/{}",
            segment(upload_id),
            part_number
        );
        let data = self.call("POST", &path, None)?;
        Ok(PresignedPart {
            url: json_string(&data, "url")?,
            method: json_string(&data, "method")?,
        })
    }

    pub async fn complete_upload(
        &self,
        upload_id: &str,
        parts: &[CompletedPart],
    ) -> Result<String, InfraiError> {
        let entries = parts
            .iter()
            .map(|part| {
                format!(
                    r#"{{"part_number":{},"etag":"{}"}}"#,
                    part.part_number,
                    escape(&part.etag)
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let body = format!(r#"{{"parts":[{entries}]}}"#);
        let path = format!("/v1/storage/multipart/complete/{}", segment(upload_id));
        let data = self.call("POST", &path, Some(&body))?;
        json_string(&data, "key")
    }

    fn call(&self, method: &str, path: &str, body: Option<&str>) -> Result<String, InfraiError> {
        let mut delay = 1;
        for attempt in 1..=MAX_ATTEMPTS {
            let response = self.send(method, path, body)?;
            let envelope = parse_envelope(&response.body, response.status);
            if response.status == 429 && attempt < MAX_ATTEMPTS {
                thread::sleep(Duration::from_secs(response.retry_after.unwrap_or(delay)));
                delay *= 2;
                continue;
            }
            return envelope;
        }
        unreachable!()
    }

    fn send(&self, method: &str, path: &str, body: Option<&str>) -> Result<Response, InfraiError> {
        let marker = "__INFRAI_STATUS__";
        let retry_marker = "__INFRAI_RETRY__";
        let mut command = Command::new("curl");
        command.args(["--silent", "--show-error", "--request", method]);
        command.args([
            "--header",
            &format!("Authorization: Bearer {}", self.api_key),
        ]);
        command.args(["--header", "Content-Type: application/json"]);
        if let Some(json) = body {
            command.args(["--data", json]);
        }
        command.args([
            "--write-out",
            &format!("\\n{marker}%{{http_code}}\\n{retry_marker}%{{header:retry-after}}"),
        ]);
        command.arg(format!("{BASE_URL}{path}"));
        let output = command
            .output()
            .map_err(|error| InfraiError::Transport(error.to_string()))?;
        if !output.status.success() {
            return Err(InfraiError::Transport(
                String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            ));
        }
        let text = String::from_utf8(output.stdout)
            .map_err(|error| InfraiError::InvalidEnvelope(error.to_string()))?;
        let (body_text, trailer) = text
            .rsplit_once(marker)
            .ok_or_else(|| InfraiError::InvalidEnvelope("missing HTTP status".into()))?;
        let (status_text, retry_text) = trailer
            .split_once(retry_marker)
            .ok_or_else(|| InfraiError::InvalidEnvelope("missing retry header".into()))?;
        let status = status_text
            .trim()
            .parse()
            .map_err(|_| InfraiError::InvalidEnvelope("bad HTTP status".into()))?;
        let retry_after = retry_text.trim().parse().ok();
        Ok(Response {
            status,
            retry_after,
            body: body_text.trim().to_owned(),
        })
    }
}

fn parse_envelope(body: &str, status: u16) -> Result<String, InfraiError> {
    if body.contains(r#""ok":true"#) || body.contains(r#""ok": true"#) {
        let start = body
            .find(r#""data"#)
            .ok_or_else(|| InfraiError::InvalidEnvelope("missing data".into()))?;
        return Ok(body[start..].to_owned());
    }
    if body.contains(r#""ok":false"#) || body.contains(r#""ok": false"#) {
        return Err(InfraiError::Rejected {
            code: json_string(body, "code").unwrap_or_else(|_| "unknown".into()),
            message: json_string(body, "message").unwrap_or_else(|_| "request was rejected".into()),
            status,
        });
    }
    Err(InfraiError::InvalidEnvelope("missing ok field".into()))
}

fn json_string(json: &str, field: &str) -> Result<String, InfraiError> {
    let needle = format!(r#""{field}""#);
    let after = json
        .find(&needle)
        .and_then(|index| {
            json[index + needle.len()..]
                .find(':')
                .map(|colon| &json[index + needle.len() + colon + 1..])
        })
        .ok_or_else(|| InfraiError::InvalidEnvelope(format!("missing {field}")))?;
    let quoted = after
        .trim_start()
        .strip_prefix('"')
        .ok_or_else(|| InfraiError::InvalidEnvelope(format!("{field} is not a string")))?;
    let end = quoted
        .find('"')
        .ok_or_else(|| InfraiError::InvalidEnvelope(format!("unterminated {field}")))?;
    Ok(quoted[..end].to_owned())
}

fn escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn segment(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}
