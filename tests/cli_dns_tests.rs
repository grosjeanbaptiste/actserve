//! `actserve dns-preview FILE` / `dns-push FILE` (ADR-187) through the real
//! binary, against a fake Cloudflare API; actesskey is a script. Nothing here
//! belongs to one project: the zone is example.org.
use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{Value, json};

/// What the fake provider holds and saw.
#[derive(Default)]
struct Cf {
    records: BTreeMap<String, Value>,
    next: u32,
    /// `METHOD path` of every request.
    seen: Vec<String>,
    auth: Vec<String>,
    fail_writes: bool,
    /// `active` or `pending`.
    zone_status: String,
    dnssec: String,
    settings: BTreeMap<String, Value>,
    /// Bodies of the PATCH requests, by path.
    patches: Vec<(String, Value)>,
    /// Pages project to its custom domains; a project absent here does not exist.
    pages: BTreeMap<String, Vec<String>>,
    /// Bodies of the POST requests to Pages, by path.
    pages_posts: Vec<(String, Value)>,
}
type Shared = Arc<Mutex<Cf>>;

const TOKEN: &str = "Bearer value-of-zone-token";
const ZONE_ID: &str = "z1";
const ACCOUNT_ID: &str = "a1";

fn ok(result: Value) -> (StatusCode, Json<Value>) {
    (
        StatusCode::OK,
        Json(json!({"success": true, "errors": [], "result": result})),
    )
}
fn fail(code: StatusCode, message: &str) -> (StatusCode, Json<Value>) {
    (
        code,
        Json(
            json!({"success": false, "errors": [{"code": 9109, "message": message}], "result": null}),
        ),
    )
}

/// Records the request and checks the token; `Err` is the answer to send.
fn enter(
    cf: &Shared,
    method: &Method,
    uri: &Uri,
    headers: &HeaderMap,
) -> Result<(), (StatusCode, Json<Value>)> {
    let mut cf = cf.lock().unwrap();
    cf.seen.push(format!("{method} {}", uri.path()));
    let auth = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    cf.auth.push(auth.clone());
    if auth != TOKEN {
        return Err(fail(StatusCode::UNAUTHORIZED, "Invalid access token"));
    }
    if cf.fail_writes && method != Method::GET {
        return Err(fail(StatusCode::FORBIDDEN, "Authentication error"));
    }
    Ok(())
}

async fn zones(
    State(cf): State<Shared>,
    m: Method,
    u: Uri,
    h: HeaderMap,
    Query(q): Query<BTreeMap<String, String>>,
) -> (StatusCode, Json<Value>) {
    if let Err(e) = enter(&cf, &m, &u, &h) {
        return e;
    }
    match q.get("name").map(String::as_str) {
        Some("example.org") => {
            let status = cf.lock().unwrap().zone_status.clone();
            ok(
                json!([{"id": ZONE_ID, "name": "example.org", "status": status, "account": {"id": ACCOUNT_ID}}]),
            )
        }
        _ => ok(json!([])),
    }
}

async fn dnssec_get(
    State(cf): State<Shared>,
    m: Method,
    u: Uri,
    h: HeaderMap,
) -> (StatusCode, Json<Value>) {
    if let Err(e) = enter(&cf, &m, &u, &h) {
        return e;
    }
    let status = cf.lock().unwrap().dnssec.clone();
    ok(json!({"status": status}))
}

async fn dnssec_patch(
    State(cf): State<Shared>,
    m: Method,
    u: Uri,
    h: HeaderMap,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    if let Err(e) = enter(&cf, &m, &u, &h) {
        return e;
    }
    let mut cf = cf.lock().unwrap();
    cf.patches.push((u.path().to_string(), body));
    cf.dnssec = "pending".into();
    ok(json!({"status": "pending", "ds": "example.org. 3600 IN DS 2371 13 2 ABCDEF"}))
}

async fn setting_get(
    State(cf): State<Shared>,
    m: Method,
    u: Uri,
    h: HeaderMap,
    Path((_, key)): Path<(String, String)>,
) -> (StatusCode, Json<Value>) {
    if let Err(e) = enter(&cf, &m, &u, &h) {
        return e;
    }
    let value = cf
        .lock()
        .unwrap()
        .settings
        .get(&key)
        .cloned()
        .unwrap_or(json!("off"));
    ok(json!({"id": key, "value": value}))
}

