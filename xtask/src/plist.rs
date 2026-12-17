//! The bundle's `Info.plist`.

/// What varies between builds of the bundle.
#[derive(Debug, Clone)]
pub struct Info<'a> {
    pub name: &'a str,
    pub identifier: &'a str,
    pub executable: &'a str,
    pub icon: &'a str,
    pub version: &'a str,
    pub minimum_system: &'a str,
    pub copyright: &'a str,
}

enum Value<'a> {
    String(&'a str),
    True,
}

/// Renders `Info.plist` as XML.
pub fn render(info: &Info<'_>) -> String {
    use Value::{String, True};
    let entries = [
        ("CFBundleDevelopmentRegion", String("en")),
        ("CFBundleDisplayName", String(info.name)),
        ("CFBundleExecutable", String(info.executable)),
        ("CFBundleIconFile", String(info.icon)),
        ("CFBundleIdentifier", String(info.identifier)),
        ("CFBundleInfoDictionaryVersion", String("6.0")),
        ("CFBundleName", String(info.name)),
        ("CFBundlePackageType", String("APPL")),
        ("CFBundleShortVersionString", String(info.version)),
        ("CFBundleVersion", String(info.version)),
        (
            "LSApplicationCategoryType",
            String("public.app-category.books"),
        ),
        ("LSMinimumSystemVersion", String(info.minimum_system)),
        ("NSHighResolutionCapable", True),
        ("NSHumanReadableCopyright", String(info.copyright)),
        ("NSPrincipalClass", String("NSApplication")),
        ("NSSupportsAutomaticGraphicsSwitching", True),
    ];

    let mut xml = std::string::String::from(concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
        "<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" ",
        "\"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n",
        "<plist version=\"1.0\">\n<dict>\n",
    ));
    for (key, value) in entries {
        xml.push_str("\t<key>");
        xml.push_str(&escape(key));
        xml.push_str("</key>\n");
        match value {
            String(text) => {
                xml.push_str("\t<string>");
                xml.push_str(&escape(text));
                xml.push_str("</string>\n");
            }
            True => xml.push_str("\t<true/>\n"),
        }
    }
    xml.push_str("</dict>\n</plist>\n");
    xml
}

fn escape(text: &str) -> std::string::String {
    let mut out = std::string::String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn sample() -> Info<'static> {
        Info {
            name: "Folio",
            identifier: "io.github.gloomyrebel.folio",
            executable: "Folio",
            icon: "Folio",
            version: "1.2.3",
            minimum_system: "12.0",
            copyright: "© 2026 Gloomy Rebel <MIT> & friends",
        }
    }

    /// The `<string>` right after `<key>{key}</key>`.
    fn value<'x>(xml: &'x str, key: &str) -> Option<&'x str> {
        let after = &xml[xml.find(&format!("<key>{key}</key>"))?..];
        let start = after.find("<string>")? + "<string>".len();
        let end = after.find("</string>")?;
        Some(&after[start..end])
    }

    #[test]
    fn carries_name_identifier_and_version() {
        let xml = render(&sample());
        assert_eq!(
            value(&xml, "CFBundleIdentifier"),
            Some("io.github.gloomyrebel.folio")
        );
        assert_eq!(value(&xml, "CFBundleShortVersionString"), Some("1.2.3"));
        assert_eq!(value(&xml, "CFBundleVersion"), Some("1.2.3"));
        assert_eq!(value(&xml, "CFBundleExecutable"), Some("Folio"));
        assert_eq!(value(&xml, "LSMinimumSystemVersion"), Some("12.0"));
        assert!(xml.contains("<key>NSHighResolutionCapable</key>\n\t<true/>"));
    }

    #[test]
    fn escapes_text() {
        let xml = render(&sample());
        assert_eq!(
            value(&xml, "NSHumanReadableCopyright"),
            Some("© 2026 Gloomy Rebel &lt;MIT&gt; &amp; friends")
        );
    }

    #[test]
    fn is_well_formed() {
        let xml = render(&sample());
        assert!(xml.starts_with("<?xml"));
        assert_eq!(xml.matches("<key>").count(), xml.matches("</key>").count());
        assert_eq!(
            xml.matches("<string>").count(),
            xml.matches("</string>").count()
        );
        assert!(xml.trim_end().ends_with("</plist>"));
        if cfg!(target_os = "macos") {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("Info.plist");
            std::fs::write(&path, &xml).unwrap();
            let status = std::process::Command::new("plutil")
                .arg("-lint")
                .arg(&path)
                .status()
                .unwrap();
            assert!(status.success());
        }
    }
}
