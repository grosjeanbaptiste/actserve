use std::collections::BTreeMap;

use async_trait::async_trait;

use crate::domain::{
    dns_zone::{Change, DnssecState, LiveRecord},
    errors::DomainError,
};

/// One zone at its provider (ADR-187): records, settings, DNSSEC. An adapter
/// is bound to one zone.
#[async_trait]
pub trait DnsZoneRecordsPort: Send + Sync {
    /// Every record the provider serves for the zone.
    async fn list(&self) -> Result<Vec<LiveRecord>, DomainError>;
    /// The value of each named setting, as JSON text.
    async fn settings(&self, keys: &[String]) -> Result<BTreeMap<String, String>, DomainError>;
    async fn dnssec(&self) -> Result<DnssecState, DomainError>;
    /// The custom domains of a Pages project of the zone's account.
    async fn pages_domains(&self, project: &str) -> Result<Vec<String>, DomainError>;
    /// Applies one change; returns what the operator must do next, if anything.
    async fn apply(&self, change: &Change) -> Result<Option<String>, DomainError>;
}
