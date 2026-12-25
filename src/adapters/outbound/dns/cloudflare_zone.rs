//! `DnsZoneRecordsPort` over the Cloudflare API v4 (ADR-187). The token only
//! travels in the `Authorization` header; error messages never carry it.
use async_trait::async_trait;
use serde_json::{Value, json};
use tokio::sync::OnceCell;

use crate::domain::{
    dns_zone::{Change, LiveRecord, ZoneRecord},
    errors::DomainError,
    secret::SecretValue,
};
use crate::ports::outbound::dns_zone_records::DnsZoneRecordsPort;

pub const DEFAULT_API: &str = "https://api.cloudflare.com/client/v4";

/// The records of one Cloudflare zone, found by its name.
pub struct CloudflareZone {
    http: reqwest::Client,
    api: String,
    token: SecretValue,
    zone: String,
    zone_id: OnceCell<String>,
}

fn failed(reason: impl Into<String>, details: Option<String>) -> DomainError {
    DomainError::ExecutionFailed {
        reason: reason.into(),
        details,
    }
}

/// Only these types can go through the Cloudflare proxy.
fn proxiable(kind: &str) -> bool {
    matches!(kind, "A" | "AAAA" | "CNAME")
}

fn body(r: &ZoneRecord) -> Value {
    let content = if r.kind == "TXT" {
        format!("\"{}\"", r.content)
    } else {
        r.content.clone()
    };
    let mut b = json!({"type": r.kind, "name": r.name, "content": content, "ttl": r.ttl});
    if proxiable(&r.kind) {
        b["proxied"] = json!(r.proxied);
    }
    if let Some(p) = r.priority {
        b["priority"] = json!(p);
    }
    b
}

impl CloudflareZone {
    pub fn new(api: impl Into<String>, token: SecretValue, zone: impl Into<String>) -> Self {
        Self {
            http: reqwest::Client::new(),
            api: api.into().trim_end_matches('/').to_string(),
            token,
            zone: zone.into(),
            zone_id: OnceCell::new(),
        }
    }

    /// Sends one request and returns the whole answer once Cloudflare says `success`.
    async fn call(
        &self,
        method: reqwest::Method,
        path: &str,
        payload: Option<Value>,
    ) -> Result<Value, DomainError> {
        let what = format!("{method} {path}");
        let mut req = self
            .http
            .request(method, format!("{}{path}", self.api))
            .bearer_auth(self.token.expose().trim_end());
        if let Some(p) = payload {
            req = req.json(&p);
        }
        let resp = req.send().await.map_err(|e| {
            failed(
                format!("Cloudflare: {what} could not be sent"),
                Some(e.without_url().to_string()),
            )
        })?;
        let status = resp.status();
        let answer: Value = resp.json().await.map_err(|e| {
            failed(
                format!("Cloudflare: {what} answered {status}, not JSON"),
                Some(e.to_string()),
            )
        })?;
        if answer["success"].as_bool() == Some(true) {
            return Ok(answer);
        }
        let messages: Vec<String> = answer["errors"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|e| format!("{} {}", e["code"], e["message"].as_str().unwrap_or("")))
            .collect();
        Err(failed(
            format!("Cloudflare: {what} answered {status}"),
            Some(messages.join("; ")),
        ))
    }

    async fn zone_id(&self) -> Result<&String, DomainError> {
        self.zone_id
            .get_or_try_init(|| async {
                let answer = self
                    .call(
                        reqwest::Method::GET,
                        &format!("/zones?name={}", self.zone),
                        None,
                    )
                    .await?;
                answer["result"][0]["id"]
                    .as_str()
                    .map(str::to_string)
                    .ok_or_else(|| DomainError::NotFound {
                        entity: "Cloudflare zone",
                        id: self.zone.clone(),
                    })
            })
            .await
    }

    fn live(&self, r: &Value) -> Option<LiveRecord> {
        let text = |k: &str| r[k].as_str();
        Some(LiveRecord {
            id: text("id")?.to_string(),
            record: ZoneRecord::new(
                &self.zone,
                text("name")?,
                text("type")?,
                text("content")?,
                r["ttl"]
                    .as_u64()
                    .and_then(|t| u32::try_from(t).ok())
                    .unwrap_or(1),
                r["priority"].as_u64().and_then(|p| u16::try_from(p).ok()),
                r["proxied"].as_bool().unwrap_or(false),
            ),
        })
    }
}

#[async_trait]
impl DnsZoneRecordsPort for CloudflareZone {
    async fn list(&self) -> Result<Vec<LiveRecord>, DomainError> {
        let id = self.zone_id().await?;
        let mut out = Vec::new();
        let mut page = 1;
        loop {
            let answer = self
                .call(
                    reqwest::Method::GET,
                    &format!("/zones/{id}/dns_records?per_page=100&page={page}"),
                    None,
                )
                .await?;
            for r in answer["result"].as_array().into_iter().flatten() {
                out.push(self.live(r).ok_or_else(|| {
                    failed(
                        "Cloudflare: a record lacks id, name, type or content",
                        Some(r.to_string()),
                    )
                })?);
            }
            let pages = answer["result_info"]["total_pages"].as_u64().unwrap_or(1);
            if page >= pages {
                return Ok(out);
            }
            page += 1;
        }
    }

    async fn apply(&self, change: &Change) -> Result<(), DomainError> {
        let zone = self.zone_id().await?;
        let records = format!("/zones/{zone}/dns_records");
        match change {
            Change::Create(r) => {
                self.call(reqwest::Method::POST, &records, Some(body(r)))
                    .await
            }
            Change::Update { id, to, .. } => {
                self.call(
                    reqwest::Method::PUT,
                    &format!("{records}/{id}"),
                    Some(body(to)),
                )
                .await
            }
            Change::Delete { id, .. } => {
                self.call(reqwest::Method::DELETE, &format!("{records}/{id}"), None)
                    .await
            }
        }
        .map(drop)
    }
}