async fn setting_patch(
    State(cf): State<Shared>,
    m: Method,
    u: Uri,
    h: HeaderMap,
    Path((_, key)): Path<(String, String)>,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    if let Err(e) = enter(&cf, &m, &u, &h) {
        return e;
    }
    let mut cf = cf.lock().unwrap();
    cf.patches.push((u.path().to_string(), body.clone()));
    cf.settings.insert(key.clone(), body["value"].clone());
    ok(json!({"id": key, "value": body["value"]}))
}

async fn pages_get(
    State(cf): State<Shared>,
    m: Method,
    u: Uri,
    h: HeaderMap,
    Path((_, project)): Path<(String, String)>,
) -> (StatusCode, Json<Value>) {
    if let Err(e) = enter(&cf, &m, &u, &h) {
        return e;
    }
    match cf.lock().unwrap().pages.get(&project) {
        Some(domains) => ok(Value::Array(
            domains
                .iter()
                .map(|d| json!({"name": d, "status": "active"}))
                .collect(),
        )),
        None => fail(StatusCode::NOT_FOUND, "Project not found"),
    }
}

async fn pages_post(
    State(cf): State<Shared>,
    m: Method,
    u: Uri,
    h: HeaderMap,
    Path((_, project)): Path<(String, String)>,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    if let Err(e) = enter(&cf, &m, &u, &h) {
        return e;
    }
    let mut cf = cf.lock().unwrap();
    cf.pages_posts.push((u.path().to_string(), body.clone()));
    let name = body["name"].as_str().unwrap_or("").to_string();
    match cf.pages.get_mut(&project) {
        Some(domains) => {
            domains.push(name.clone());
            ok(json!({"name": name, "status": "initializing"}))
        }
        None => fail(StatusCode::NOT_FOUND, "Project not found"),
    }
}

/// Lists two records a page, so that a zone of more than two needs paging.
async fn list(
    State(cf): State<Shared>,
    m: Method,
    u: Uri,
    h: HeaderMap,
    Query(q): Query<BTreeMap<String, String>>,
) -> (StatusCode, Json<Value>) {
    if let Err(e) = enter(&cf, &m, &u, &h) {
        return e;
    }
    let cf = cf.lock().unwrap();
    let page: usize = q.get("page").and_then(|p| p.parse().ok()).unwrap_or(1);
    let all: Vec<Value> = cf.records.values().cloned().collect();
    let total_pages = all.len().div_ceil(2).max(1);
    let slice: Vec<Value> = all.into_iter().skip((page - 1) * 2).take(2).collect();
    let mut body = json!({"success": true, "errors": [], "result": slice});
    body["result_info"] = json!({"page": page, "per_page": 2, "total_pages": total_pages});
    (StatusCode::OK, Json(body))
}

fn stored(id: &str, body: &Value) -> Value {
    let mut r = body.clone();
    r["id"] = json!(id);
    if r.get("proxied").is_none() {
        r["proxied"] = json!(false);
    }
    // Cloudflare answers TXT contents within quotes.
    if r["type"] == "TXT" {
        let c = r["content"].as_str().unwrap().trim_matches('"').to_string();
        r["content"] = json!(format!("\"{c}\""));
    }
    r
}

async fn create(
    State(cf): State<Shared>,
    m: Method,
    u: Uri,
    h: HeaderMap,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    if let Err(e) = enter(&cf, &m, &u, &h) {
        return e;
    }
    let mut cf = cf.lock().unwrap();
    cf.next += 1;
    let id = format!("new{}", cf.next);
    let r = stored(&id, &body);
    cf.records.insert(id, r.clone());
    ok(r)
}

async fn update(
    State(cf): State<Shared>,
    m: Method,
    u: Uri,
    h: HeaderMap,
    Path((_, id)): Path<(String, String)>,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    if let Err(e) = enter(&cf, &m, &u, &h) {
        return e;
    }
    let r = stored(&id, &body);
    cf.lock().unwrap().records.insert(id, r.clone());
    ok(r)
}

