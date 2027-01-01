use cli_anything::har::{infer, inspect};
use serde_json::{Value, json};
use std::fs;
const SITE: &str = "https://service.invalid";
fn entry() -> Value {
    json!({"request":{"url":"https://service.invalid/items?query=PRIVATE","method":"GET"},
        "response":{"status":200,"content":{"mimeType":"application/json; charset=utf-8","text":"[{\"id\":1,\"token\":\"PRIVATE\"}]"}}})
}
fn plan() -> Value {
    json!({"origin":SITE,"operations":{"list":{"access":"public","path":"/items","fields":["id"]}}})
}
fn files(entries: Vec<Value>, review: Value) -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(
        tmp.path().join("input"),
        json!({"log":{"entries":entries}}).to_string(),
    )
    .unwrap();
    fs::write(tmp.path().join("plan"), review.to_string()).unwrap();
    tmp
}
fn accepts(items: Vec<Value>, review: Value) -> bool {
    let tmp = files(items, review);
    infer(&tmp.path().join("input"), &tmp.path().join("plan")).is_ok()
}
#[test]
fn scoped_redacted_review() {
    let mut foreign = entry();
    foreign["request"]["url"] = json!("https://service.invalid.example/items");
    let mut hidden = entry();
    hidden["request"]["headers"] = json!([{"name":"Cookie","value":"PRIVATE"}]);
    let mut denied = entry();
    denied["response"]["status"] = json!(403);
    let tmp = files(vec![foreign, hidden, entry(), denied], plan());
    let result = inspect(
        &tmp.path().join("input"),
        SITE,
        Some(&tmp.path().join("plan")),
    )
    .unwrap();
    let rows = result["observations"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["access_signal"], "credentials-observed");
    assert_eq!(rows[1]["access_signal"], "unknown");
    assert_eq!(rows[1]["reviewed"]["list"], "public");
    assert_eq!(rows[2]["access_signal"], "forbidden");
    for s in ["PRIVATE", "/items", "token", "Cookie"] {
        assert!(!result.to_string().contains(s))
    }
}
#[test]
fn refuses_ineligible_or_ambiguous_samples() {
    assert!(accepts(vec![entry()], plan()));
    for (ptr, value) in [
        ("/request/method", json!("POST")),
        ("/response/status", json!(401)),
        (
            "/request/url",
            json!("https://service.invalid/items?api_key=PRIVATE"),
        ),
        ("/response/content/text", json!("not JSON")),
        ("/response/content/mimeType", json!("text/html")),
    ] {
        let mut e = entry();
        *e.pointer_mut(ptr).unwrap() = value;
        assert!(!accepts(vec![e], plan()));
    }
    for key in ["headers", "cookies", "queryString"] {
        let mut e = entry();
        e["request"][key] = json!([{"name":"authorization","value":"PRIVATE"}]);
        assert!(!accepts(vec![entry(), e], plan()));
    }
    for text in [
        "{}",
        "[]",
        "[{\"id\":null}]",
        "[{\"id\":{} }]",
        "[{\"id\":1},{\"id\":true}]",
    ] {
        let mut e = entry();
        e["response"]["content"]["text"] = json!(text);
        assert!(!accepts(vec![e], plan()));
    }
}
#[test]
fn only_explicit_public_projections() {
    for class in [
        "unknown",
        "authenticated",
        "subscription",
        "privileged",
        "other",
    ] {
        let mut p = plan();
        p["operations"]["list"]["access"] = json!(class);
        assert!(!accepts(vec![entry()], p));
    }
    for field in ["token", "api_key", "a\"b", "../escape"] {
        let mut p = plan();
        p["operations"]["list"]["fields"] = json!([field]);
        assert!(!accepts(vec![entry()], p));
    }
    let mut p = plan();
    p["operations"]["admin"] = json!({"access":"privileged","path":"/items"});
    assert!(!accepts(vec![entry()], p));
}

