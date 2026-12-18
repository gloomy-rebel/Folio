//! `cargo xtask pdfium`: fetches the PDFium library Folio opens PDFs with.
//!
//! The library is a fixed build by <https://github.com/bblanchon/pdfium-binaries>.
//! Its archive must match the SHA-256 recorded here, or it is not used.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::bundle::{execute, step, target_dir, workspace_root};

const BUILD: &str = "8206";

/// Archive name, SHA-256 and library inside the archive, by platform.
const ARCHIVES: [(&str, &str, &str, &str); 5] = [
    (
        "macos",
        "pdfium-mac-univ.tgz",
        "e10ba3e47c70dbd9d16f087d132568d543d3bc8bf243136e66aa853323318bbf",
        "lib/libpdfium.dylib",
    ),
    (
        "windows-x86_64",
        "pdfium-win-x64.tgz",
        "6b24b1d1247e2471ef90042546ec8500bffc3d6948b03c367bc148e87dd45489",
        "bin/pdfium.dll",
    ),
    (
        "windows-aarch64",
        "pdfium-win-arm64.tgz",
        "3cc5480ae11832940b54d974b7f1030fb42503361ae8d9ffd235673d3c6cf93d",
        "bin/pdfium.dll",
    ),
    (
        "linux-x86_64",
        "pdfium-linux-x64.tgz",
        "d9a0530e58ba813240eb699ad47c1c699e4dd6f967941b4a76ca1e9e61f38d89",
        "lib/libpdfium.so",
    ),
    (
        "linux-aarch64",
        "pdfium-linux-arm64.tgz",
        "f45c3e58b3d1a478533ac19fd8a508e19c6bb847a98de6b320c0e51b14628971",
        "lib/libpdfium.so",
    ),
];

/// The fetched library and the folder with its licences.
#[derive(Debug)]
pub struct Pdfium {
    pub library: PathBuf,
    pub licenses: PathBuf,
}

/// Fetches and checks PDFium for this platform unless it is already there.
/// Folio and its tests find it in `target/pdfium`.
pub fn fetch() -> Result<Pdfium, String> {
    let platform = match std::env::consts::OS {
        "macos" => "macos".to_owned(),
        os => format!("{os}-{}", std::env::consts::ARCH),
    };
    let (_, archive, sha256, library) = ARCHIVES
        .iter()
        .find(|(name, ..)| *name == platform)
        .ok_or_else(|| format!("there is no PDFium build for {platform}"))?;
    let dir = target_dir(&workspace_root()).join("pdfium");
    let name = Path::new(library).file_name().unwrap_or_default();
    let found = Pdfium {
        library: dir.join(name),
        licenses: dir.join("licenses"),
    };
    let stamp = dir.join("BUILD");
    if fs::read_to_string(&stamp).is_ok_and(|s| s == *sha256) && found.library.is_file() {
        return Ok(found);
    }

    step("Fetching", &format!("PDFium {BUILD} ({archive})"));
    let io = |what: &str, e: std::io::Error| format!("{what}: {e}");
    let _ = fs::remove_dir_all(&dir);
    let unpacked = dir.join("unpacked");
    fs::create_dir_all(&unpacked).map_err(|e| io("creating target/pdfium", e))?;
    let file = dir.join(archive);
    let url = format!(
        "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F{BUILD}/{archive}"
    );
    execute(
        Command::new("curl")
            .args([
                "--fail",
                "--silent",
                "--show-error",
                "--location",
                "--retry",
                "3",
            ])
            .arg("--output")
            .arg(&file)
            .arg(&url),
    )?;
    let actual = sha256_of(&file)?;
    if actual != *sha256 {
        let _ = fs::remove_file(&file);
        return Err(format!(
            "{archive} is not the expected file (SHA-256 {actual}, expected {sha256})"
        ));
    }
    // Run inside the folder: tar on Windows reads "C:" as a host name.
    execute(
        Command::new("tar")
            .current_dir(&dir)
            .args(["-xzf", archive, "-C", "unpacked"]),
    )?;
    fs::rename(unpacked.join(library), &found.library).map_err(|e| io("placing PDFium", e))?;
    fs::rename(unpacked.join("licenses"), &found.licenses)
        .map_err(|e| io("placing PDFium's licences", e))?;
    let _ = fs::remove_dir_all(&unpacked);
    let _ = fs::remove_file(&file);
    fs::write(&stamp, sha256).map_err(|e| io("recording the PDFium build", e))?;
    Ok(found)
}

/// The SHA-256 of a file, from the tool every system comes with.
fn sha256_of(file: &Path) -> Result<String, String> {
    let mut command = if cfg!(windows) {
        let mut c = Command::new("certutil");
        c.arg("-hashfile").arg(file).arg("SHA256");
        c
    } else if cfg!(target_os = "macos") {
        let mut c = Command::new("shasum");
        c.args(["-a", "256"]).arg(file);
        c
    } else {
        let mut c = Command::new("sha256sum");
        c.arg(file);
        c
    };
    let output = command
        .output()
        .map_err(|e| format!("computing a SHA-256: {e}"))?;
    digest_in(&String::from_utf8_lossy(&output.stdout))
        .ok_or_else(|| "the SHA-256 could not be computed".to_owned())
}

/// The first 64-digit hexadecimal number in a tool's output.
fn digest_in(output: &str) -> Option<String> {
    output
        .split_whitespace()
        .find(|w| w.len() == 64 && w.chars().all(|c| c.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_digests_from_every_tool() {
        let hash = ARCHIVES[0].2;
        assert_eq!(digest_in(&format!("{hash}  x.tgz")).as_deref(), Some(hash));
        let windows = format!(
            "SHA256 hash of x.tgz:\r\n{}\r\nCertUtil: ok",
            hash.to_uppercase()
        );
        assert_eq!(digest_in(&windows).as_deref(), Some(hash));
        assert_eq!(digest_in("no such file"), None);
    }

    #[test]
    fn digests_are_complete() {
        for (platform, _, sha256, _) in ARCHIVES {
            assert_eq!(digest_in(sha256).as_deref(), Some(sha256), "{platform}");
        }
    }
}
