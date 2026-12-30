//! Guards release metadata against drift between manifests, the changelog,
//! and the `--version` output (which shares `CARGO_PKG_VERSION`).

use std::path::PathBuf;

fn workspace_file(name: &str) -> String {
    // This test target lives at `<root>/crates/izar-app/tests`, so two parents
    // up is the workspace root.
    let mut root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    root.pop();
    root.pop();
    std::fs::read_to_string(root.join(name))
        .unwrap_or_else(|_| panic!("workspace file {name} must be readable"))
}

fn manifest_version(path: &str) -> String {
    workspace_file(path)
        .lines()
        .find_map(|line| {
            let stripped = line.trim();
            stripped
                .strip_prefix("version = \"")
                .and_then(|rest| rest.strip_suffix('"'))
                .map(str::to_owned)
        })
        .unwrap_or_else(|| panic!("{path} must declare a version"))
}

#[test]
fn workspace_versions_changelog_and_binary_agree() {
    let version = env!("CARGO_PKG_VERSION");
    for member in [
        "crates/izar-app/Cargo.toml",
        "crates/izar-config/Cargo.toml",
        "crates/izar-core/Cargo.toml",
        "crates/izar-pty/Cargo.toml",
        "crates/izar-render/Cargo.toml",
        "crates/izar-text/Cargo.toml",
    ] {
        assert_eq!(
            manifest_version(member),
            version,
            "{member} drifted from {version}"
        );
    }
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_izar"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap().trim(),
        format!("izar {version}")
    );

    let changelog = workspace_file("CHANGELOG.md");
    let mut headings = std::collections::HashSet::new();
    for heading in changelog
        .lines()
        .filter_map(|line| line.strip_prefix("## ["))
    {
        let (label, _) = heading.split_once(']').expect("unclosed version heading");
        assert!(
            headings.insert(label),
            "duplicate changelog entry for {label}"
        );
    }
    assert!(
        headings.contains(version),
        "CHANGELOG must contain an entry for version {version}"
    );
    let readme = workspace_file("README.md");
    assert!(
        readme.contains(version),
        "README must reference the current version {version}"
    );
}
