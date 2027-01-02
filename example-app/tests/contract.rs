//! Conformance of the example app with the Poli Page API contract
//! (<https://github.com/poli-page/api-contract>), its `kind: "impl"` cases.
//!
//! CI downloads `contract.json` at the commit `api-contract.pin` names and
//! sets `POLI_CONTRACT` to its path. Every `impl` case runs as its own test,
//! named by the case id:
//!
//! 1. A local HTTP/1.1 server on `127.0.0.1:0` answers the case's `responses`
//!    in order (`drop` closes the connection without an answer, `hang` never
//!    answers) and records each request. `{{mock}}` in the case becomes its
//!    origin.
//! 2. The example app's routes ([`poli_page_rocket_example_app::app`]) are
//!    mounted with a `PoliPageFairing` built the documented way,
//!    `PoliPageFairing::new(builder)`, from an SDK builder with a test key and
//!    the server as `base_url`. The SDK's retry settings stay at their
//!    defaults, and the fairing's error handler stays on, as in the app.
//! 3. The case's `request` goes through Rocket's local client, and the app's
//!    answer (`status`, `location`, `contentType`, and the body as `json`,
//!    `text` or `base64`) and the recorded SDK requests (method, path,
//!    `Authorization`, `Idempotency-Key`, JSON body) are compared with the
//!    case's `expect`. The answer is compared as the app sends it: no
//!    `policy.normalizations` apply to it.
//!
//! `kind: "sdk"` cases belong to the SDK and are not run here.
//!
//! Every `impl` case must pass: a full run fails unless the ids that passed
//! are all the contract's `impl` ids.
//!
//! The demo manifest (`static/demo-manifest.json`) must list the contract's
//! demo routes, no more and no less, with their groups and fields, and
//! `static/poli-demo/` must hold the contract's demo kit: the contract repo's
//! `check-consumer.py`, downloaded with `curl` at the commit
//! `api-contract.pin` names, checks both (`curl`, `python3` and `git` must be
//! installed).
//!
//! The same script's `docs` command checks that the README and the docs site
//! name every demo route, and that a moved `api-contract.pin` has its
//! CHANGELOG entry. It reads the last release's tag, so a CI checkout of one
//! commit fetches the history first.
//!
//! Locally: `POLI_CONTRACT=/path/to/contract.json cargo test --test contract`
//! from `example-app/`. A missing `POLI_CONTRACT` is an error.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::str::FromStr;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use base64::Engine as _;
use libtest_mimic::{Arguments, Failed, Trial};
use poli_page_rocket::PoliPageFairing;
use rocket::config::LogLevel;
use rocket::http::Method;
use rocket::local::asynchronous::Client;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// The contract layout this file reads.
const KNOWN_FORMAT_VERSION: u64 = 6;

/// The app's API key: an environment key, `pp_sandbox_` + 32 hex.
const TEST_API_KEY: &str = "pp_sandbox_0123456789abcdef0123456789abcdef";

/// No case comes near this; it only turns a stuck case into a failure.
const CASE_TIMEOUT: Duration = Duration::from_mins(1);

