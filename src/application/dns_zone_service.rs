//! `dns-preview` and `dns-push` (ADR-187): compute the changes, refuse a
//! deletion unless allowed, then apply them in order.
use std::sync::Arc;

use crate::domain::{
    dns_zone::{Change, ZoneRecord, plan},
    errors::DomainError,
};
use crate::ports::outbound::dns_zone_records::DnsZoneRecordsPort;

/// Exit code of a preview that found a gap between the file and the zone.
pub const GAP: u8 = 3;
/// Exit code of a push refused because it would delete a record.
pub const DELETE_REFUSED: u8 = 4;

/// What a run did: the report to print, the exit code, and why it stopped, if it did.
#[derive(Debug, PartialEq, Eq)]
pub struct DnsRun {
    pub report: String,
    pub code: u8,
    pub refusal: Option<String>,
}

fn report(changes: &[Change]) -> String {
    let mut out: String = changes.iter().map(|c| c.line() + "\n").collect();
    out.push_str(&format!("{} corrections\n", changes.len()));
    out
}

pub struct DnsZoneService {
    records: Arc<dyn DnsZoneRecordsPort>,
}

impl DnsZoneService {
    pub fn new(records: Arc<dyn DnsZoneRecordsPort>) -> Self {
        Self { records }
    }

    pub async fn preview(&self, desired: &[ZoneRecord]) -> Result<DnsRun, DomainError> {
        let changes = plan(desired, &self.records.list().await?);
        let code = if changes.is_empty() { 0 } else { GAP };
        Ok(DnsRun {
            report: report(&changes),
            code,
            refusal: None,
        })
    }

    pub async fn push(
        &self,
        desired: &[ZoneRecord],
        allow_delete: bool,
    ) -> Result<DnsRun, DomainError> {
        let changes = plan(desired, &self.records.list().await?);
        if !allow_delete && changes.iter().any(Change::is_delete) {
            return Ok(DnsRun {
                report: report(&changes),
                code: DELETE_REFUSED,
                refusal: Some(
                    "actserve: the push would delete records; rerun with --allow-delete".into(),
                ),
            });
        }
        for (done, change) in changes.iter().enumerate() {
            self.records.apply(change).await.map_err(|e| match e {
                DomainError::ExecutionFailed { reason, details } => DomainError::ExecutionFailed {
                    reason: format!(
                        "change {} of {} ({}), {done} applied before it: {reason}",
                        done + 1,
                        changes.len(),
                        change.line()
                    ),
                    details,
                },
                other => other,
            })?;
        }
        Ok(DnsRun {
            report: report(&changes),
            code: 0,
            refusal: None,
        })
    }
}