async fn delete(
    State(cf): State<Shared>,
    m: Method,
    u: Uri,
    h: HeaderMap,
    Path((_, id)): Path<(String, String)>,
) -> (StatusCode, Json<Value>) {
    if let Err(e) = enter(&cf, &m, &u, &h) {
        return e;
    }
    cf.lock().unwrap().records.remove(&id);
    ok(json!({"id": id}))
}

/// Starts the fake API on its own thread; returns its base URL.
fn serve(cf: Shared) -> String {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async move {
            let app = Router::new()
                .route("/zones", get(zones))
                .route("/zones/{zone}/dnssec", get(dnssec_get).patch(dnssec_patch))
                .route(
                    "/zones/{zone}/settings/{key}",
                    get(setting_get).patch(setting_patch),
                )
                .route("/zones/{zone}/dns_records", get(list).post(create))
                .route(
                    "/accounts/{account}/pages/projects/{project}/domains",
                    get(pages_get).post(pages_post),
                )
                .route(
                    "/zones/{zone}/dns_records/{id}",
                    axum::routing::put(update).delete(delete),
                )
                .with_state(cf);
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            tx.send(listener.local_addr().unwrap()).unwrap();
            axum::serve(listener, app).await.unwrap();
        });
    });
    format!("http://{}", rx.recv().unwrap())
}

fn record(kind: &str, name: &str, content: &str, ttl: u32) -> Value {
    json!({"type": kind, "name": name, "content": content, "ttl": ttl, "proxied": false})
}

/// The served zone that `ZONE_FILE` describes, as Cloudflare lists it.
fn in_step() -> Vec<Value> {
    let mut mx = record("MX", "example.org", "mx1.mail.example.net", 3600);
    mx["priority"] = json!(10);
    vec![
        record("A", "example.org", "192.0.2.1", 1),
        record("A", "api.example.org", "192.0.2.2", 1),
        record("CNAME", "www.example.org", "host.example.net", 1),
        record("TXT", "example.org", "\"v=spf1 ~all\"", 3600),
        mx,
    ]
}

const ZONE_FILE: &str = r#"zone = "example.org"
provider = "cloudflare"
token_secret = "zone-token"
default_ttl = 1

records = [
  { name = "@", type = "A", content = "192.0.2.1" },
  { name = "api", type = "A", content = "192.0.2.2" },
  { name = "www", type = "CNAME", content = "host.example.net." },
  { name = "@", type = "TXT", content = "v=spf1 ~all", ttl = 3600 },
  { name = "@", type = "MX", content = "mx1.mail.example.net", priority = 10, ttl = 3600 },
]
"#;

struct Env {
    dir: PathBuf,
    cf: Shared,
    api: String,
}