// ---------------------------------------------------------------------------
// Contract format 6 (README of poli-page/api-contract)
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Contract {
    policy: Policy,
    cases: Vec<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Policy {
    /// The keys of an error answer, in the contract's order.
    impl_error_body: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // id, kind and title are read from the raw value.
struct ImplCase {
    id: String,
    kind: String,
    title: String,
    request: AppRequest,
    responses: Vec<Value>,
    expect: Expect,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AppRequest {
    method: String,
    path: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Expect {
    status: u16,
    location: Option<String>,
    content_type: Option<String>,
    json: Option<Value>,
    /// The body, compared exactly.
    text: Option<String>,
    /// The body, compared byte for byte.
    base64: Option<String>,
    requests: Option<Vec<ExpectedRequest>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ExpectedRequest {
    method: String,
    path: String,
    auth: Auth,
    idempotency_key: IdempotencyKey,
    /// The JSON body the SDK sends.
    json: Option<Value>,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
enum Auth {
    Bearer,
    None,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
enum IdempotencyKey {
    Stable,
    Absent,
}

fn load_contract(path: &str) -> Result<Contract, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    let raw: Value = serde_json::from_str(&text).map_err(|e| format!("{path} is not JSON: {e}"))?;
    let version = raw
        .get("formatVersion")
        .ok_or_else(|| format!("{path} is not a contract.json: it has no formatVersion"))?;
    if version.as_u64() != Some(KNOWN_FORMAT_VERSION) {
        return Err(format!(
            "contract.json formatVersion {version} is not supported (this test reads format \
             {KNOWN_FORMAT_VERSION}): update example-app/tests/contract.rs"
        ));
    }
    serde_json::from_value(raw).map_err(|e| format!("{path}: unexpected contract shape: {e}"))
}

// ---------------------------------------------------------------------------
// Placeholders: {{mock}}, {{httpDate+N}}
// ---------------------------------------------------------------------------

fn substitute_str(text: &str, mock: &str) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        let Some(len) = rest[start + 2..].find("}}") else {
            break;
        };
        let name = &rest[start + 2..start + 2 + len];
        out.push_str(&rest[..start]);
        if name == "mock" {
            out.push_str(mock);
        } else if let Some(seconds) = name.strip_prefix("httpDate+") {
            let seconds: u64 = seconds
                .parse()
                .map_err(|e| format!("{{{{{name}}}}}: {e}"))?;
            let at = SystemTime::now() + Duration::from_secs(seconds);
            out.push_str(&httpdate::fmt_http_date(at));
        } else {
            return Err(format!("unknown contract placeholder {{{{{name}}}}}"));
        }
        rest = &rest[start + 2 + len + 2..];
    }
    out.push_str(rest);
    Ok(out)
}

fn substitute(value: &Value, mock: &str) -> Result<Value, String> {
    Ok(match value {
        Value::String(s) => Value::String(substitute_str(s, mock)?),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| substitute(item, mock))
                .collect::<Result<_, _>>()?,
        ),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| Ok((k.clone(), substitute(v, mock)?)))
                .collect::<Result<_, String>>()?,
        ),
        other => other.clone(),
    })
}

// ---------------------------------------------------------------------------
// Mock server
// ---------------------------------------------------------------------------

fn decode_base64(text: &str) -> Result<Vec<u8>, String> {
    base64::engine::general_purpose::STANDARD
        .decode(text)
        .map_err(|e| format!("invalid base64 body: {e}"))
}

enum Step {
    Answer {
        status: u16,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    },
    Drop,
    Hang,
}

fn parse_step(raw: &Value) -> Result<Step, String> {
    let obj = raw
        .as_object()
        .ok_or_else(|| format!("response step is not an object: {raw}"))?;
    if let Some(fault) = obj.get("fault") {
        return match fault.as_str() {
            Some("drop") => Ok(Step::Drop),
            Some("hang") => Ok(Step::Hang),
            _ => Err(format!("unknown fault {fault}")),
        };
    }
    let status = obj
        .get("status")
        .and_then(Value::as_u64)
        .and_then(|s| u16::try_from(s).ok())
        .ok_or_else(|| format!("response step has no status: {raw}"))?;
    let mut headers = Vec::new();
    if let Some(h) = obj.get("headers") {
        let h = h.as_object().ok_or("response headers must be an object")?;
        for (name, value) in h {
            let value = value
                .as_str()
                .ok_or_else(|| format!("header {name} must be a string"))?;
            headers.push((name.clone(), value.to_owned()));
        }
    }
    let has = |headers: &[(String, String)], name: &str| {
        headers.iter().any(|(n, _)| n.eq_ignore_ascii_case(name))
    };
    let bodies = ["json", "text", "base64"]
        .iter()
        .filter(|k| obj.contains_key(**k))
        .count();
    if bodies > 1 {
        return Err(format!("response step has more than one body: {raw}"));
    }
    let body = if let Some(v) = obj.get("json") {
        if !has(&headers, "content-type") {
            headers.push(("content-type".into(), "application/json".into()));
        }
        serde_json::to_vec(v).map_err(|e| e.to_string())?
    } else if let Some(v) = obj.get("text") {
        v.as_str()
            .ok_or("text must be a string")?
            .as_bytes()
            .to_vec()
    } else if let Some(v) = obj.get("base64") {
        decode_base64(v.as_str().ok_or("base64 must be a string")?)?
    } else {
        Vec::new()
    };
    Ok(Step::Answer {
        status,
        headers,
        body,
    })
}

