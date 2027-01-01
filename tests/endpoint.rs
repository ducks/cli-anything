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
