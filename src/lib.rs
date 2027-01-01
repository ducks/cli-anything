pub mod auth;
mod capture;
pub mod endpoint;
pub mod har;
pub mod sitemap;
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("name must be a lowercase kebab-case stem, 1–40 characters; omit -cli/-api")]
    Name,
    #[error("destination already exists; no files were changed")]
    Exists,
    #[error("could not create project files; parent directory must exist and be writable")]
    Files,
    #[error(
        "Cargo could not create the lockfile; install stable Rust and allow dependency resolution, or populate the cache for --offline"
    )]
    Cargo,
    #[error("generated source formatting failed. Install rustfmt and retry")]
    Format,
}
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 40
        && name.as_bytes()[0].is_ascii_lowercase()
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        && !name.ends_with('-')
        && !name.contains("--")
        && !name.ends_with("-cli")
        && !name.ends_with("-api")
}
fn render(text: &str, name: &str) -> String {
    text.replace("__PROJECT__", name)
        .replace("__CRATE__", &name.replace('-', "_"))
}

/// Never contacts the target service. Cargo may resolve dependencies unless offline.
/// Refuses existing destinations, including empty directories and dangling symlinks.
pub fn init(name: &str, destination: &Path, offline: bool) -> Result<(), Error> {
    generate(name, destination, offline, None)
}
pub fn generate(
    name: &str,
    destination: &Path,
    offline: bool,
    har: Option<&har::Generated>,
) -> Result<(), Error> {
    staged(name, destination, offline, |root| match har {
        Some(adapter) => adapter.install(root, name),
        None => Ok(()),
    })
}

fn staged(
    name: &str,
    destination: &Path,
    offline: bool,
    install_adapter: impl FnOnce(&Path) -> Result<(), Error>,
) -> Result<(), Error> {
    if !valid_name(name) {
        return Err(Error::Name);
    }
    if fs::symlink_metadata(destination).is_ok() {
        return Err(Error::Exists);
    }
    let parent = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let parent = fs::canonicalize(parent).map_err(|_| Error::Files)?;
    let leaf = destination.file_name().ok_or(Error::Files)?;
    let destination = parent.join(leaf);
    let staging = tempfile::Builder::new()
        .prefix(".cli-anything-")
        .tempdir_in(&parent)
        .map_err(|_| Error::Files)?;
    for (path, contents) in FILES {
        let path = staging.path().join(render(path, name));
        fs::create_dir_all(path.parent().ok_or(Error::Files)?).map_err(|_| Error::Files)?;
        fs::write(path, render(contents, name)).map_err(|_| Error::Files)?;
    }
    install_adapter(staging.path())?;
    let mut cargo = Command::new("cargo");
    cargo
        .args(["generate-lockfile", "--manifest-path"])
        .arg(staging.path().join("Cargo.toml"));
    if offline {
        cargo.arg("--offline");
    }
    let status = cargo
        .current_dir(staging.path())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| Error::Cargo)?;
    if !status.success() {
        return Err(Error::Cargo);
    }
    // Atomically claim the destination; no rename-over-existing-directory behavior.
    fs::create_dir(&destination).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            Error::Exists
        } else {
            Error::Files
        }
    })?;
    let install = (|| {
        for entry in fs::read_dir(staging.path()).map_err(|_| Error::Files)? {
            let entry = entry.map_err(|_| Error::Files)?;
            fs::rename(entry.path(), destination.join(entry.file_name()))
                .map_err(|_| Error::Files)?;
        }
        Ok(())
    })();
    if install.is_err() {
        let _ = fs::remove_dir_all(&destination);
    }
    install
}

macro_rules! template {
    ($path:literal) => {
        include_str!(concat!("../templates/rust/", $path))
    };
}
const FILES: &[(&str, &str)] = &[
    ("Cargo.toml", template!("Cargo.toml")),
    (".gitignore", template!("gitignore")),
    ("flake.nix", template!("flake.nix")),
    ("flake.lock", template!("flake.lock")),
    ("LICENSE", template!("LICENSE")),
    ("README.md", template!("README.md")),
    ("AGENTS.md", template!("AGENTS.md")),
    ("docs/api.md", template!("docs/api.md")),
    ("docs/architecture.md", template!("docs/architecture.md")),
    (
        "crates/__PROJECT__-api/Cargo.toml",
        template!("crates/api/Cargo.toml"),
    ),
    (
        "crates/__PROJECT__-api/src/lib.rs",
        template!("crates/api/src/lib.rs"),
    ),
    (
        "crates/__PROJECT__-cli/Cargo.toml",
        template!("crates/cli/Cargo.toml"),
    ),
    (
        "crates/__PROJECT__-cli/src/main.rs",
        template!("crates/cli/src/main.rs"),
    ),
    (
        "crates/__PROJECT__-cli/src/credentials.rs",
        template!("crates/cli/src/credentials.rs"),
    ),
    (
        "crates/__PROJECT__-cli/src/output.rs",
        template!("crates/cli/src/output.rs"),
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_cannot_inject_paths_code_or_crate_names() {
        for name in [
            "", "../bad", "a/b", "A", "0abc", "a_thing", "a--b", "bad-", "a\"b", "foo-cli",
            "foo-api",
        ] {
            assert!(!valid_name(name), "{name}");
        }
        for name in ["acme", "my-service", "type", "a1"] {
            assert!(valid_name(name));
        }
        assert_eq!(
            render("__CRATE___api __PROJECT__", "my-service"),
            "my_service_api my-service"
        );
    }
    #[test]
    fn existing_destination_is_untouched() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("keep"), "original").unwrap();
        assert!(matches!(init("acme", tmp.path(), true), Err(Error::Exists)));
        assert_eq!(
            fs::read_to_string(tmp.path().join("keep")).unwrap(),
            "original"
        );
    }
    #[cfg(unix)]
    #[test]
    fn dangling_symlink_is_not_followed() {
        let tmp = tempfile::tempdir().unwrap();
        let link = tmp.path().join("link");
        std::os::unix::fs::symlink(tmp.path().join("missing"), &link).unwrap();
        assert!(matches!(init("acme", &link, true), Err(Error::Exists)));
    }
}