/// A request the mock server received.
struct Recorded {
    method: String,
    /// The request target: path and query.
    path: String,
    authorization: Option<String>,
    idempotency_key: Option<String>,
    /// The body, when it is JSON.
    body: Option<Value>,
}

type Requests = Arc<Mutex<Vec<Recorded>>>;

struct MockServer {
    requests: Requests,
    accept: tokio::task::JoinHandle<()>,
}

impl MockServer {
    fn start(listener: TcpListener, steps: Vec<Step>) -> Self {
        let requests: Requests = Arc::default();
        let steps = Arc::new(steps);
        let accept = {
            let requests = Arc::clone(&requests);
            tokio::spawn(async move {
                // Dropping the set (when this task is aborted) aborts every
                // connection, hung ones included.
                let mut connections = tokio::task::JoinSet::new();
                while let Ok((stream, _)) = listener.accept().await {
                    connections.spawn(serve_connection(
                        stream,
                        Arc::clone(&steps),
                        Arc::clone(&requests),
                    ));
                }
            })
        };
        Self { requests, accept }
    }

    fn close(self) -> Vec<Recorded> {
        self.accept.abort();
        let mut requests = self.requests.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut *requests)
    }
}

async fn serve_connection(mut stream: TcpStream, steps: Arc<Vec<Step>>, requests: Requests) {
    let mut buf = Vec::new();
    loop {
        let Some(request) = read_request(&mut stream, &mut buf).await else {
            return;
        };
        let index = {
            let mut recorded = requests.lock().unwrap_or_else(PoisonError::into_inner);
            recorded.push(request);
            recorded.len() - 1
        };
        let written = match steps.get(index) {
            // More requests than the case has answers: make it visible in the diff.
            None => {
                let body = json!({ "error": "MOCK_EXHAUSTED" })
                    .to_string()
                    .into_bytes();
                let headers = [("content-type".to_owned(), "application/json".to_owned())];
                write_answer(&mut stream, 599, &headers, &body).await
            }
            // Dropping the stream closes the connection without an answer.
            Some(Step::Drop) => return,
            Some(Step::Hang) => std::future::pending().await,
            Some(Step::Answer {
                status,
                headers,
                body,
            }) => write_answer(&mut stream, *status, headers, body).await,
        };
        if written.is_err() {
            return;
        }
    }
}

