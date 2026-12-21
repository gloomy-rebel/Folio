//! Dictionaries added to Folio: `StarDict` files copied into a folder of their own
//! inside the library folder, from an `.ifo` file, a folder, or a `.zip` or
//! `.tar.gz` archive.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;
use folio_formats::stardict::Dictionary;

use crate::paths::AppPaths;

/// The files of a `StarDict` dictionary, by their endings.
const PARTS: [&str; 6] = ["ifo", "idx", "idx.gz", "dict", "dict.dz", "syn"];
/// Largest file taken from an archive.
const MAX_FILE: u64 = 2 * 1024 * 1024 * 1024;

/// A dictionary in Folio's library folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    /// Its folder's name, which settings refer to.
    pub folder: String,
    /// Its `.ifo` file.
    pub ifo: PathBuf,
}

/// The dictionary in a folder of the dictionaries folder, if it is there.
pub fn find(folder: &str, paths: &AppPaths) -> Option<Installed> {
    let dir = paths.dictionaries_dir().join(folder);
    let ifo = std::fs::read_dir(&dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| has_ending(p, "ifo"))?;
    Some(Installed {
        folder: folder.to_owned(),
        ifo,
    })
}

/// Adds the dictionaries in `source` and returns their folders, in the order found.
///
/// # Errors
/// Explains in a sentence why nothing could be added.
pub fn install(source: &Path, paths: &AppPaths) -> Result<Vec<String>, String> {
    let name = source
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let ends = |ending: &str| {
        name.rsplit_once(ending)
            .is_some_and(|(_, rest)| rest.is_empty())
    };
    let unpacked = Unpacked::new(paths).map_err(|e| e.to_string())?;
    let from = if source.is_dir() {
        source.to_owned()
    } else if ends(".zip") {
        unzip(source, unpacked.path())
            .map_err(|e| format!("The archive could not be read ({e})."))?;
        unpacked.path().to_owned()
    } else if ends(".tar.gz") || ends(".tgz") {
        untar(
            GzDecoder::new(File::open(source).map_err(|e| e.to_string())?),
            unpacked.path(),
        )
        .map_err(|e| format!("The archive could not be read ({e})."))?;
        unpacked.path().to_owned()
    } else if ends(".tar") {
        untar(
            File::open(source).map_err(|e| e.to_string())?,
            unpacked.path(),
        )
        .map_err(|e| format!("The archive could not be read ({e})."))?;
        unpacked.path().to_owned()
    } else if has_ending(source, "ifo") {
        source.parent().map(Path::to_path_buf).unwrap_or_default()
    } else if ends(".tar.bz2") || ends(".tar.xz") || ends(".7z") {
        return Err(
            "Folio can't open this kind of archive. Unpack it first, then add its .ifo file."
                .into(),
        );
    } else {
        return Err("Choose a StarDict dictionary: its .ifo file, its folder, or a .zip or .tar.gz archive.".into());
    };
    let ifos: Vec<PathBuf> = if has_ending(source, "ifo") {
        vec![source.to_owned()]
    } else {
        let mut found = Vec::new();
        collect_ifos(&from, 0, &mut found);
        found.sort();
        found
    };
    if ifos.is_empty() {
        return Err("No StarDict dictionary was found there (it has no .ifo file).".into());
    }
    let mut added = Vec::new();
    let mut last_error = String::new();
    for ifo in ifos {
        match install_one(&ifo, paths) {
            Ok(folder) => added.push(folder),
            Err(error) => last_error = error,
        }
    }
    if added.is_empty() {
        return Err(last_error);
    }
    Ok(added)
}

fn install_one(ifo: &Path, paths: &AppPaths) -> Result<String, String> {
    let dictionary =
        Dictionary::open(ifo).map_err(|e| format!("This dictionary can't be used: {e}."))?;
    let dir = paths.dictionaries_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let slug: String = dictionary
        .name
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let slug = if slug.is_empty() {
        "dictionary".to_owned()
    } else {
        slug
    };
    let folder = (1..10_000)
        .map(|n| {
            if n == 1 {
                slug.clone()
            } else {
                format!("{slug}-{n}")
            }
        })
        .find(|f| !dir.join(f).exists())
        .unwrap_or(slug);
    let target = dir.join(&folder);
    std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    let stem = ifo.with_extension("");
    let copied = PARTS.iter().try_for_each(|part| {
        let from = PathBuf::from(format!("{}.{part}", stem.display()));
        if from.is_file() {
            std::fs::copy(&from, target.join(format!("dictionary.{part}")))?;
        }
        Ok::<_, std::io::Error>(())
    });
    if let Err(error) = copied.and_then(|()| {
        Dictionary::open(&target.join("dictionary.ifo"))
            .map(drop)
            .map_err(std::io::Error::other)
    }) {
        let _ = std::fs::remove_dir_all(&target);
        return Err(format!("The dictionary could not be copied ({error})."));
    }
    Ok(folder)
}

