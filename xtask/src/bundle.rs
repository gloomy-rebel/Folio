//! `cargo xtask bundle`: builds `Folio.app` for macOS.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use resvg::{tiny_skia, usvg};

use crate::{icns, pdfium, plist};

pub const NAME: &str = "Folio";
pub const IDENTIFIER: &str = "io.github.gloomyrebel.folio";
/// The Cargo binary.
pub const EXECUTABLE: &str = "folio";
/// The executable's name inside the bundle. macOS titles the app menu
/// ("About Folio", "Quit Folio") after it, so it is capitalised.
pub const BUNDLE_EXECUTABLE: &str = NAME;
pub const MINIMUM_SYSTEM: &str = "12.0";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const COPYRIGHT: &str = "© 2026 Gloomy Rebel · MIT License";
const TARGETS: [&str; 2] = ["aarch64-apple-darwin", "x86_64-apple-darwin"];

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub universal: bool,
    pub sign: Option<String>,
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Self, String> {
        let mut options = Self::default();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--universal" => options.universal = true,
                "--sign" => {
                    let identity = args.next().ok_or("--sign needs an identity")?;
                    options.sign = Some(identity.clone());
                }
                other => return Err(format!("unknown option `{other}` for bundle")),
            }
        }
        Ok(options)
    }
}

pub fn run(options: &Options) -> Result<(), String> {
    if !cfg!(target_os = "macos") {
        return Err("bundling Folio.app needs macOS (it uses lipo and codesign)".into());
    }
    let root = workspace_root();
    let target = target_dir(&root);
    let pdfium = pdfium::fetch()?;
    let out = target.join("bundle").join("macos");
    fs::create_dir_all(&out).map_err(|e| format!("creating {}: {e}", out.display()))?;

    let binary = if options.universal {
        let mut slices = Vec::new();
        for triple in TARGETS {
            build(&root, Some(triple))?;
            slices.push(target.join(triple).join("release").join(EXECUTABLE));
        }
        let joined = out.join(format!("{EXECUTABLE}-universal"));
        let mut lipo = Command::new("lipo");
        lipo.arg("-create")
            .arg("-output")
            .arg(&joined)
            .args(&slices);
        execute(&mut lipo)?;
        joined
    } else {
        build(&root, None)?;
        target.join("release").join(EXECUTABLE)
    };

    step("Drawing", "app icon");
    let icon = icon(&root.join("assets").join("logo.svg"))?;
    let license = fs::read(root.join("LICENSE")).map_err(|e| format!("reading LICENSE: {e}"))?;
    let info = plist::Info {
        name: NAME,
        identifier: IDENTIFIER,
        executable: BUNDLE_EXECUTABLE,
        icon: NAME,
        version: VERSION,
        minimum_system: MINIMUM_SYSTEM,
        copyright: COPYRIGHT,
    };
    let app = assemble(&out, &binary, &icon, &info, &license)?;
    let library = add_pdfium(&app, &pdfium, options.universal)?;
    let licenses = app.join("Contents/Resources/Licenses");
    fs::copy(
        root.join("assets/licenses/opus.txt"),
        licenses.join("opus.txt"),
    )
    .map_err(|e| format!("copying the Opus licence: {e}"))?;

    step("Signing", options.sign.as_deref().unwrap_or("ad-hoc"));
    // Inside out: the library first, as the app's signature covers it.
    for path in [&library, &app] {
        let mut codesign = Command::new("codesign");
        codesign.arg("--force");
        match &options.sign {
            Some(identity) => {
                codesign.args(["--options", "runtime", "--timestamp", "--sign", identity])
            }
            None => codesign.args(["--sign", "-"]),
        };
        execute(codesign.arg(path))?;
    }
    execute(
        Command::new("codesign")
            .args(["--verify", "--strict", "--deep"])
            .arg(&app),
    )?;
    execute(
        Command::new("plutil")
            .arg("-lint")
            .arg("-s")
            .arg(app.join("Contents/Info.plist")),
    )?;

    let archs = Command::new("lipo")
        .arg("-archs")
        .arg(app.join("Contents/MacOS").join(BUNDLE_EXECUTABLE))
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default();
    step(
        "Finished",
        &format!("{} {VERSION} ({archs})", app.display()),
    );
    Ok(())
}

