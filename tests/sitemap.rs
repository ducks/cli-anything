use cli_anything::sitemap::Inventory;
use serde_json::json;
use std::{fs, process::Command};

fn inventory(input: &str) -> Result<Inventory, &'static str> {
    let file = tempfile::NamedTempFile::new().unwrap();
    fs::write(file.path(), input).unwrap();
    Inventory::read(file.path())
}

#[test]
fn direct_locations_only_and_safe_diff() {
    let inv=inventory(r#"<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:i="urn:image">
    <url><loc>https://SITE.invalid/a&amp;b?token=PRIVATE</loc><i:image><i:loc>https://other.invalid/x</i:loc></i:image></url>
    <url><loc><![CDATA[https://site.invalid/a&b#PRIVATE]]></loc></url>
    <url><loc>https://site.invalid/z</loc></url></urlset>"#).unwrap();
    let report = inv.inspect();
    assert_eq!(report["origins"], json!({"https://site.invalid":2}));
    assert_eq!(report["redacted"], 2);
    assert_eq!(report["collapsed"], 1);
    let new = inventory(
        r#"["https://site.invalid/c","https://site.invalid/a&b","https://site.invalid/b"]"#,
    )
    .unwrap();
    let diff = inv.diff(&new).unwrap();
    assert_eq!(
        diff["added"],
        json!(["https://site.invalid/b", "https://site.invalid/c"])
    );
    assert_eq!(diff["removed"], json!(["https://site.invalid/z"]));
    assert!(!diff.to_string().contains("PRIVATE"));
    assert_eq!(inv.diff(&inv).unwrap()["added_count"], 0);
}

#[test]
fn index_is_a_separate_inventory() {
    let index = inventory(
        "<sitemapindex><sitemap><loc>https://site.invalid/a.xml.gz</loc></sitemap></sitemapindex>",
    )
    .unwrap();
    assert_eq!(index.inspect()["kind"], "sitemapindex");
    assert!(index.diff(&inventory("[]").unwrap()).is_err());
}

#[test]
fn infer_and_extract_paths() {
    let mut urls = vec![];
    for lang in ["en", "pt-BR"] {
        for id in [
            "one/%40scope/name",
            "one/item",
            "two/org/sample/a",
            "two/thing",
        ] {
            urls.push(format!("https://site.invalid/{lang}/items/{id}"));
        }
    }
    let inv = inventory(&json!(urls).to_string()).unwrap();
    urls.reverse();
    let report = inv.routes(None).unwrap();
    assert_eq!(
        report,
        inventory(&json!(urls).to_string())
            .unwrap()
            .routes(None)
            .unwrap()
    );
    assert_eq!(
        report["routes"],
        json!([{"pattern":"/{locale}/items/{group}/{path+}","origin":"https://site.invalid","urls":8,"distinct_paths":4,"groups":{"one":2,"two":2}}])
    );
    let rows = inv.routes(Some("/en/items/{category}/{name+}")).unwrap();
    assert_eq!(rows["matched"], 4);
    assert_eq!(
        rows["rows"][0]["fields"],
        json!({"category":"one","name":"%40scope/name"})
    );
    assert_eq!(rows["rows"][2]["fields"]["name"], "org/sample/a");
    assert_eq!(
        inv.routes(Some("/en/items/{category}/{name}")).unwrap()["matched"],
        2
    );
    for bad in ["items", "/{a}/{a}", "/{a+}/end", "/{}", "/{bad", "/x?q"] {
        assert!(inv.routes(Some(bad)).is_err());
    }
}

#[test]
fn malformed_and_oversize_inventories_fail() {
    for input in [
        "<html/>",
        "<urlset>",
        "<urlset xmlns='urn:unknown'/>",
        "<urlset><url/></urlset>",
        "<urlset><url><loc/><loc/></url></urlset>",
        r#"<!DOCTYPE urlset [<!ENTITY x "abc">]><urlset/>"#,
        r#"["https://user:PRIVATE@site.invalid"]"#,
        r#"["ftp://site.invalid"]"#,
        r#"["https:foo"]"#,
    ] {
        assert!(inventory(input).is_err(), "{input}");
    }
    assert!(inventory(&json!(vec!["https://site.invalid"; 50001]).to_string()).is_err());
}

#[test]
fn cli_redacts_errors_and_accepts_root_pattern() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_cli-anything"))
            .args(["sitemap", "routes"])
            .arg(file.path())
            .args(["--pattern", "/"])
            .output()
            .unwrap()
    };
    fs::write(file.path(), r#"["https://PRIVATE@site.invalid"]"#).unwrap();
    let err = run();
    assert!(!err.status.success() && err.stdout.is_empty());
    assert!(!String::from_utf8_lossy(&err.stderr).contains("PRIVATE"));
    fs::write(file.path(), r#"["https://site.invalid/?PRIVATE"]"#).unwrap();
    let ok = run();
    assert!(ok.status.success());
    assert!(!String::from_utf8_lossy(&ok.stdout).contains("PRIVATE"));
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&ok.stdout).unwrap()["matched"],
        1
    );
}
