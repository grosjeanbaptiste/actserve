//! A DNS zone declared as data (ADR-187): the records wanted, the records
//! served, and the changes that turn one into the other.
use std::collections::BTreeMap;

/// One record, normalised so that a declared record and the same record read
/// back from a provider compare equal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZoneRecord {
    pub kind: String,
    /// Fully qualified, lowercase, no trailing dot.
    pub name: String,
    pub content: String,
    /// Seconds; 1 is the provider's "automatic".
    pub ttl: u32,
    pub priority: Option<u16>,
    pub proxied: bool,
}

/// A record as the provider serves it, with the provider's id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveRecord {
    pub id: String,
    pub record: ZoneRecord,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Delete {
        id: String,
        record: ZoneRecord,
    },
    Update {
        id: String,
        from: ZoneRecord,
        to: ZoneRecord,
    },
    Create(ZoneRecord),
    /// A provider setting; values are JSON text.
    Setting {
        key: String,
        from: String,
        to: String,
    },
    /// Turn DNSSEC on; `from` is the provider's status now.
    EnableDnssec {
        from: String,
    },
    /// Attach a custom domain to a Pages project of the zone's account.
    AttachPages(PagesDomain),
}

/// A custom domain of a Pages project; its CNAME stays in the records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PagesDomain {
    pub project: String,
    /// Fully qualified, lowercase, no trailing dot.
    pub domain: String,
}

impl PagesDomain {
    /// `domain` is `@`, a label relative to `zone`, or a full name.
    pub fn new(zone: &str, project: &str, domain: &str) -> Self {
        Self {
            project: project.trim().to_string(),
            domain: qualify(zone, domain),
        }
    }
}

/// The domains of `want` that their project does not hold in `have`, in file order.
pub fn plan_pages(want: &[PagesDomain], have: &BTreeMap<String, Vec<String>>) -> Vec<Change> {
    want.iter()
        .filter(|p| {
            !have.get(&p.project).is_some_and(|domains| {
                domains
                    .iter()
                    .any(|d| d.trim_end_matches('.').eq_ignore_ascii_case(&p.domain))
            })
        })
        .cloned()
        .map(Change::AttachPages)
        .collect()
}

/// What the provider says of the zone and of its DNSSEC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DnssecState {
    /// `active` once the registrar points at the provider.
    pub zone_status: String,
    /// `active`, `pending` (on, DS not seen yet), `disabled`, `pending-disabled`.
    pub dnssec: String,
}

/// The settings to change: those of `want` whose value differs in `have`
/// (JSON text on both sides), in key order.
pub fn plan_settings(
    want: &BTreeMap<String, String>,
    have: &BTreeMap<String, String>,
) -> Vec<Change> {
    let json = |t: &str| serde_json::from_str::<serde_json::Value>(t).ok();
    want.iter()
        .filter_map(|(key, to)| {
            let from = have.get(key).cloned().unwrap_or_else(|| "null".into());
            (json(&from) != json(to)).then(|| Change::Setting {
                key: key.clone(),
                from,
                to: to.clone(),
            })
        })
        .collect()
}

/// The zone as the file wants it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DesiredZone {
    pub records: Vec<ZoneRecord>,
    /// Provider setting id to JSON text.
    pub settings: BTreeMap<String, String>,
    /// DNSSEC wanted on; off is never asked of the provider.
    pub dnssec: bool,
    pub pages: Vec<PagesDomain>,
}

/// A JSON string shows bare, any other value as JSON.
fn show(json_text: &str) -> String {
    match serde_json::from_str::<serde_json::Value>(json_text) {
        Ok(serde_json::Value::String(s)) => s,
        _ => json_text.to_string(),
    }
}

/// DNSSEC wanted on: the change to make, or why it waits.
pub fn plan_dnssec(state: &DnssecState) -> (Option<Change>, Option<String>) {
    if matches!(state.dnssec.as_str(), "active" | "pending") {
        (None, None)
    } else if state.zone_status != "active" {
        (
            None,
            Some(format!(
                "DNSSEC waits until the zone is active (now {})",
                state.zone_status
            )),
        )
    } else {
        (
            Some(Change::EnableDnssec {
                from: state.dnssec.clone(),
            }),
            None,
        )
    }
}

impl ZoneRecord {
    /// `name` is `@` for the apex, a label relative to `zone`, or a full name.
    pub fn new(
        zone: &str,
        name: &str,
        kind: &str,
        content: &str,
        ttl: u32,
        priority: Option<u16>,
        proxied: bool,
    ) -> Self {
        let kind = kind.trim().to_ascii_uppercase();
        Self {
            name: qualify(zone, name),
            content: normalise_content(&kind, content),
            kind,
            ttl: if proxied { 1 } else { ttl },
            priority,
            proxied,
        }
    }