/// Lays out `{out}/Folio.app`, replacing any earlier bundle.
pub fn assemble(
    out: &Path,
    binary: &Path,
    icon: &[u8],
    info: &plist::Info<'_>,
    license: &[u8],
) -> Result<PathBuf, String> {
    let app = out.join(format!("{}.app", info.name));
    let io = |what: &str, e: std::io::Error| format!("{what}: {e}");
    if app.exists() {
        fs::remove_dir_all(&app).map_err(|e| io("removing the old bundle", e))?;
    }
    let contents = app.join("Contents");
    let macos = contents.join("MacOS");
    let resources = contents.join("Resources");
    fs::create_dir_all(&macos).map_err(|e| io("creating Contents/MacOS", e))?;
    fs::create_dir_all(&resources).map_err(|e| io("creating Contents/Resources", e))?;

    let executable = macos.join(info.executable);
    fs::copy(binary, &executable).map_err(|e| io(&format!("copying {}", binary.display()), e))?;
    make_executable(&executable)?;
    fs::write(resources.join(format!("{}.icns", info.icon)), icon)
        .map_err(|e| io("writing the icon", e))?;
    fs::write(resources.join("LICENSE"), license).map_err(|e| io("writing LICENSE", e))?;
    fs::write(contents.join("Info.plist"), plist::render(info))
        .map_err(|e| io("writing Info.plist", e))?;
    fs::write(contents.join("PkgInfo"), "APPL????").map_err(|e| io("writing PkgInfo", e))?;
    Ok(app)
}

/// Adds the PDFium library and its licences to the bundle, for this Mac's processor
/// only unless the app is universal.
fn add_pdfium(app: &Path, pdfium: &pdfium::Pdfium, universal: bool) -> Result<PathBuf, String> {
    let io = |what: &str, e: std::io::Error| format!("{what}: {e}");
    let frameworks = app.join("Contents/Frameworks");
    fs::create_dir_all(&frameworks).map_err(|e| io("creating Contents/Frameworks", e))?;
    let library = frameworks.join(pdfium.library.file_name().unwrap_or_default());
    if universal {
        fs::copy(&pdfium.library, &library).map_err(|e| io("copying PDFium", e))?;
    } else {
        let arch = if cfg!(target_arch = "aarch64") {
            "arm64"
        } else {
            "x86_64"
        };
        execute(
            Command::new("lipo")
                .arg(&pdfium.library)
                .args(["-thin", arch, "-output"])
                .arg(&library),
        )?;
    }
    let licenses = app.join("Contents/Resources/Licenses/PDFium");
    fs::create_dir_all(&licenses).map_err(|e| io("creating the licences folder", e))?;
    for entry in fs::read_dir(&pdfium.licenses).map_err(|e| io("reading licences", e))? {
        let path = entry.map_err(|e| io("reading licences", e))?.path();
        fs::copy(&path, licenses.join(path.file_name().unwrap_or_default()))
            .map_err(|e| io("copying a licence", e))?;
    }
    Ok(library)
}

/// Draws the logo at every icon size and packs it into an `.icns` file.
fn icon(svg: &Path) -> Result<Vec<u8>, String> {
    let data = fs::read(svg).map_err(|e| format!("reading {}: {e}", svg.display()))?;
    let tree = usvg::Tree::from_data(&data, &usvg::Options::default())
        .map_err(|e| format!("parsing {}: {e}", svg.display()))?;
    icns::build(|size| render(&tree, size))
}