#[test]
fn http2_authority_is_host_metadata_and_components_are_not_json() {
    let mut first = entry();
    first["request"]["headers"] = json!([{"name":":authority","value":"service.invalid"}]);
    assert!(accepts(vec![first.clone()], plan()));
    let mut component = first.clone();
    component["response"]["content"]["mimeType"] = json!("text/x-component; charset=utf-8");
    first["request"]["headers"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"Authorization","value":"PRIVATE"}));
    assert!(!accepts(vec![first], plan()));
    let tmp = files(vec![component], plan());
    let report = inspect(&tmp.path().join("input"), SITE, None).unwrap();
    assert_eq!(report["observations"][0]["format"], "component");
    assert_eq!(report["observations"][0]["json_candidate"], false);
}

#[test]
fn model_projection_is_deterministic_and_omits_values() {
    use cli_anything::har::json_model;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("rows.json");
    fs::write(&file,br#"{"rows":[{"id":9,"displayName":"PRIVATE","token":"hidden"},{"id":7,"displayName":null}]}"#).unwrap();
    let selected = ["id".into(), "displayName".into()].into_iter().collect();
    let code = json_model(&file, "/rows", &selected).unwrap();
    assert!(code.contains("value_display_name: Option<String>"));
    assert!(!code.contains("PRIVATE") && !code.contains("hidden") && !code.contains("token"));
    assert_eq!(code, json_model(&file, "/rows", &selected).unwrap());
    assert!(json_model(&file, "/rows", &["token".into()].into_iter().collect()).is_err());
    assert!(json_model(&file, "/rows", &["missing".into()].into_iter().collect()).is_err());
}

#[test]
fn nested_model_preserves_identity_and_infers_lists_across_rows() {
    use cli_anything::har::json_model;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("input");
    let doc = json!({"results":[{"rows":[
        {"item":{"id":1,"labels":[],"secret":"PRIVATE"},"copy":null,"active":false},
        {"item":{"id":1,"labels":[null,"PRIVATE"]},"copy":{"id":2},"active":true}
    ]}]});
    fs::write(&file, doc.to_string()).unwrap();
    let fields = ["/item/id", "/item/labels", "/copy/id", "active"]
        .map(String::from)
        .into();
    let code = json_model(&file, "/results/0/rows", &fields).unwrap();
    assert_eq!(code.matches("pub value_id: i64").count(), 2);
    assert!(code.contains("value_copy: Option<RecordCopy>"));
    assert!(code.contains("value_labels: Vec<Option<String>>"));
    assert!(code.contains("value_active: bool"));
    assert!(!code.contains("PRIVATE") && !code.contains("secret"));
    assert_eq!(code, json_model(&file, "/results/0/rows", &fields).unwrap());
}

#[test]
fn nested_model_rejects_unreviewed_or_ambiguous_shapes() {
    use cli_anything::har::json_model;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("input");
    for value in [
        json!([{"a":{"b":[null]}},{"a":{"b":[]}}]),
        json!([{"a":{"b":[1,"two"]}}]),
        json!([{"a":{"b":[{"id":1}]}}]),
        json!([{"a":{"b":[1]}},{"a":{"b":2}}]),
        json!([{"a":{"b":[1]}},{"a":{}}]),
        json!([{"a":null}]),
    ] {
        fs::write(&file, value.to_string()).unwrap();
        assert!(json_model(&file, "", &["/a/b".into()].into()).is_err());
    }
    fs::write(
        &file,
        json!({"a":{"b":1,"xY":1,"x-y":2,"password":"PRIVATE"},
        "session":{"b":2},"aB":{"c":1},"a-b":{"c":1}})
        .to_string(),
    )
    .unwrap();
    for (pointer, paths) in [
        ("", vec!["a", "/a/b"]),
        ("", vec!["/a", "a"]),
        ("", vec!["/a/xY", "/a/x-y"]),
        ("", vec!["/aB/c", "/a-b/c"]),
        ("", vec!["/a/password"]),
        ("", vec!["/session/b"]),
        ("/session", vec!["b"]),
        ("", vec!["a/b"]),
        ("", vec!["/a//b"]),
    ] {
        let fields = paths.into_iter().map(String::from).collect();
        let err = json_model(&file, pointer, &fields).unwrap_err();
        assert!(!err.contains("PRIVATE"));
    }
}
