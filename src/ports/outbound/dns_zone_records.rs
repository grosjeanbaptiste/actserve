use async_trait::async_trait;

use crate::domain::{
    dns_zone::{Change, LiveRecord},
    errors::DomainError,
};

/// The records of one zone at its provider (ADR-187). An adapter is bound to one zone.
#[async_trait]
pub trait DnsZoneRecordsPort: Send + Sync {
    /// Every record the provider serves for the zone.
    async fn list(&self) -> Result<Vec<LiveRecord>, DomainError>;
    /// Applies one change.
    async fn apply(&self, change: &Change) -> Result<(), DomainError>;
}
