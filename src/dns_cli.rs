//! `actserve dns-preview FILE` and `actserve dns-push FILE [--allow-delete]`
//! (ADR-187). FILE declares the zone, its provider and the name of the secret
//! holding the token; actserve itself knows no zone. The API is
//! `$ACTSERVE_CLOUDFLARE_API`, secrets come from `$ACTSERVE_ACTESSKEY`.
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use serde::Deserialize;

use crate::adapters::outbound::dns::cloudflare_zone::{CloudflareZone, DEFAULT_API};
use crate::adapters::outbound::system::actesskey_secret_store::ActesskeySecretStore;
use crate::application::dns_zone_service::{DnsRun, DnsZoneService};
use crate::deploy_cli::CliResult;
use crate::domain::{
    dns_zone::{DesiredZone, PagesDomain, ZoneRecord},
    errors::DomainError,
};
use crate::fleet_cli::program;
use crate::ports::outbound::secret_store::SecretStorePort;

const PREVIEW_USAGE: &str = "usage: actserve dns-preview FILE";
const PUSH_USAGE: &str = "usage: actserve dns-push FILE [--allow-delete]";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ZoneFile {
    zone: String,
    provider: String,
    token_secret: String,
    #[serde(default = "auto_ttl")]
    default_ttl: u32,
    records: Vec<RecordLine>,
    /// Only `true` is accepted: turning DNSSEC off starts at the registrar.
    dnssec: Option<bool>,
    /// Provider setting id to value.
    #[serde(default)]
    settings: std::collections::BTreeMap<String, toml::Value>,
    /// Custom domains of the account's Pages projects.
    #[serde(default)]
    pages: Vec<PagesLine>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PagesLine {
    project: String,
    domain: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordLine {
    name: String,
    #[serde(rename = "type")]
    kind: String,
    content: String,
    ttl: Option<u32>,
    priority: Option<u16>,
    #[serde(default)]
    proxied: bool,
}

const fn auto_ttl() -> u32 {
    1
}

/// The file, checked; `Err` is the message for an exit 2.
fn read_zone(path: &str) -> Result<(ZoneFile, DesiredZone), String> {
    let text =
        std::fs::read_to_string(Path::new(path)).map_err(|e| format!("actserve: {path}: {e}"))?;
    let file: ZoneFile = toml::from_str(&text).map_err(|e| format!("actserve: {path}: {e}"))?;
    if file.provider != "cloudflare" {
        return Err(format!(
            "actserve: {path}: unsupported provider {:?} (only \"cloudflare\")",
            file.provider
        ));
    }
    if file.dnssec == Some(false) {
        return Err(format!(
            "actserve: {path}: dnssec = false is not supported: remove the DS at the registrar, then turn DNSSEC off at the provider"
        ));
    }
    let settings = file
        .settings
        .iter()
        .map(|(k, v)| serde_json::to_string(v).map(|json| (k.clone(), json)))
        .collect::<Result<_, _>>()
        .map_err(|e| format!("actserve: {path}: settings: {e}"))?;
    let records = file
        .records
        .iter()
        .map(|r| {
            ZoneRecord::new(
                &file.zone,
                &r.name,
                &r.kind,
                &r.content,
                r.ttl.unwrap_or(file.default_ttl),
                r.priority,
                r.proxied,
            )
        })
        .collect();
    let desired = DesiredZone {
        records,
        settings,
        dnssec: file.dnssec == Some(true),
        pages: file
            .pages
            .iter()
            .map(|p| PagesDomain::new(&file.zone, &p.project, &p.domain))
            .collect(),
    };
    Ok((file, desired))
}

/// `FILE` and whether `--allow-delete` was given (only when the verb takes it).
fn parse(args: &[String], takes_allow: bool) -> Option<(&str, bool)> {
    let flag = |a: &str| takes_allow && a == "--allow-delete";
    let allow = args.iter().any(|a| flag(a));
    let rest: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|a| !flag(a))
        .collect();
    match rest.as_slice() {
        [file] if !file.starts_with('-') => Some((*file, allow)),
        _ => None,
    }
}

fn fail(e: &DomainError) -> ExitCode {
    match e {
        DomainError::ExecutionFailed {
            details: Some(d), ..
        } => eprintln!("actserve: {e}: {d}"),
        _ => eprintln!("actserve: {e}"),
    }
    ExitCode::from(1)
}

async fn run(args: &[String], push: bool) -> CliResult {
    let Some((path, allow_delete)) = parse(args, push) else {
        eprintln!("{}", if push { PUSH_USAGE } else { PREVIEW_USAGE });
        return Ok(ExitCode::from(2));
    };
    let (file, desired) = match read_zone(path) {
        Ok(z) => z,
        Err(message) => {
            eprintln!("{message}");
            return Ok(ExitCode::from(2));
        }
    };
    let secrets = ActesskeySecretStore::new(program("ACTSERVE_ACTESSKEY", "actesskey"));
    let token = match secrets.get(&file.token_secret).await {
        Ok(t) => t,
        Err(e) => return Ok(fail(&e)),
    };
    let zone = CloudflareZone::new(
        program("ACTSERVE_CLOUDFLARE_API", DEFAULT_API),
        token,
        file.zone,
    );
    let service = DnsZoneService::new(Arc::new(zone));
    let run = if push {
        service.push(&desired, allow_delete).await
    } else {
        service.preview(&desired).await
    };
    Ok(finish(run))
}

fn finish(run: Result<DnsRun, DomainError>) -> ExitCode {
    match run {
        Ok(run) => {
            print!("{}", run.report);
            if let Some(why) = run.refusal {
                eprintln!("{why}");
            }
            ExitCode::from(run.code)
        }
        Err(e) => fail(&e),
    }
}

pub async fn run_dns_preview(args: &[String]) -> CliResult {
    run(args, false).await
}

pub async fn run_dns_push(args: &[String]) -> CliResult {
    run(args, true).await
}