/// Reads one HTTP/1.1 request; `None` once the client closes the connection.
async fn read_request(stream: &mut TcpStream, buf: &mut Vec<u8>) -> Option<Recorded> {
    let head_end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        let mut chunk = [0u8; 8192];
        let n = stream.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    buf.drain(..head_end + 4);
    let mut lines = head.split("\r\n");
    let mut request_line = lines.next()?.split(' ');
    let method = request_line.next()?.to_owned();
    let path = request_line.next()?.to_owned();
    let mut authorization = None;
    let mut idempotency_key = None;
    let mut length = 0usize;
    for line in lines {
        let (name, value) = line.split_once(':')?;
        let value = value.trim().to_owned();
        match name.trim().to_ascii_lowercase().as_str() {
            "authorization" => authorization = Some(value),
            "idempotency-key" => idempotency_key = Some(value),
            // The SDK sends a Content-Length with every body it builds.
            "content-length" => length = value.parse().ok()?,
            _ => {}
        }
    }
    while buf.len() < length {
        let mut chunk = [0u8; 8192];
        let n = stream.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let body = serde_json::from_slice(&buf[..length]).ok();
    buf.drain(..length);
    Some(Recorded {
        method,
        path,
        authorization,
        idempotency_key,
        body,
    })
}

async fn write_answer(
    stream: &mut TcpStream,
    status: u16,
    headers: &[(String, String)],
    body: &[u8],
) -> std::io::Result<()> {
    let mut head = format!("HTTP/1.1 {status} Mock\r\n");
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str(&format!("content-length: {}\r\n\r\n", body.len()));
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body).await?;
    stream.flush().await
}

// ---------------------------------------------------------------------------
// One case
// ---------------------------------------------------------------------------

/// The app's answer to the case's request.
struct Answer {
    status: u16,
    location: Option<String>,
    content_type: Option<String>,
    body: Vec<u8>,
}

/// The media type of a `Content-Type` value, without its parameters.
fn media_type(content_type: &str) -> String {
    content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
}

fn is_lowercase_uuid_v4(text: &str) -> bool {
    let bytes = text.as_bytes();
    let hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(i, &b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => hex(b),
        })
        && bytes[14] == b'4'
        && matches!(bytes[19], b'8' | b'9' | b'a' | b'b')
}

async fn call_app(origin: &str, request: &AppRequest) -> Result<Answer, String> {
    let sdk = poli_page::PoliPage::builder()
        .api_key(TEST_API_KEY)
        .base_url(origin);
    let rocket = poli_page_rocket_example_app::app(PoliPageFairing::new(sdk))
        .configure(rocket::Config::figment().merge(("log_level", LogLevel::Off)));
    let client = Client::tracked(rocket)
        .await
        .map_err(|e| format!("the example app did not ignite: {e}"))?;
    let method = Method::from_str(&request.method)
        .map_err(|()| format!("unknown request method {}", request.method))?;
    let response = client.req(method, request.path.clone()).dispatch().await;
    let header = |name: &str| response.headers().get_one(name).map(str::to_owned);
    let (location, content_type) = (header("location"), header("content-type"));
    let status = response.status().code;
    let body = response.into_bytes().await.unwrap_or_default();
    Ok(Answer {
        status,
        location,
        content_type,
        body,
    })
}

fn compare(
    case: &ImplCase,
    answer: &Answer,
    requests: &[Recorded],
    error_body: &[String],
) -> Vec<String> {
    let expect = &case.expect;
    let mut problems = Vec::new();
    if answer.status != expect.status {
        problems.push(format!(
            "status: expected {}, got {}",
            expect.status, answer.status
        ));
    }
    if let Some(location) = &expect.location {
        if answer.location.as_ref() != Some(location) {
            problems.push(format!(
                "location: expected {location:?}, got {:?}",
                answer.location
            ));
        }
    }
    if let Some(content_type) = &expect.content_type {
        let got = answer.content_type.as_deref().map(media_type);
        if got.as_deref() != Some(media_type(content_type).as_str()) {
            problems.push(format!(
                "contentType: expected {content_type:?}, got {:?}",
                answer.content_type
            ));
        }
    }
    if let Some(expected) = &expect.json {
        match serde_json::from_slice::<Value>(&answer.body) {
            Err(e) => problems.push(format!(
                "json: the body is not JSON ({e}): {:?}",
                String::from_utf8_lossy(&answer.body)
            )),
            Ok(got) => {
                if &got != expected {
                    problems.push(format!("json: expected {expected}, got {got}"));
                }
                // An error answer has exactly the keys of policy.implErrorBody.
                if expect.status >= 400 {
                    let keys: BTreeSet<&str> = got
                        .as_object()
                        .map(|o| o.keys().map(String::as_str).collect())
                        .unwrap_or_default();
                    let want: BTreeSet<&str> = error_body.iter().map(String::as_str).collect();
                    if keys != want {
                        problems.push(format!(
                            "json: an error answer has the keys {want:?} \
                             (policy.implErrorBody), got {keys:?}"
                        ));
                    }
                }
            }
        }
    }
    if let Some(text) = &expect.text {
        if answer.body != text.as_bytes() {
            problems.push(format!(
                "text: expected {text:?}, got {:?}",
                String::from_utf8_lossy(&answer.body)
            ));
        }
    }
    if let Some(base64) = &expect.base64 {
        match decode_base64(base64) {
            Err(e) => problems.push(e),
            Ok(bytes) if answer.body != bytes => problems.push(format!(
                "base64: expected {:?}, got {:?}",
                String::from_utf8_lossy(&bytes),
                String::from_utf8_lossy(&answer.body)
            )),
            Ok(_) => {}
        }
    }
    if let Some(expected) = &expect.requests {
        problems.extend(compare_requests(expected, requests));
    }
    problems
}