/// A folder for unpacking an archive, removed when done.
struct Unpacked(PathBuf);

impl Unpacked {
    fn new(paths: &AppPaths) -> std::io::Result<Self> {
        let dir = paths
            .data_dir
            .join(format!("dictionary-unpacking-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir)?;
        Ok(Self(dir))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Unpacked {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Removes a dictionary's folder.
pub fn remove(folder: &str, paths: &AppPaths) {
    if folder.is_empty() || folder.contains(['/', '\\']) || folder.starts_with('.') {
        return;
    }
    let dir = paths.dictionaries_dir().join(folder);
    if let Err(error) = std::fs::remove_dir_all(&dir) {
        tracing::warn!(%error, dir = %dir.display(), "could not remove a dictionary");
    }
}

fn has_ending(path: &Path, ending: &str) -> bool {
    path.file_name().is_some_and(|n| {
        n.to_string_lossy()
            .to_lowercase()
            .ends_with(&format!(".{ending}"))
    })
}

fn collect_ifos(dir: &Path, depth: usize, found: &mut Vec<PathBuf>) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            collect_ifos(&path, depth + 1, found);
        } else if has_ending(&path, "ifo") {
            found.push(path);
        }
    }
}

/// The file name to unpack an archive entry to, if it is part of a dictionary.
/// Folders are kept apart by flattening their names, and never left.
fn unpacked_name(name: &str) -> Option<String> {
    let lower = name.to_lowercase();
    if !PARTS
        .iter()
        .any(|part| lower.ends_with(&format!(".{part}")))
    {
        return None;
    }
    let parts: Vec<&str> = name
        .split(['/', '\\'])
        .filter(|p| !p.is_empty() && *p != "." && *p != "..")
        .collect();
    (!parts.is_empty()).then(|| parts.join("__"))
}

fn unzip(source: &Path, into: &Path) -> std::io::Result<()> {
    let mut zip = zip::ZipArchive::new(File::open(source)?).map_err(std::io::Error::other)?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(std::io::Error::other)?;
        let Some(name) = entry.name().ok().and_then(|n| unpacked_name(&n)) else {
            continue;
        };
        if entry.is_dir() || entry.size() > MAX_FILE {
            continue;
        }
        let mut out = File::create(into.join(name))?;
        std::io::copy(&mut (&mut entry).take(MAX_FILE), &mut out)?;
    }
    Ok(())
}

/// Unpacks the dictionary files of a tar archive.
fn untar(mut reader: impl Read, into: &Path) -> std::io::Result<()> {
    let mut header = [0u8; 512];
    let mut long_name: Option<String> = None;
    loop {
        if reader.read_exact(&mut header).is_err() || header.iter().all(|b| *b == 0) {
            return Ok(());
        }
        let text = |range: std::ops::Range<usize>| {
            let field = &header[range];
            let end = field.iter().position(|b| *b == 0).unwrap_or(field.len());
            String::from_utf8_lossy(&field[..end]).into_owned()
        };
        let size = u64::from_str_radix(text(124..136).trim(), 8).unwrap_or(0);
        let kind = header[156];
        let name = long_name.take().unwrap_or_else(|| {
            let (prefix, name) = (text(345..500), text(0..100));
            if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            }
        });
        let padded = size.div_ceil(512) * 512;
        let mut data = (&mut reader).take(padded);
        match kind {
            b'L' => {
                let mut bytes = Vec::new();
                (&mut data).take(size.min(4096)).read_to_end(&mut bytes)?;
                let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
                long_name = Some(String::from_utf8_lossy(&bytes[..end]).into_owned());
            }
            b'0' | 0 if size <= MAX_FILE => {
                if let Some(name) = unpacked_name(&name) {
                    let mut out = File::create(into.join(name))?;
                    std::io::copy(&mut (&mut data).take(size), &mut out)?;
                }
            }
            _ => {}
        }
        std::io::copy(&mut data, &mut std::io::sink())?;
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn dictionary(dir: &Path, name: &str) -> PathBuf {
        let index = [
            b"pond\0".as_slice(),
            &0u32.to_be_bytes(),
            &5u32.to_be_bytes(),
        ]
        .concat();
        std::fs::write(dir.join(format!("{name}.idx")), index).unwrap();
        std::fs::write(dir.join(format!("{name}.dict")), b"Water").unwrap();
        let ifo = dir.join(format!("{name}.ifo"));
        std::fs::write(
            &ifo,
            format!(
                "StarDict's dict ifo file\nversion=2.4.2\nbookname={name}\nsametypesequence=m\n"
            ),
        )
        .unwrap();
        ifo
    }

    fn define(paths: &AppPaths, folder: &str) -> String {
        let installed = find(folder, paths).unwrap();
        Dictionary::open(&installed.ifo).unwrap().define("pond")[0]
            .text
            .clone()
    }

    #[test]
    fn dictionaries_are_added_from_files_folders_and_archives() {
        let src = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        let paths = AppPaths::rooted(root.path());
        paths.ensure().unwrap();

        let ifo = dictionary(src.path(), "Plain English");
        assert_eq!(install(&ifo, &paths).unwrap(), ["Plain-English"]);
        assert_eq!(install(src.path(), &paths).unwrap(), ["Plain-English-2"]);
        assert_eq!(define(&paths, "Plain-English"), "Water");

        let zip_path = src.path().join("dict.zip");
        let mut zip = zip::ZipWriter::new(File::create(&zip_path).unwrap());
        for ext in ["ifo", "idx", "dict"] {
            zip.start_file(
                format!("../stardict-pond/Plain English.{ext}"),
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(&std::fs::read(src.path().join(format!("Plain English.{ext}"))).unwrap())
                .unwrap();
        }
        zip.finish().unwrap();
        assert_eq!(install(&zip_path, &paths).unwrap(), ["Plain-English-3"]);

        let mut tar = Vec::new();
        for ext in ["ifo", "idx", "dict"] {
            let data = std::fs::read(src.path().join(format!("Plain English.{ext}"))).unwrap();
            let mut header = [0u8; 512];
            let name = format!("pond/Plain English.{ext}");
            header[..name.len()].copy_from_slice(name.as_bytes());
            let size = format!("{:011o}\0", data.len());
            header[124..136].copy_from_slice(size.as_bytes());
            header[156] = b'0';
            tar.extend_from_slice(&header);
            tar.extend_from_slice(&data);
            tar.resize(tar.len().div_ceil(512) * 512, 0);
        }
        tar.extend_from_slice(&[0; 1024]);
        let tgz = src.path().join("dict.tar.gz");
        let mut gz =
            flate2::write::GzEncoder::new(File::create(&tgz).unwrap(), flate2::Compression::fast());
        gz.write_all(&tar).unwrap();
        gz.finish().unwrap();
        assert_eq!(install(&tgz, &paths).unwrap(), ["Plain-English-4"]);
        assert_eq!(define(&paths, "Plain-English-4"), "Water");

        remove("Plain-English-2", &paths);
        assert!(find("Plain-English-2", &paths).is_none());
        remove("..", &paths);
        assert!(paths.dictionaries_dir().exists());
        // Nothing unpacked is left behind.
        let leftovers = std::fs::read_dir(&paths.data_dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().starts_with("dictionary"))
            .count();
        assert_eq!(leftovers, 0);
    }

    #[test]
    fn unusable_sources_say_why() {
        let src = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        let paths = AppPaths::rooted(root.path());
        paths.ensure().unwrap();
        let empty = src.path().join("empty");
        std::fs::create_dir(&empty).unwrap();
        assert!(install(&empty, &paths).unwrap_err().contains("no .ifo"));
        let bz = src.path().join("dict.tar.bz2");
        std::fs::write(&bz, b"x").unwrap();
        assert!(
            install(&bz, &paths)
                .unwrap_err()
                .contains("Unpack it first")
        );
        let ifo = dictionary(src.path(), "Broken");
        std::fs::remove_file(src.path().join("Broken.idx")).unwrap();
        assert!(install(&ifo, &paths).unwrap_err().contains("can't be used"));
        assert!(!paths.dictionaries_dir().join("Broken").exists());
    }
}
