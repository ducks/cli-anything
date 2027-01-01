use serde_json::{Value, json};
use std::{fs, process::Command};
const SITE: &str = "https://service.invalid";

fn entry(path: &str, status: u16) -> Value {
    json!({"request":{"method":"GET","url":format!("{SITE}/{path}"),"headers":[{"name":":authority","value":"PRIVATE"}]},
    "response":{"status":status,"content":{"text":"PRIVATE","mimeType":"application/json"}}})
}
fn har(rows: Vec<Value>) -> Value {
    json!({"log":{"entries":rows}})
}
fn plan() -> Value {
    json!({"origin":SITE,"method":"GET","path":"/PRIVATE","auth":{"type":"cookie","name":"PRIVATE"}})
}

fn run(args: &[&str], files: &[Value], success: bool) -> Value {
    let dir = tempfile::tempdir().unwrap();
    for (i, f) in files.iter().enumerate() {
        fs::write(dir.path().join(i.to_string()), f.to_string()).unwrap();
    }
    let result = Command::new(env!("CARGO_BIN_EXE_cli-anything"))
        .current_dir(dir.path())
        .arg("auth")
        .args(args)
        .output()
        .unwrap();
    for bytes in [&result.stdout, &result.stderr] {
        assert!(!String::from_utf8_lossy(bytes).contains("PRIVATE"));
    }
    assert_eq!(result.status.success(), success, "{:?}", result.stderr);
    if success {
        serde_json::from_slice(&result.stdout).unwrap()
    } else {
        assert!(result.stdout.is_empty());
        Value::Null
    }
}

#[test]
fn reviewed_cookie_and_scope() {
    let mut signed = entry("PRIVATE", 200);
    signed["request"]["cookies"] = json!([{"name":"PRIVATE","value":"PRIVATE"}]);
    let mut post = signed.clone();
    post["request"]["method"] = json!("POST");
    let mut foreign = signed.clone();
    foreign["request"]["url"] = json!("https://service.invalid.example/PRIVATE");
    let files = [
        har(vec![entry("PRIVATE", 401)]),
        har(vec![foreign, post, signed, entry("other", 200)]),
        plan(),
    ];
    let diff = run(&["diff", "0", "1", "--plan", "2"], &files, true);
    assert_eq!(diff, run(&["diff", "0", "1", "--plan", "2"], &files, true));
    assert_eq!(diff["routes"].as_array().unwrap().len(), 1);
    let route = &diff["routes"][0];
    assert_eq!(route["access"], "authentication-likely");
    assert_eq!(route["confidence"], "inferred");
    assert_eq!(route["authenticated"]["indexes"], json!([2]));
    assert_eq!(
        route["authenticated"]["signals"],
        json!(["cookie", "reviewed-cookie-present"])
    );
}

#[test]
fn redacted_signals() {
    let mut e = entry("PRIVATE?token=PRIVATE", 401);
    e["request"]["headers"] = json!([{"name":"AUTHORIZATION","value":"Bearer PRIVATE"},{"name":"X-Csrf-Token","value":"PRIVATE"}]);
    e["response"]["headers"] = json!([{"name":"Set-Cookie","value":"PRIVATE"},{"name":"WWW-Authenticate","value":"PRIVATE"}]);
    let r = run(&["inspect", "0", "--origin", SITE], &[har(vec![e])], true);
    assert_eq!(
        r["observations"][0]["signals"],
        json!(["bearer", "challenge", "csrf", "set-cookie"])
    );
    assert_eq!(r["observations"][0]["query"], true);
}

#[test]
fn avoid_overclaiming() {
    let mut a = vec![];
    let mut b = vec![];
    for (path, status) in [
        ("ok", 200),
        ("pay", 402),
        ("deny", 403),
        ("query?PRIVATE", 401),
        ("mixed", 401),
        ("body", 401),
        ("cookie", 401),
        ("redirect", 302),
    ] {
        let mut e = entry(path, status);
        if path == "body" {
            e["request"]["postData"] = json!({"text":"PRIVATE"});
        }
        if path == "cookie" {
            e["request"]["headers"] = json!([{"name":"cookie","value":"PRIVATE"}]);
        }
        a.push(e);
        b.push(entry(path, 200));
    }
    a.push(entry("mixed", 200));
    a.push(entry("old", 401));
    b.push(entry("new", 200));
    let r = run(
        &["diff", "0", "1", "--origin", SITE],
        &[har(a), har(b)],
        true,
    );
    let routes = r["routes"].as_array().unwrap();
    assert_eq!(routes.len(), 10);
    assert!(routes.iter().all(|r| r["access"] == "unknown"));
}

#[test]
fn single_capture_preserves_status_evidence() {
    let r = run(
        &["report", "0", "--origin", SITE],
        &[har(vec![
            entry("a", 401),
            entry("b", 402),
            entry("c", 403),
            entry("d", 200),
        ])],
        true,
    );
    let labels: Vec<_> = r["routes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["access"].as_str().unwrap())
        .collect();
    assert_eq!(
        labels,
        [
            "authentication-challenge",
            "payment-signal",
            "forbidden",
            "unknown"
        ]
    );
}

#[test]
fn validate_contract_and_full_plan() {
    let full: Value = serde_json::from_str(include_str!("../examples/endpoint/plan.json")).unwrap();
    for doc in [plan(), full] {
        let out = run(&["validate", "0"], &[doc], true);
        assert_eq!(out["verified"], false);
    }
    for (key, value) in [
        ("auth", json!({"type":"bearer","token":"PRIVATE"})),
        ("method", json!("POST")),
        ("path", json!("/x?PRIVATE")),
        ("commands", json!({})),
        ("origin", json!("http://service.invalid")),
    ] {
        let mut doc = plan();
        doc[key] = value;
        run(&["validate", "0"], &[doc], false);
    }
    run(&["inspect", "0"], &[], false);
    run(
        &["report", "0", "--origin", SITE],
        &[json!({"PRIVATE":"PRIVATE"})],
        false,
    );
}