fn compare_requests(expected: &[ExpectedRequest], requests: &[Recorded]) -> Vec<String> {
    let mut problems = Vec::new();
    if requests.len() != expected.len() {
        let got: Vec<String> = requests
            .iter()
            .map(|r| format!("{} {}", r.method, r.path))
            .collect();
        problems.push(format!(
            "requests: expected {}, got {}: {got:?}",
            expected.len(),
            requests.len()
        ));
    }
    let bearer = format!("Bearer {TEST_API_KEY}");
    let mut stable_keys = BTreeSet::new();
    for (i, (want, got)) in expected.iter().zip(requests).enumerate() {
        if got.method != want.method {
            problems.push(format!(
                "requests[{i}].method: expected {}, got {}",
                want.method, got.method
            ));
        }
        if got.path != want.path {
            problems.push(format!(
                "requests[{i}].path: expected {}, got {}",
                want.path, got.path
            ));
        }
        if let Some(expected) = &want.json {
            if got.body.as_ref() != Some(expected) {
                problems.push(format!(
                    "requests[{i}].json: expected {expected}, got {:?}",
                    got.body
                ));
            }
        }
        let auth_ok = match want.auth {
            Auth::Bearer => got.authorization.as_deref() == Some(bearer.as_str()),
            Auth::None => got.authorization.is_none(),
        };
        if !auth_ok {
            // Never print the header: it carries the key.
            let seen = match &got.authorization {
                None => "no Authorization header",
                Some(v) if v == &bearer => "Authorization: Bearer <the test key>",
                Some(_) => "another Authorization header",
            };
            problems.push(format!(
                "requests[{i}].auth: expected {:?}, got {seen}",
                want.auth
            ));
        }
        match (want.idempotency_key, &got.idempotency_key) {
            (IdempotencyKey::Absent, None) => {}
            (IdempotencyKey::Absent, Some(key)) => problems.push(format!(
                "requests[{i}].idempotencyKey: expected absent, got {key:?}"
            )),
            (IdempotencyKey::Stable, None) => problems.push(format!(
                "requests[{i}].idempotencyKey: expected a key, got none"
            )),
            (IdempotencyKey::Stable, Some(key)) => {
                if !is_lowercase_uuid_v4(key) {
                    problems.push(format!(
                        "requests[{i}].idempotencyKey: expected a lowercase UUID v4, got {key:?}"
                    ));
                }
                stable_keys.insert(key.clone());
            }
        }
    }
    // The case's request makes one SDK call: its attempts share one key.
    if stable_keys.len() > 1 {
        problems.push(format!(
            "idempotencyKey: the attempts of one call carry different keys {stable_keys:?}"
        ));
    }
    problems
}