    fn describe(&self) -> String {
        let priority = self.priority.map(|p| format!("{p} ")).unwrap_or_default();
        let proxied = if self.proxied { " proxied" } else { "" };
        format!(
            "{} {} {priority}{} ttl={}{proxied}",
            self.kind, self.name, self.content, self.ttl
        )
    }

    fn same_value(&self, other: &Self) -> bool {
        self.kind == other.kind && self.name == other.name && self.content == other.content
    }

    fn same_slot(&self, other: &Self) -> bool {
        self.kind == other.kind && self.name == other.name
    }
}

fn qualify(zone: &str, name: &str) -> String {
    let zone = zone.trim().trim_end_matches('.').to_ascii_lowercase();
    let name = name.trim().trim_end_matches('.').to_ascii_lowercase();
    if name == "@" || name.is_empty() || name == zone {
        zone
    } else if name.ends_with(&format!(".{zone}")) {
        name
    } else {
        format!("{name}.{zone}")
    }
}

fn normalise_content(kind: &str, content: &str) -> String {
    let content = content.trim();
    match kind {
        "TXT" => content
            .strip_prefix('"')
            .and_then(|c| c.strip_suffix('"'))
            .unwrap_or(content)
            .to_string(),
        "CNAME" | "MX" | "NS" | "PTR" => content.trim_end_matches('.').to_ascii_lowercase(),
        _ => content.to_string(),
    }
}

impl Change {
    pub fn is_delete(&self) -> bool {
        matches!(self, Self::Delete { .. })
    }

    /// One line for a report: `+ CREATE …`, `~ UPDATE … -> …`, `- DELETE …`.
    pub fn line(&self) -> String {
        match self {
            Self::Create(r) => format!("+ CREATE {}", r.describe()),
            Self::Update { from, to, .. } => {
                format!("~ UPDATE {} -> {}", from.describe(), to.describe())
            }
            Self::Delete { record, .. } => format!("- DELETE {}", record.describe()),
            Self::Setting { key, from, to } => {
                format!("~ SETTING {key} {} -> {}", show(from), show(to))
            }
            Self::EnableDnssec { from } => format!("+ DNSSEC enable (now {from})"),
            Self::AttachPages(p) => format!("+ PAGES {} -> {}", p.domain, p.project),
        }
    }
}

/// The changes that make `live` equal to `desired`: deletions first, then
/// updates, then creations, each in file or provider order.
pub fn plan(desired: &[ZoneRecord], live: &[LiveRecord]) -> Vec<Change> {
    let mut used = vec![false; live.len()];
    let mut updates = Vec::new();
    let mut unmatched = Vec::new();
    for want in desired {
        let found = live
            .iter()
            .enumerate()
            .position(|(i, l)| !used[i] && l.record.same_value(want));
        match found {
            Some(i) => {
                used[i] = true;
                if live[i].record != *want {
                    updates.push(update(&live[i], want));
                }
            }
            None => unmatched.push(want),
        }
    }
    // One wanted and one served record left under the same name and type: the
    // content changed, so update it rather than delete and create.
    let mut creates = Vec::new();
    for want in &unmatched {
        let wanted_here = unmatched.iter().filter(|w| w.same_slot(want)).count();
        let served_here: Vec<usize> = (0..live.len())
            .filter(|&i| !used[i] && live[i].record.same_slot(want))
            .collect();
        match served_here.as_slice() {
            [i] if wanted_here == 1 => {
                used[*i] = true;
                updates.push(update(&live[*i], want));
            }
            _ => creates.push(Change::Create((*want).clone())),
        }
    }
    let deletes = live
        .iter()
        .zip(&used)
        .filter(|(_, used)| !**used)
        .map(|(l, _)| Change::Delete {
            id: l.id.clone(),
            record: l.record.clone(),
        });
    deletes.chain(updates).chain(creates).collect()
}

