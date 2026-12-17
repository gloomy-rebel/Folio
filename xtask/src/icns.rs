//! Apple icon (`.icns`) files: a header followed by one PNG per size.

/// Every icon size macOS asks for, as (`OSType`, pixel size).
///
/// `ic11`–`ic14` and `ic10` are the Retina (@2x) variants of the size below them.
pub const ENTRIES: [(&[u8; 4], u32); 10] = [
    (b"icp4", 16),
    (b"ic11", 32),
    (b"icp5", 32),
    (b"ic12", 64),
    (b"ic07", 128),
    (b"ic13", 256),
    (b"ic08", 256),
    (b"ic14", 512),
    (b"ic09", 512),
    (b"ic10", 1024),
];

/// Builds an `.icns` file, asking `png` for the image at each size.
pub fn build(mut png: impl FnMut(u32) -> Result<Vec<u8>, String>) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    for (kind, size) in ENTRIES {
        let data = png(size)?;
        body.extend_from_slice(kind);
        body.extend_from_slice(&length(data.len() + 8)?.to_be_bytes());
        body.extend_from_slice(&data);
    }
    let mut file = Vec::with_capacity(body.len() + 8);
    file.extend_from_slice(b"icns");
    file.extend_from_slice(&length(body.len() + 8)?.to_be_bytes());
    file.extend_from_slice(&body);
    Ok(file)
}

fn length(len: usize) -> Result<u32, String> {
    u32::try_from(len).map_err(|_| "icon is too large for an .icns file".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads the (type, data) entries back out of an `.icns` file.
    fn entries(file: &[u8]) -> Vec<([u8; 4], &[u8])> {
        let mut out = Vec::new();
        let mut at = 8;
        while at < file.len() {
            let kind: [u8; 4] = file[at..at + 4].try_into().unwrap();
            let len = u32::from_be_bytes(file[at + 4..at + 8].try_into().unwrap()) as usize;
            out.push((kind, &file[at + 8..at + len]));
            at += len;
        }
        out
    }

    #[test]
    fn writes_header_and_every_size() {
        let file = build(|size| Ok(size.to_be_bytes().to_vec())).unwrap();
        assert_eq!(&file[..4], b"icns");
        let total = u32::from_be_bytes(file[4..8].try_into().unwrap()) as usize;
        assert_eq!(total, file.len());

        let read = entries(&file);
        assert_eq!(read.len(), ENTRIES.len());
        for ((kind, data), (expected_kind, size)) in read.iter().zip(ENTRIES) {
            assert_eq!(kind, expected_kind);
            assert_eq!(*data, size.to_be_bytes());
        }
    }

    #[test]
    fn covers_every_standard_size_at_1x_and_2x() {
        let sizes: Vec<u32> = ENTRIES.iter().map(|(_, size)| *size).collect();
        for base in [16, 32, 128, 256, 512] {
            assert!(sizes.contains(&base), "{base}");
            assert!(sizes.contains(&(base * 2)), "{base}@2x");
        }
    }

    #[test]
    fn stops_at_the_first_failed_size() {
        let error = build(|size| {
            if size == 128 {
                Err("boom".into())
            } else {
                Ok(vec![])
            }
        });
        assert_eq!(error, Err("boom".into()));
    }
}