async fn run_case(raw: &Value, error_body: &[String]) -> Result<(), String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("cannot bind the mock server: {e}"))?;
    let origin = format!(
        "http://{}",
        listener.local_addr().map_err(|e| e.to_string())?
    );
    let case: ImplCase = serde_json::from_value(substitute(raw, &origin)?)
        .map_err(|e| format!("cannot read the case: {e}"))?;
    let steps = case
        .responses
        .iter()
        .map(parse_step)
        .collect::<Result<Vec<_>, _>>()?;
    let server = MockServer::start(listener, steps);
    let answer = call_app(&origin, &case.request).await;
    let requests = server.close();
    let problems = compare(&case, &answer?, &requests, error_body);
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("\n"))
    }
}

fn run_case_blocking(raw: &Value, error_body: &[String]) -> Result<(), String> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("tokio runtime: {e}"))?;
    runtime.block_on(async {
        tokio::time::timeout(CASE_TIMEOUT, run_case(raw, error_body))
            .await
            .unwrap_or_else(|_| Err(format!("the case did not finish in {CASE_TIMEOUT:?}")))
    })
}

// ---------------------------------------------------------------------------
// The contract repo's check-consumer.py
// ---------------------------------------------------------------------------

/// The script at the commit `api-contract.pin` names, downloaded once a run.
static CHECK_CONSUMER: LazyLock<Result<PathBuf, String>> = LazyLock::new(|| {
    let script = Path::new(env!("CARGO_TARGET_TMPDIR")).join("check-consumer.py");
    let commit = include_str!("../../api-contract.pin")
        .split_whitespace()
        .next()
        .unwrap_or_default();
    let url = format!(
        "https://raw.githubusercontent.com/poli-page/api-contract/{commit}/check-consumer.py"
    );
    let curl = Command::new("curl")
        .args([
            "-fsSL",
            "--retry",
            "12",
            "--retry-delay",
            "5",
            "--retry-max-time",
            "90",
            "--max-time",
            "60",
            "-o",
        ])
        .arg(&script)
        .arg(&url)
        .status()
        .map_err(|e| format!("cannot run curl: {e}"))?;
    if !curl.success() {
        return Err(format!("cannot download {url}: curl {curl}"));
    }
    Ok(script)
});

/// Runs `command`; the exit code, and stdout followed by stderr.
fn exit_and_output(command: &mut Command) -> Result<(Option<i32>, String), String> {
    let run = command
        .output()
        .map_err(|e| format!("cannot run {:?}: {e}", command.get_program()))?;
    let output = String::from_utf8_lossy(&[run.stdout, run.stderr].concat()).into_owned();
    Ok((run.status.code(), output))
}

fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let (code, output) = exit_and_output(Command::new("git").arg("-C").arg(root).args(args))?;
    if code == Some(0) {
        Ok(output)
    } else {
        Err(format!("git {args:?}: exit {code:?}: {output}"))
    }
}

/// `check-consumer.py docs` passes on the repository.
fn docs_cover_the_demo_routes() -> Result<(), String> {
    let script = CHECK_CONSUMER.as_ref()?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    // CI checks out a single commit. `--force`: a release's checkout holds its
    // tag as a plain ref to the commit, which the annotated tag replaces.
    if std::env::var_os("CI").is_some()
        && git(&root, &["rev-parse", "--is-shallow-repository"])?.trim() == "true"
    {
        git(
            &root,
            &["fetch", "--unshallow", "--tags", "--force", "origin"],
        )?;
    }
    // The script runs from the repository root: a relative POLI_CONTRACT must
    // still name the same file there.
    let contract = std::env::var_os("POLI_CONTRACT").unwrap_or_default();
    let contract = std::fs::canonicalize(contract).map_err(|e| e.to_string())?;
    let (code, output) = exit_and_output(
        Command::new("python3")
            .arg(script)
            .arg("docs")
            .env("POLI_CONTRACT", contract)
            .current_dir(&root),
    )?;
    if code == Some(0) {
        Ok(())
    } else {
        Err(format!("check-consumer.py docs: exit {code:?}\n{output}"))
    }
}