fn update(live: &LiveRecord, want: &ZoneRecord) -> Change {
    Change::Update {
        id: live.id.clone(),
        from: live.record.clone(),
        to: want.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const Z: &str = "example.org";

    fn rec(name: &str, kind: &str, content: &str) -> ZoneRecord {
        ZoneRecord::new(Z, name, kind, content, 1, None, false)
    }
    fn live(id: &str, r: ZoneRecord) -> LiveRecord {
        LiveRecord {
            id: id.into(),
            record: r,
        }
    }

    #[test]
    fn names_are_qualified_lowercased_and_lose_their_trailing_dot() {
        assert_eq!(rec("@", "A", "192.0.2.1").name, "example.org");
        assert_eq!(rec("Api", "A", "192.0.2.1").name, "api.example.org");
        assert_eq!(
            rec("api.example.org.", "A", "192.0.2.1").name,
            "api.example.org"
        );
        assert_eq!(
            rec("grpc.api", "A", "192.0.2.1").name,
            "grpc.api.example.org"
        );
    }

    #[test]
    fn host_contents_lose_their_trailing_dot_and_case() {
        assert_eq!(
            rec("www", "CNAME", "Host.Vercel.COM.").content,
            "host.vercel.com"
        );
        let mx = ZoneRecord::new(Z, "@", "MX", "mx1.one.com.", 3600, Some(10), false);
        assert_eq!(mx.content, "mx1.one.com");
        assert_eq!(rec("@", "A", "192.0.2.1").content, "192.0.2.1");
    }

    #[test]
    fn a_txt_content_compares_equal_with_or_without_its_quotes_and_keeps_its_case() {
        let plain = rec("@", "TXT", "v=spf1 Include:x ~all");
        let quoted = rec("@", "TXT", "\"v=spf1 Include:x ~all\"");
        assert_eq!(plain, quoted);
        assert_eq!(plain.content, "v=spf1 Include:x ~all");
    }

    #[test]
    fn a_proxied_record_always_has_the_automatic_ttl() {
        let r = ZoneRecord::new(Z, "api", "A", "192.0.2.1", 300, None, true);
        assert_eq!(r.ttl, 1);
    }

    #[test]
    fn a_zone_in_step_needs_no_change() {
        let want = vec![rec("api", "A", "192.0.2.1"), rec("@", "TXT", "v=spf1 ~all")];
        let have = vec![
            live("2", rec("@", "TXT", "\"v=spf1 ~all\"")),
            live("1", rec("api", "A", "192.0.2.1")),
        ];
        assert_eq!(plan(&want, &have), vec![]);
    }

    #[test]
    fn several_values_under_one_name_are_matched_by_content() {
        let mx = |c: &str| ZoneRecord::new(Z, "@", "MX", c, 3600, Some(10), false);
        let want = vec![mx("mx1.one.com"), mx("mx2.one.com"), mx("mx3.one.com")];
        let have = vec![live("b", mx("mx2.one.com")), live("a", mx("mx1.one.com"))];
        assert_eq!(plan(&want, &have), vec![Change::Create(mx("mx3.one.com"))]);
    }

    #[test]
    fn a_changed_ttl_priority_or_proxy_is_an_update() {
        let old = rec("api", "A", "192.0.2.1");
        let new = ZoneRecord::new(Z, "api", "A", "192.0.2.1", 300, None, false);
        let changes = plan(std::slice::from_ref(&new), &[live("1", old.clone())]);
        assert_eq!(
            changes,
            vec![Change::Update {
                id: "1".into(),
                from: old.clone(),
                to: new
            }]
        );
        let proxied = ZoneRecord::new(Z, "api", "A", "192.0.2.1", 1, None, true);
        assert!(matches!(
            &plan(&[proxied], &[live("1", old)])[..],
            [Change::Update { .. }]
        ));
    }

    #[test]
    fn one_record_whose_content_changed_is_an_update_not_a_deletion() {
        let old = rec("api", "A", "192.0.2.1");
        let new = rec("api", "A", "192.0.2.2");
        assert_eq!(
            plan(std::slice::from_ref(&new), &[live("1", old.clone())]),
            vec![Change::Update {
                id: "1".into(),
                from: old,
                to: new
            }]
        );
    }

    #[test]
    fn records_left_over_on_either_side_are_deleted_first_then_created() {
        let want = vec![rec("api", "A", "192.0.2.2"), rec("api", "A", "192.0.2.3")];
        let gone = rec("api", "A", "192.0.2.1");
        let extra = rec("old", "CNAME", "x.example.net");
        let have = vec![live("1", gone.clone()), live("9", extra.clone())];
        assert_eq!(
            plan(&want, &have),
            vec![
                Change::Delete {
                    id: "1".into(),
                    record: gone
                },
                Change::Delete {
                    id: "9".into(),
                    record: extra
                },
                Change::Create(want[0].clone()),
                Change::Create(want[1].clone()),
            ]
        );
    }

    fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect()
    }

    #[test]
    fn only_settings_that_differ_or_are_unknown_are_changed() {
        let want = map(&[
            ("ssl", "\"strict\""),
            ("min_tls_version", "\"1.2\""),
            ("ipv6", "\"on\""),
        ]);
        let have = map(&[("ssl", "\"full\""), ("min_tls_version", "\"1.2\"")]);
        assert_eq!(
            plan_settings(&want, &have),
            vec![
                Change::Setting {
                    key: "ipv6".into(),
                    from: "null".into(),
                    to: "\"on\"".into()
                },
                Change::Setting {
                    key: "ssl".into(),
                    from: "\"full\"".into(),
                    to: "\"strict\"".into()
                },
            ]
        );
    }

    #[test]
    fn setting_lines_show_plain_strings_bare_and_other_values_as_json() {
        let ssl = Change::Setting {
            key: "ssl".into(),
            from: "\"full\"".into(),
            to: "\"strict\"".into(),
        };
        assert_eq!(ssl.line(), "~ SETTING ssl full -> strict");
        let ttl = Change::Setting {
            key: "browser_cache_ttl".into(),
            from: "null".into(),
            to: "14400".into(),
        };
        assert_eq!(ttl.line(), "~ SETTING browser_cache_ttl null -> 14400");
        assert!(!ssl.is_delete());
    }

    fn state(zone: &str, dnssec: &str) -> DnssecState {
        DnssecState {
            zone_status: zone.into(),
            dnssec: dnssec.into(),
        }
    }

    #[test]
    fn dnssec_is_enabled_only_on_an_active_zone_where_it_is_off() {
        assert_eq!(
            plan_dnssec(&state("active", "disabled")),
            (
                Some(Change::EnableDnssec {
                    from: "disabled".into()
                }),
                None
            )
        );
        assert_eq!(
            plan_dnssec(&state("active", "pending-disabled")).0,
            Some(Change::EnableDnssec {
                from: "pending-disabled".into()
            })
        );
        assert_eq!(plan_dnssec(&state("active", "active")), (None, None));
        assert_eq!(plan_dnssec(&state("active", "pending")), (None, None));
        assert_eq!(
            plan_dnssec(&state("pending", "disabled")),
            (
                None,
                Some("DNSSEC waits until the zone is active (now pending)".into())
            )
        );
        assert_eq!(
            Change::EnableDnssec {
                from: "disabled".into()
            }
            .line(),
            "+ DNSSEC enable (now disabled)"
        );
    }

    fn page(project: &str, domain: &str) -> PagesDomain {
        PagesDomain::new(Z, project, domain)
    }

    #[test]
    fn a_pages_domain_is_qualified_like_a_record_name() {
        assert_eq!(page("site", "www").domain, "www.example.org");
        assert_eq!(page("site", "@").domain, "example.org");
        assert_eq!(page("site", "Docs.Example.Org.").domain, "docs.example.org");
    }

    #[test]
    fn only_pages_domains_not_attached_to_their_project_are_attached() {
        let want = vec![page("site", "www"), page("site", "@"), page("docs", "docs")];
        let have: BTreeMap<String, Vec<String>> = [
            (
                "site".to_string(),
                vec!["example.org".to_string(), "other.example.net".to_string()],
            ),
            ("docs".to_string(), vec![]),
        ]
        .into_iter()
        .collect();
        assert_eq!(
            plan_pages(&want, &have),
            vec![
                Change::AttachPages(page("site", "www")),
                Change::AttachPages(page("docs", "docs")),
            ]
        );
        assert_eq!(
            Change::AttachPages(page("site", "www")).line(),
            "+ PAGES www.example.org -> site"
        );
        assert!(!Change::AttachPages(page("site", "www")).is_delete());
    }

    #[test]
    fn report_lines_name_the_action_and_the_record() {
        let a = rec("api", "A", "192.0.2.1");
        let mx = ZoneRecord::new(Z, "@", "MX", "mx1.one.com", 3600, Some(10), false);
        assert_eq!(
            Change::Create(a.clone()).line(),
            "+ CREATE A api.example.org 192.0.2.1 ttl=1"
        );
        assert_eq!(
            Change::Delete {
                id: "1".into(),
                record: mx
            }
            .line(),
            "- DELETE MX example.org 10 mx1.one.com ttl=3600"
        );
        let p = ZoneRecord::new(Z, "api", "A", "192.0.2.1", 1, None, true);
        assert_eq!(
            Change::Update {
                id: "1".into(),
                from: a,
                to: p
            }
            .line(),
            "~ UPDATE A api.example.org 192.0.2.1 ttl=1 -> A api.example.org 192.0.2.1 ttl=1 proxied"
        );
        assert!(
            Change::Delete {
                id: "1".into(),
                record: rec("a", "A", "192.0.2.1")
            }
            .is_delete()
        );
        assert!(!Change::Create(rec("a", "A", "192.0.2.1")).is_delete());
    }
}
