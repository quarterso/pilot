//! `pilot --version` names the commit it was built from, as the other apps do: the room hands on no program without it.
use std::process::Command;

#[test]
fn the_version_names_the_build() {
    let out = Command::new(env!("CARGO_BIN_EXE_pilot")).arg("--version").output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let said = String::from_utf8(out.stdout).unwrap();
    let commit = option_env!("QUARTER_COMMIT").unwrap_or("unknown");
    assert_eq!(said.trim(), format!("pilot {} ({commit})", env!("CARGO_PKG_VERSION")));
}