/// `check-consumer.py pins` passes: the SDK commit `sdk.pin` names tests the
/// contract `api-contract.pin` names.
fn sdk_pin_tests_the_pinned_contract() -> Result<(), String> {
    let (code, output) = exit_and_output(
        Command::new("python3")
            .arg(CHECK_CONSUMER.as_ref()?)
            .args(["pins", "--sdk", "poli-page/sdk-rust"])
            .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("..")),
    )?;
    if code == Some(0) {
        Ok(())
    } else {
        Err(format!("check-consumer.py pins: exit {code:?}\n{output}"))
    }
}

// ---------------------------------------------------------------------------
// Demo manifest
// ---------------------------------------------------------------------------

/// `check-consumer.py manifest` passes on the app's demo manifest, and fails
/// once a demo route the contract does not have is left in it.
fn demo_manifest_lists_the_demo_routes() -> Result<(), String> {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let script = CHECK_CONSUMER.as_ref()?;

    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("static/demo-manifest.json");
    let text = std::fs::read_to_string(&manifest).map_err(|e| e.to_string())?;
    let mut extended: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    extended["calls"]
        .as_array_mut()
        .ok_or("the manifest has no calls")?
        .push(json!({ "call": "documents.get", "method": "GET", "route": "/left/behind" }));
    let left_behind = dir.join("demo-manifest-left-behind.json");
    std::fs::write(&left_behind, extended.to_string()).map_err(|e| e.to_string())?;

    // (manifest, exit code, output)
    let table = [
        (&manifest, 0, String::new()),
        (
            &left_behind,
            1,
            format!(
                "{}: not in the contract: documents.get GET /left/behind\n",
                left_behind.display()
            ),
        ),
    ];
    for (file, code, output) in table {
        // The script reads the contract POLI_CONTRACT names, as this suite does.
        let (status, got) = exit_and_output(
            Command::new("python3")
                .arg(script)
                .arg("manifest")
                .arg(file),
        )?;
        if status != Some(code) || got != output {
            return Err(format!(
                "{}: expected exit {code} and {output:?}, got {status:?} and {got:?}",
                file.display()
            ));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Suite
// ---------------------------------------------------------------------------

fn failing(name: &str, message: String) -> Trial {
    Trial::test(name, move || Err(Failed::from(message)))
}

/// Case ids: those that must pass, or those that did.
type Ids = BTreeSet<String>;

/// The required ids a full run did not see pass. A filtered, listed or
/// benchmark run leaves cases out on purpose, so none is missing from it.
fn not_passed<'a>(
    required: &'a Ids,
    passed: &Ids,
    args: &Arguments,
    filtered_out: u64,
) -> Vec<&'a String> {
    if filtered_out > 0 || args.list || args.bench {
        return Vec::new();
    }
    required.iter().filter(|id| !passed.contains(*id)).collect()
}

/// `not_passed` only reports something once a required case is left out,
/// which the suite as it is never does.
fn full_run_needs_every_required_id() -> Result<(), String> {
    let ids = |names: &[&str]| names.iter().map(|&n| n.to_owned()).collect::<Ids>();
    let full = Arguments::default();
    let list = Arguments {
        list: true,
        ..Arguments::default()
    };
    let bench = Arguments {
        bench: true,
        ..Arguments::default()
    };
    let required = ids(&["a", "b"]);
    // (args, filtered out, passed, missing)
    let table: [(&Arguments, u64, &[&str], &[&str]); 5] = [
        (&full, 0, &["a"], &["b"]),
        (&full, 0, &["a", "b"], &[]),
        (&full, 1, &["a"], &[]),
        (&list, 0, &[], &[]),
        (&bench, 0, &[], &[]),
    ];
    for (row, (args, filtered_out, passed, want)) in table.into_iter().enumerate() {
        let passed = ids(passed);
        let got = not_passed(&required, &passed, args, filtered_out);
        if got != want {
            return Err(format!("row {row}: missing {got:?}, not {want:?}"));
        }
    }
    Ok(())
}

/// The tests, and the case ids that must all be in `passed` once they ran.
fn trials(passed: &Arc<Mutex<Ids>>) -> (Vec<Trial>, Ids) {
    let mut required = Ids::new();
    let Some(path) = std::env::var("POLI_CONTRACT")
        .ok()
        .filter(|p| !p.is_empty())
    else {
        let missing = failing(
            "api_contract::poli_contract_is_set",
            "POLI_CONTRACT is not set: give it the path of the contract.json of the commit \
             api-contract.pin names (CI: the \"API contract\" step, output `path`)"
                .into(),
        );
        return (vec![missing], required);
    };
    let contract = match load_contract(&path) {
        Ok(c) => c,
        Err(e) => return (vec![failing("api_contract::load", e)], required),
    };
    let error_body = Arc::new(contract.policy.impl_error_body);

    let mut trials = Vec::new();
    let mut unknown_kinds = Vec::new();
    for raw in contract.cases {
        let kind = raw["kind"].as_str().unwrap_or("<none>").to_owned();
        let id = raw["id"].as_str().unwrap_or("<no id>").to_owned();
        match kind.as_str() {
            "impl" => {}
            "sdk" => continue,
            other => {
                unknown_kinds.push(format!("{id}: {other}"));
                continue;
            }
        }
        required.insert(id.clone());
        // Any placeholder anywhere in the case must be one the contract defines.
        if let Err(e) = substitute(&raw, "http://127.0.0.1:1") {
            trials.push(failing(&id, e));
            continue;
        }
        let error_body = Arc::clone(&error_body);
        let (passed, passed_id) = (Arc::clone(passed), id.clone());
        trials.push(Trial::test(&id, move || {
            run_case_blocking(&raw, &error_body)?;
            passed
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(passed_id);
            Ok(())
        }));
    }

    let impl_count = required.len();
    trials.push(Trial::test(
        "api_contract::has_impl_cases_and_known_kinds",
        move || {
            if impl_count == 0 {
                return Err("the contract has no kind \"impl\" case".into());
            }
            if !unknown_kinds.is_empty() {
                return Err(format!(
                    "case kinds other than \"sdk\" and \"impl\": {unknown_kinds:?}"
                )
                .into());
            }
            Ok(())
        },
    ));
    trials.push(Trial::test(
        "api_contract::a_full_run_needs_every_required_id",
        || full_run_needs_every_required_id().map_err(Failed::from),
    ));
    trials.push(Trial::test(
        "api_contract::demo_manifest_lists_the_demo_routes",
        || demo_manifest_lists_the_demo_routes().map_err(Failed::from),
    ));
    trials.push(Trial::test(
        "api_contract::docs_cover_the_demo_routes",
        || docs_cover_the_demo_routes().map_err(Failed::from),
    ));
    trials.push(Trial::test(
        "api_contract::sdk_pin_tests_the_pinned_contract",
        || sdk_pin_tests_the_pinned_contract().map_err(Failed::from),
    ));
    (trials, required)
}

fn main() {
    let args = Arguments::from_args();
    let passed = Arc::default();
    let (trials, required) = trials(&passed);
    let conclusion = libtest_mimic::run(&args, trials);
    let passed = passed.lock().unwrap_or_else(PoisonError::into_inner);
    let missing = not_passed(&required, &passed, &args, conclusion.num_filtered_out);
    if !missing.is_empty() {
        eprintln!(
            "{} of the {} impl cases did not pass: {missing:?}",
            missing.len(),
            required.len()
        );
        // libtest's exit code for a failed run.
        std::process::exit(101);
    }
    conclusion.exit();
}