impl Env {
    fn new(name: &str, served: Vec<Value>) -> Self {
        let dir = std::env::temp_dir().join(format!("actserve-dns-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("zone.toml"), ZONE_FILE).unwrap();
        let key = dir.join("actesskey");
        std::fs::write(
            &key,
            "#!/bin/sh\n[ \"$1\" = get ] && printf 'value-of-%s\\n' \"$2\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut cf = Cf {
            zone_status: "active".into(),
            dnssec: "disabled".into(),
            ..Cf::default()
        };
        for (i, r) in served.into_iter().enumerate() {
            let id = format!("r{i}");
            cf.records.insert(id.clone(), stored(&id, &r));
        }
        let cf = Arc::new(Mutex::new(cf));
        let api = serve(cf.clone());
        Self { dir, cf, api }
    }
    fn file(&self) -> String {
        self.dir.join("zone.toml").display().to_string()
    }
    fn write_file(&self, text: &str) {
        std::fs::write(self.dir.join("zone.toml"), text).unwrap();
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_actserve"))
            .args(args)
            .env("ACTSERVE_CLOUDFLARE_API", &self.api)
            .env("ACTSERVE_ACTESSKEY", self.dir.join("actesskey"))
            .output()
            .unwrap()
    }
    fn preview(&self) -> Output {
        self.run(&["dns-preview", &self.file()])
    }
    fn push(&self, more: &[&str]) -> Output {
        let file = self.file();
        let mut args = vec!["dns-push", file.as_str()];
        args.extend_from_slice(more);
        self.run(&args)
    }
    fn writes(&self) -> Vec<String> {
        self.cf
            .lock()
            .unwrap()
            .seen
            .iter()
            .filter(|s| !s.starts_with("GET "))
            .cloned()
            .collect()
    }
    fn requests(&self) -> usize {
        self.cf.lock().unwrap().seen.len()
    }
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

#[test]
fn preview_of_a_zone_in_step_exits_0_and_reads_every_page() {
    let env = Env::new("clean", in_step());
    let out = env.preview();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}{}",
        text(&out.stdout),
        text(&out.stderr)
    );
    assert!(
        text(&out.stdout).contains("0 corrections"),
        "{}",
        text(&out.stdout)
    );
    let seen = env.cf.lock().unwrap().seen.clone();
    assert_eq!(
        seen.iter().filter(|s| s.ends_with("/dns_records")).count(),
        3,
        "{seen:?}"
    );
    assert!(env.writes().is_empty());
}

#[test]
fn preview_with_a_gap_prints_it_exits_3_and_writes_nothing() {
    let env = Env::new("gap", in_step()[1..].to_vec());
    let out = env.preview();
    assert_eq!(out.status.code(), Some(3), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(
        stdout.contains("+ CREATE A example.org 192.0.2.1 ttl=1"),
        "{stdout}"
    );
    assert!(stdout.contains("1 corrections"), "{stdout}");
    assert!(env.writes().is_empty(), "{:?}", env.writes());
}

#[test]
fn the_token_is_read_under_the_name_the_file_gives_and_sent_only_as_a_bearer_header() {
    let env = Env::new("token", in_step());
    env.preview();
    let auth = env.cf.lock().unwrap().auth.clone();
    assert!(!auth.is_empty());
    assert!(auth.iter().all(|a| a == TOKEN), "{auth:?}");
}

#[test]
fn push_applies_the_gap_and_a_second_preview_finds_none() {
    let mut served = in_step();
    served.remove(0);
    served[0]["ttl"] = json!(300);
    let env = Env::new("push", served);
    let out = env.push(&[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(
        stdout.contains(
            "~ UPDATE A api.example.org 192.0.2.2 ttl=300 -> A api.example.org 192.0.2.2 ttl=1"
        ),
        "{stdout}"
    );
    assert!(
        stdout.contains("+ CREATE A example.org 192.0.2.1 ttl=1"),
        "{stdout}"
    );
    assert_eq!(env.writes().len(), 2, "{:?}", env.writes());
    assert_eq!(env.preview().status.code(), Some(0));
}

#[test]
fn push_of_a_zone_in_step_writes_nothing() {
    let env = Env::new("noop", in_step());
    let out = env.push(&[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(env.writes().is_empty(), "{:?}", env.writes());
}

#[test]
fn a_changed_content_under_one_name_is_updated_without_allow_delete() {
    let mut served = in_step();
    served[1]["content"] = json!("192.0.2.9");
    let env = Env::new("content", served);
    let out = env.push(&[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(
        env.writes(),
        vec!["PUT /zones/z1/dns_records/r1".to_string()]
    );
}

#[test]
fn push_refuses_a_deletion_with_4_and_writes_nothing() {
    let mut served = in_step();
    served.push(record("A", "old.example.org", "192.0.2.7", 1));
    let env = Env::new("delete", served);
    let out = env.push(&[]);
    assert_eq!(out.status.code(), Some(4));
    assert!(
        text(&out.stdout).contains("- DELETE A old.example.org 192.0.2.7 ttl=1"),
        "{}",
        text(&out.stdout)
    );
    assert!(
        text(&out.stderr).contains("--allow-delete"),
        "{}",
        text(&out.stderr)
    );
    assert!(env.writes().is_empty(), "{:?}", env.writes());
}

#[test]
fn push_with_allow_delete_deletes() {
    let mut served = in_step();
    served.push(record("A", "old.example.org", "192.0.2.7", 1));
    let env = Env::new("allow", served);
    let out = env.push(&["--allow-delete"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(
        env.writes(),
        vec!["DELETE /zones/z1/dns_records/r5".to_string()]
    );
}

#[test]
fn a_provider_refusal_exits_1_with_its_message() {
    let env = Env::new("refused", in_step()[1..].to_vec());
    env.cf.lock().unwrap().fail_writes = true;
    let out = env.push(&[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("Authentication error"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn a_zone_the_provider_does_not_hold_exits_1() {
    let env = Env::new("nozone", in_step());
    env.write_file(&ZONE_FILE.replace("zone = \"example.org\"", "zone = \"example.net\""));
    let out = env.preview();
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("example.net"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn a_missing_secret_stops_before_any_request() {
    let env = Env::new("nosecret", in_step());
    std::fs::write(env.dir.join("actesskey"), "#!/bin/sh\nexit 1\n").unwrap();
    let out = env.preview();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(env.requests(), 0);
}

#[test]
fn an_invalid_zone_file_exits_2_naming_it_before_any_request() {
    let env = Env::new("badfile", in_step());
    for bad in [
        ZONE_FILE.replace("provider = \"cloudflare\"", "provider = \"route53\""),
        ZONE_FILE.replace("token_secret", "token"),
        ZONE_FILE.replace(
            "content = \"192.0.2.2\"",
            "content = \"192.0.2.2\", colour = \"red\"",
        ),
        "not toml at all [".to_string(),
    ] {
        env.write_file(&bad);
        let out = env.preview();
        assert_eq!(out.status.code(), Some(2), "{bad}");
        assert!(
            text(&out.stderr).contains("zone.toml"),
            "{}",
            text(&out.stderr)
        );
    }
    let missing = env.dir.join("nowhere.toml").display().to_string();
    assert_eq!(env.run(&["dns-preview", &missing]).status.code(), Some(2));
    assert_eq!(env.requests(), 0);
}

#[test]
fn unknown_flags_or_extra_arguments_print_the_usage_and_exit_2() {
    let env = Env::new("usage", in_step());
    let f = env.file();
    for args in [
        vec!["dns-preview"],
        vec!["dns-push"],
        vec!["dns-preview", f.as_str(), "--allow-delete"],
        vec!["dns-push", f.as_str(), "--force"],
        vec!["dns-preview", f.as_str(), f.as_str()],
    ] {
        let out = env.run(&args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(
            text(&out.stderr).contains("usage: actserve dns-"),
            "{args:?}"
        );
    }
    assert_eq!(env.requests(), 0);
}

const SETTINGS: &str = "dnssec = true\n\n[settings]\nssl = \"strict\"\nmin_tls_version = \"1.2\"\n";

/// `ZONE_FILE` plus `SETTINGS`, the table after the records.
fn with_settings() -> String {
    ZONE_FILE.replacen(
        "default_ttl = 1\n",
        &format!("default_ttl = 1\n{}", &SETTINGS[..15]),
        1,
    ) + &SETTINGS[15..]
}

fn patches(env: &Env) -> Vec<(String, Value)> {
    env.cf.lock().unwrap().patches.clone()
}

#[test]
fn a_file_without_settings_or_dnssec_never_reads_them() {
    let env = Env::new("nosettings", in_step());
    env.preview();
    let seen = env.cf.lock().unwrap().seen.clone();
    assert!(
        seen.iter()
            .all(|s| !s.contains("/settings/") && !s.contains("/dnssec")),
        "{seen:?}"
    );
}

#[test]
fn settings_and_dnssec_in_step_need_no_change() {
    let env = Env::new("settings-ok", in_step());
    {
        let mut cf = env.cf.lock().unwrap();
        cf.dnssec = "active".into();
        cf.settings.insert("ssl".into(), json!("strict"));
        cf.settings.insert("min_tls_version".into(), json!("1.2"));
    }
    env.write_file(&with_settings());
    let out = env.preview();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}{}",
        text(&out.stdout),
        text(&out.stderr)
    );
    assert!(env.push(&[]).status.success());
    assert!(env.writes().is_empty(), "{:?}", env.writes());
}

#[test]
fn a_different_setting_is_shown_then_patched_alone() {
    let env = Env::new("settings-gap", in_step());
    {
        let mut cf = env.cf.lock().unwrap();
        cf.dnssec = "active".into();
        cf.settings.insert("ssl".into(), json!("full"));
        cf.settings.insert("min_tls_version".into(), json!("1.2"));
    }
    env.write_file(&with_settings());
    let out = env.preview();
    assert_eq!(out.status.code(), Some(3));
    assert!(
        text(&out.stdout).contains("~ SETTING ssl full -> strict"),
        "{}",
        text(&out.stdout)
    );
    assert!(patches(&env).is_empty());
    assert!(env.push(&[]).status.success());
    assert_eq!(
        patches(&env),
        vec![(
            "/zones/z1/settings/ssl".to_string(),
            json!({"value": "strict"})
        )]
    );
}

#[test]
fn dnssec_on_an_active_zone_is_enabled_and_the_ds_to_publish_is_printed() {
    let env = Env::new("dnssec", in_step());
    {
        let mut cf = env.cf.lock().unwrap();
        cf.settings.insert("ssl".into(), json!("strict"));
        cf.settings.insert("min_tls_version".into(), json!("1.2"));
    }
    env.write_file(&with_settings());
    let preview = env.preview();
    assert_eq!(preview.status.code(), Some(3));
    assert!(
        text(&preview.stdout).contains("+ DNSSEC enable (now disabled)"),
        "{}",
        text(&preview.stdout)
    );
    let out = env.push(&[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(
        patches(&env),
        vec![("/zones/z1/dnssec".to_string(), json!({"status": "active"}))]
    );
    let stdout = text(&out.stdout);
    assert!(
        stdout.contains("example.org. 3600 IN DS 2371 13 2 ABCDEF"),
        "{stdout}"
    );
    assert!(stdout.contains("registrar"), "{stdout}");
    assert_eq!(
        env.preview().status.code(),
        Some(0),
        "pending DNSSEC is not a gap"
    );
}

#[test]
fn dnssec_waits_while_the_zone_is_pending() {
    let env = Env::new("dnssec-wait", in_step());
    {
        let mut cf = env.cf.lock().unwrap();
        cf.zone_status = "pending".into();
        cf.settings.insert("ssl".into(), json!("strict"));
        cf.settings.insert("min_tls_version".into(), json!("1.2"));
    }
    env.write_file(&with_settings());
    let out = env.preview();
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stdout));
    assert!(
        text(&out.stdout).contains("DNSSEC waits until the zone is active (now pending)"),
        "{}",
        text(&out.stdout)
    );
    assert!(env.push(&[]).status.success());
    assert!(patches(&env).is_empty(), "{:?}", patches(&env));
}

#[test]
fn dnssec_false_is_refused_as_invalid() {
    let env = Env::new("dnssec-false", in_step());
    env.write_file(&with_settings().replace("dnssec = true", "dnssec = false"));
    let out = env.preview();
    assert_eq!(out.status.code(), Some(2));
    assert!(
        text(&out.stderr).contains("dnssec = false"),
        "{}",
        text(&out.stderr)
    );
    assert_eq!(env.requests(), 0);
}

fn with_pages() -> String {
    format!(
        "{ZONE_FILE}\npages = [\n  {{ project = \"site\", domain = \"www\" }},\n  {{ project = \"site\", domain = \"@\" }},\n]\n"
    )
}

#[test]
fn a_file_without_pages_never_reads_them() {
    let env = Env::new("nopages", in_step());
    env.preview();
    let seen = env.cf.lock().unwrap().seen.clone();
    assert!(seen.iter().all(|s| !s.contains("/pages/")), "{seen:?}");
}

#[test]
fn a_missing_pages_domain_is_shown_then_attached_to_the_project_of_the_zone_account() {
    let env = Env::new("pages-gap", in_step());
    env.cf
        .lock()
        .unwrap()
        .pages
        .insert("site".into(), vec!["example.org".into()]);
    env.write_file(&with_pages());
    let out = env.preview();
    assert_eq!(out.status.code(), Some(3), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(
        stdout.contains("+ PAGES www.example.org -> site"),
        "{stdout}"
    );
    assert!(stdout.contains("1 corrections"), "{stdout}");
    assert!(env.writes().is_empty(), "{:?}", env.writes());
    let out = env.push(&[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(
        env.cf.lock().unwrap().pages_posts.clone(),
        vec![(
            "/accounts/a1/pages/projects/site/domains".to_string(),
            json!({"name": "www.example.org"})
        )]
    );
    assert_eq!(env.preview().status.code(), Some(0));
}

#[test]
fn a_pages_project_the_account_lacks_exits_1_with_the_provider_message() {
    let env = Env::new("pages-none", in_step());
    env.write_file(&with_pages());
    let out = env.preview();
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("Project not found"),
        "{}",
        text(&out.stderr)
    );
}