fn render(tree: &usvg::Tree, size: u32) -> Result<Vec<u8>, String> {
    let mut pixmap = tiny_skia::Pixmap::new(size, size).ok_or("icon size must not be zero")?;
    let scale = size as f32 / tree.size().width().max(tree.size().height());
    resvg::render(
        tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    pixmap
        .encode_png()
        .map_err(|e| format!("encoding a {size}px icon: {e}"))
}

fn build(root: &Path, triple: Option<&str>) -> Result<(), String> {
    step(
        "Building",
        &format!("{EXECUTABLE} {VERSION} ({})", triple.unwrap_or("host")),
    );
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = Command::new(cargo);
    // Plays Opus audiobooks; the library for it is built with CMake.
    command.env("CMAKE", cmake()?);
    command
        .current_dir(root)
        .env("MACOSX_DEPLOYMENT_TARGET", MINIMUM_SYSTEM)
        .args([
            "build",
            "--features",
            "folio-app/opus",
            "--release",
            "--package",
            "folio-app",
            "--bin",
            EXECUTABLE,
        ]);
    if let Some(triple) = triple {
        command.args(["--target", triple]);
    }
    execute(&mut command)
}

/// Finds `CMake`: on the path, as `CMAKE` says, or where its installer puts it.
fn cmake() -> Result<PathBuf, String> {
    let named = std::env::var_os("CMAKE").map(PathBuf::from);
    named
        .into_iter()
        .chain([
            PathBuf::from("cmake"),
            PathBuf::from("/Applications/CMake.app/Contents/bin/cmake"),
        ])
        .find(|cmake| {
            Command::new(cmake)
                .arg("--version")
                .output()
                .is_ok_and(|output| output.status.success())
        })
        .ok_or_else(|| {
            "CMake is needed to build the Opus decoder. Install it from https://cmake.org \
             or with `brew install cmake`."
                .into()
        })
}

pub fn execute(command: &mut Command) -> Result<(), String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let status = command
        .status()
        .map_err(|e| format!("running {program}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{program} failed ({status})"))
    }
}

pub fn step(verb: &str, what: &str) {
    eprintln!("{verb:>12} {what}");
}

/// Cargo's build folder.
pub fn target_dir(root: &Path) -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from)
}

pub fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives inside the workspace")
        .to_path_buf()
}

#[cfg(unix)]
fn make_executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
        .map_err(|e| format!("chmod {}: {e}", path.display()))
}

#[cfg(not(unix))]
fn make_executable(_: &Path) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn parses_options() {
        assert_eq!(Options::parse(&[]).unwrap(), Options::default());
        let options = Options::parse(&args(&[
            "--universal",
            "--sign",
            "Developer ID Application: X",
        ]))
        .unwrap();
        assert!(options.universal);
        assert_eq!(options.sign.as_deref(), Some("Developer ID Application: X"));
        assert!(Options::parse(&args(&["--sign"])).is_err());
        assert!(Options::parse(&args(&["--dmg"])).is_err());
    }

    #[test]
    fn version_matches_the_workspace() {
        let manifest = fs::read_to_string(workspace_root().join("Cargo.toml")).unwrap();
        assert!(manifest.contains(&format!("version = \"{VERSION}\"")));
    }

    #[test]
    fn lays_out_the_bundle() {
        let dir = tempfile::tempdir().unwrap();
        let binary = dir.path().join("folio-bin");
        fs::write(&binary, b"binary").unwrap();
        let info = crate::plist::tests::sample();

        // Twice: a second run replaces the first bundle cleanly.
        fs::create_dir_all(dir.path().join("Folio.app/Contents/stale")).unwrap();
        assemble(dir.path(), &binary, b"icon", &info, b"MIT").unwrap();
        let app = assemble(dir.path(), &binary, b"icon", &info, b"MIT").unwrap();

        assert_eq!(app, dir.path().join("Folio.app"));
        let contents = app.join("Contents");
        assert_eq!(fs::read(contents.join("MacOS/Folio")).unwrap(), b"binary");
        assert_eq!(
            fs::read(contents.join("Resources/Folio.icns")).unwrap(),
            b"icon"
        );
        assert_eq!(
            fs::read(contents.join("Resources/LICENSE")).unwrap(),
            b"MIT"
        );
        assert_eq!(
            fs::read_to_string(contents.join("PkgInfo")).unwrap(),
            "APPL????"
        );
        assert!(
            fs::read_to_string(contents.join("Info.plist"))
                .unwrap()
                .contains("io.github.gloomyrebel.folio")
        );
        assert!(!contents.join("stale").exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(contents.join("MacOS/Folio"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o755);
        }
    }

    #[test]
    fn draws_the_logo_at_every_size() {
        let file = icon(&workspace_root().join("assets/logo.svg")).unwrap();
        assert_eq!(&file[..4], b"icns");
        let png = render(
            &usvg::Tree::from_data(
                &fs::read(workspace_root().join("assets/logo.svg")).unwrap(),
                &usvg::Options::default(),
            )
            .unwrap(),
            64,
        )
        .unwrap();
        assert_eq!(&png[1..4], b"PNG");
        // Width and height live at bytes 16..24 of the IHDR chunk.
        assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 64);
        assert_eq!(u32::from_be_bytes(png[20..24].try_into().unwrap()), 64);
    }
}
