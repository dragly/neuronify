use std::path::Path;
use std::process::Command;

const ICON: &str = "../neuronify-core/assets/windows.ico";

fn main() {
    println!("cargo::rerun-if-changed={ICON}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_icon();
    }
    name_untagged_commit();
}

#[cfg(windows)]
fn embed_icon() {
    winresource::WindowsResource::new()
        .set_icon(ICON)
        .set("ProductName", "Neuronify")
        .set("FileDescription", "Neuronify")
        .compile()
        .expect("the Windows resource compiler should embed the icon");
}

#[cfg(not(windows))]
fn embed_icon() {}

fn name_untagged_commit() {
    for path in ["HEAD", "logs/HEAD", "refs/tags"] {
        if let Some(path) = git(&["rev-parse", "--path-format=absolute", "--git-path", path]) {
            if Path::new(&path).exists() {
                println!("cargo::rerun-if-changed={path}");
            }
        }
    }
    let Some(commit) = git(&["rev-parse", "HEAD"]) else {
        return;
    };
    let tag = format!("refs/tags/v{}^{{commit}}", env!("CARGO_PKG_VERSION"));
    let tagged = git(&["rev-parse", "--verify", "--quiet", &tag]);
    if tagged.as_ref() != Some(&commit) {
        println!("cargo::rustc-env=NEURONIFY_COMMIT={commit}");
    }
}

fn git(arguments: &[&str]) -> Option<String> {
    let output = Command::new("git").args(arguments).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    Some(text.trim().to_owned())
}
