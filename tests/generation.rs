use std::{fs, process::Command};

// Stub only Cargo resolution here. The separate smoke test resolves and builds
// a real independent workspace, without making ordinary unit tests use a cache.
#[cfg(unix)]
#[test]
fn generation_is_self_contained_and_resolution_failure_leaves_no_project() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let bin = tmp.path().join("bin");
    fs::create_dir(&bin).unwrap();
    let cargo = bin.join("cargo");
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
    fs::write(
        &cargo,
        format!("#!{shell}\nprintf '# synthetic test lock\\n' > Cargo.lock\n"),
    )
    .unwrap();
    fs::set_permissions(&cargo, fs::Permissions::from_mode(0o700)).unwrap();
    let destination = tmp.path().join("with spaces");
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_cli-anything"))
            .args(["init", "my-service", "--offline", "--path"])
            .arg(&destination)
            .env("PATH", &bin)
            .output()
            .unwrap()
    };
    let result = run();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let code = fs::read_to_string(destination.join("crates/my-service-cli/src/main.rs")).unwrap();
    assert!(code.contains("my_service_api::API_ORIGIN"));
    assert!(!code.contains("__PROJECT__"));
    assert!(destination.join("Cargo.lock").is_file());
    assert!(destination.join("flake.lock").is_file());
    assert!(!run().status.success());
    fs::remove_dir_all(&destination).unwrap();
    fs::write(&cargo, format!("#!{shell}\nexit 1\n")).unwrap();
    assert!(!run().status.success());
    assert!(!destination.exists());
    assert!(!fs::read_dir(tmp.path()).unwrap().any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".cli-anything-")
    }));
}
