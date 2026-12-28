//! `dns-preview` and `dns-push` (ADR-187): compute the changes, refuse a
//! deletion unless allowed, then apply them in order.
use std::sync::Arc;

use crate::domain::{
    dns_zone::{Change, DesiredZone, plan, plan_dnssec, plan_pages, plan_settings},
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

fn report(changes: &[Change], notes: &[String]) -> String {
    let mut out: String = changes.iter().map(|c| c.line() + "\n").collect();
    out.extend(notes.iter().map(|n| format!("{n}\n")));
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

    /// Every change the file asks for, and why some wait.
    async fn changes(&self, want: &DesiredZone) -> Result<(Vec<Change>, Vec<String>), DomainError> {
        let mut changes = plan(&want.records, &self.records.list().await?);
        let mut notes = Vec::new();
        if !want.settings.is_empty() {
            let keys: Vec<String> = want.settings.keys().cloned().collect();
            changes.extend(plan_settings(
                &want.settings,
                &self.records.settings(&keys).await?,
            ));
        }
        if !want.pages.is_empty() {
            let mut have = std::collections::BTreeMap::new();
            for p in &want.pages {
                if !have.contains_key(&p.project) {
                    have.insert(
                        p.project.clone(),
                        self.records.pages_domains(&p.project).await?,
                    );
                }
            }
            changes.extend(plan_pages(&want.pages, &have));
        }
        if want.dnssec {
            let (change, note) = plan_dnssec(&self.records.dnssec().await?);
            changes.extend(change);
            notes.extend(note);
        }
        Ok((changes, notes))
    }

    pub async fn preview(&self, desired: &DesiredZone) -> Result<DnsRun, DomainError> {
        let (changes, notes) = self.changes(desired).await?;
        let code = if changes.is_empty() { 0 } else { GAP };
        Ok(DnsRun {
            report: report(&changes, &notes),
            code,
            refusal: None,
        })
    }

    pub async fn push(
        &self,
        desired: &DesiredZone,
        allow_delete: bool,
    ) -> Result<DnsRun, DomainError> {
        let (changes, mut notes) = self.changes(desired).await?;
        if !allow_delete && changes.iter().any(Change::is_delete) {
            return Ok(DnsRun {
                report: report(&changes, &notes),
                code: DELETE_REFUSED,
                refusal: Some(
                    "actserve: the push would delete records; rerun with --allow-delete".into(),
                ),
            });
        }
        for (done, change) in changes.iter().enumerate() {
            let note = self.records.apply(change).await.map_err(|e| match e {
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
            notes.extend(note);
        }
        Ok(DnsRun {
            report: report(&changes, &notes),
            code: 0,
            refusal: None,
        })
    }
}
