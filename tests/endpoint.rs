use cli_anything::endpoint::generate;
use serde_json::{Value, json};
use std::fs;

#[test]
fn invalid_plan_is_rejected_before_staging() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("plan.json");
    let dest = tmp.path().join("new");
    let sample = tmp.path().join("sample.json");
    fs::write(&sample, r#"{"name":"hidden","session":{"name":"hidden"}}"#).unwrap();
    let bad = [
        ("origin", json!("http://service.invalid")),
        ("origin", json!("https://user:private@service.invalid")),
        ("path", json!("//other.invalid")),
        ("path", json!("/../path")),
        ("path", json!("/feed?auth=private")),
        ("method", json!("POST")),
        ("auth", json!({"type":"cookie","name":"bad;private"})),
        ("auth", json!({"type":"bearer","value":"private"})),
        ("auth", json!({"type":"none","token":"private"})),
        ("commands", json!({})),
        ("commands", json!({"help":{"fields":["name"]}})),
        (
            "commands",
            json!({"foo":{"fields":["name"]},"foo bar":{"fields":["name"]}}),
        ),
        ("commands", json!({"foo":{"fields":["/session/name"]}})),
        (
            "commands",
            json!({"foo":{"fields":["name"],"path":"/other"}}),
        ),
        (
            "commands",
            json!({"foo":{"fields":["name"],"format":"raw"}}),
        ),
    ];
    for (key, value) in bad {
        let mut plan: Value = json!({"origin":"https://service.invalid","path":"/summary","method":"GET","auth":{"type":"none"},"commands":{"profile":{"fields":["name"]}}});
        plan[key] = value;
        fs::write(&file, plan.to_string()).unwrap();
        let err = generate("demo", &file, &sample, &dest, true).unwrap_err();
        assert!(!err.contains("private") && !err.contains("hidden"));
        assert!(!dest.exists());
    }
}

#[test]
fn automatic_spec_matches_standalone_and_omits_values() {
    use cli_anything::endpoint::openapi;
    let tmp = tempfile::tempdir().unwrap();
    let dest = tmp.path().join("client");
    let plan = std::path::PathBuf::from("examples/endpoint/plan.json");
    let fixture = std::path::PathBuf::from("examples/endpoint/response.json");
    let standalone = openapi(std::slice::from_ref(&plan), std::slice::from_ref(&fixture)).unwrap();
    generate("demo", &plan, &fixture, &dest, true).unwrap();
    assert_eq!(
        fs::read_to_string(dest.join("docs/openapi.json")).unwrap(),
        format!("{standalone}\n")
    );
    for private in [
        "synthetic-example",
        "synthetic-never-export",
        "email",
        "notes",
        "discard",
    ] {
        assert!(!standalone.contains(private));
    }
    let spec: Value = serde_json::from_str(&standalone).unwrap();
    let operation = &spec["paths"]["/v1/summary"]["get"];
    assert_eq!(
        operation["security"],
        json!([{"cookie_example_session":[]}])
    );
    assert_eq!(
        operation["responses"]["200"]["content"]["application/json"]["schema"]["allOf"]
            .as_array()
            .unwrap()
            .len(),
        7
    );
    assert!(openapi(&[plan.clone(), plan], &[fixture.clone(), fixture]).is_err());
}

#[test]
fn standalone_security_query_and_nullability() {
    use cli_anything::endpoint::openapi;
    let tmp = tempfile::tempdir().unwrap();
    let sample = tmp.path().join("data");
    fs::write(&sample, r#"{"rows":[{"x":[null,2]},{"x":null}]}"#).unwrap();
    let p = tmp.path().join("p");
    let q = tmp.path().join("q");
    let mut plan = json!({"origin":"https://example.invalid","path":"/one","method":"GET","auth":{"type":"none"},"commands":{"list":{"pointer":"/rows","fields":["x"]}},"fixed_query":{"limit":2}});
    fs::write(&p, plan.to_string()).unwrap();
    plan["auth"] = json!({"type":"bearer"});
    plan["path"] = json!("/two");
    fs::write(&q, plan.to_string()).unwrap();
    let render = || openapi(&[p.clone(), q.clone()], &[sample.clone(), sample.clone()]);
    let spec: Value = serde_json::from_str(&render().unwrap()).unwrap();
    let get = &spec["paths"]["/one"]["get"];
    assert_eq!(get["security"], json!([]));
    assert_eq!(get["parameters"][0]["schema"]["const"], 2);
    assert_eq!(
        spec["paths"]["/two"]["get"]["security"],
        json!([{"bearer":[]}])
    );
    let field = &get["responses"]["200"]["content"]["application/json"]["schema"]["properties"]["rows"]
        ["items"]["properties"]["x"];
    assert_eq!(field["anyOf"][1]["type"], "null");
    assert_eq!(field["anyOf"][0]["items"]["anyOf"][0]["type"], "integer");
    plan["fixed_query"] = json!({"token":"private"});
    fs::write(&q, plan.to_string()).unwrap();
    assert!(render().is_err());
}
