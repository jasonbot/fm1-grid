//! shrub.audio: Xfer Records' SHRUB — one package for the FM-1 and one per SMK-37
//! model. The page's build.json names the firmware version; the page metadata
//! carries its description. The packages are normal .fwsc files at fixed URLs and
//! download lazily like a hub offer.

use super::{between, named_for_variant, text_of};
use crate::library::{Firmware, FirmwareDevice, FirmwareSource, Status};
use serde::Deserialize;

/// The project page.
pub(crate) const SITE: &str = "https://shrub.audio/";
/// The build record next to the installer.
pub(crate) const BUILD: &str = "https://shrub.audio/editor/build.json";
/// The FM-1 package.
pub(crate) const PACKAGE: &str = "https://shrub.audio/editor/firmware/SHRUB.fwsc";
/// The SMK-37 packages, one per model: the installer refuses a package for the other.
pub(crate) const SMK_PACKAGES: [(&str, &str); 2] = [
    (
        "SMK-37 Elite",
        "https://shrub.audio/editor/firmware/SHRUB-SMK-Elite.fwsc",
    ),
    (
        "SMK-37 Pro",
        "https://shrub.audio/editor/firmware/SHRUB-SMK-Pro.fwsc",
    ),
];

#[derive(Deserialize)]
struct Build {
    firmware: String,
    /// The SMK-37 packages' own versions. The site added them after the shared
    /// record, so a build.json without them falls back to `firmware`.
    #[serde(default, rename = "smkFirmware")]
    smk_firmware: SmkVersions,
}

#[derive(Default, Deserialize)]
struct SmkVersions {
    elite: Option<String>,
    pro: Option<String>,
}

impl SmkVersions {
    /// The version for one SMK-37 model, or the shared one when the site lists none.
    fn for_model<'a>(&'a self, model: &str, shared: &'a str) -> &'a str {
        match model {
            "SMK-37 Elite" => self.elite.as_deref(),
            "SMK-37 Pro" => self.pro.as_deref(),
            _ => None,
        }
        .unwrap_or(shared)
    }
}

pub(crate) fn fetch_listing(site_url: &str, build_url: &str) -> Result<Vec<Firmware>, String> {
    let page = crate::download_heuristics::fetch_text(site_url)?;
    let build = crate::download_heuristics::fetch_text(build_url)?;
    parse_listing(&page, &build)
}

fn parse_listing(page: &str, build: &str) -> Result<Vec<Firmware>, String> {
    let build: Build = serde_json::from_str(build).map_err(|e| format!("shrub build: {e}"))?;
    let description = between(
        page,
        "<meta name=\"description\" content=\"",
        "\"",
    )
    .map(text_of)
    .filter(|text| !text.is_empty())
    .unwrap_or_else(|| "A stripped-down Serum for the M-VAVE FM-1.".to_string());
    // The shared record's version is the FM-1 package's; each SMK-37 package
    // carries its own when the build record names one.
    let version = build.firmware;
    let mut rows = Vec::with_capacity(1 + SMK_PACKAGES.len());
    rows.push(Firmware {
        name: "SHRUB".to_string(),
        byline: "Xfer Records".to_string(),
        version: version.clone(),
        description,
        tags: vec!["synth".to_string(), "source:shrub".to_string()],
        device: FirmwareDevice::Fm1,
        website: Some(SITE.to_string()),
        source_url: None,
        upgradable: false,
        status: Status::Available,
        source: FirmwareSource::Hub {
            path: PACKAGE.to_string(),
            blob: None,
        },
    });
    for (model, path) in SMK_PACKAGES {
        rows.push(Firmware {
            name: named_for_variant("SHRUB".to_string(), Some(model)),
            byline: "Xfer Records".to_string(),
            version: build.smk_firmware.for_model(model, &version).to_string(),
            description: format!(
                "SHRUB is a stripped-down Serum for the M-VAVE {model}: a wavetable synth firmware and an editor in your browser."
            ),
            tags: vec![
                "synth".to_string(),
                model.to_string(),
                "source:shrub".to_string(),
            ],
            device: FirmwareDevice::Smk37,
            website: Some(SITE.to_string()),
            source_url: None,
            upgradable: false,
            status: Status::Available,
            source: FirmwareSource::Hub {
                path: path.to_string(),
                blob: None,
            },
        });
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrub_listing_parses() {
        let page = r#"<meta name="description" content="SHRUB is a stripped-down Serum for the M-VAVE FM-1." />
"#;
        let build = r#"{"date":"2026-12-03","commit":"53cc834","dirty":false,"firmware":"1.65"}"#;
        let listing = parse_listing(page, build).unwrap();
        assert_eq!(listing.len(), 3);

        let fm1 = &listing[0];
        assert_eq!(fm1.name, "SHRUB");
        assert_eq!(fm1.version, "1.65");
        assert_eq!(fm1.byline, "Xfer Records");
        assert_eq!(
            fm1.description,
            "SHRUB is a stripped-down Serum for the M-VAVE FM-1."
        );
        assert_eq!(fm1.tags, ["synth", "source:shrub"]);
        assert_eq!(fm1.device, FirmwareDevice::Fm1);
        assert_eq!(fm1.variant(), None);
        match &fm1.source {
            FirmwareSource::Hub { path, blob } => {
                assert_eq!(path, PACKAGE);
                assert_eq!(blob, &None);
            }
            _ => panic!("hub source expected"),
        }

        // One row per SMK-37 model, named apart so downloads and favorites key
        // separately, each pointing at its own package.
        let elite = &listing[1];
        assert_eq!(elite.name, "SHRUB — SMK-37 Elite");
        assert_eq!(elite.version, "1.65");
        assert_eq!(elite.device, FirmwareDevice::Smk37);
        assert_eq!(elite.variant(), Some("SMK-37 Elite"));
        assert_eq!(elite.tags, ["synth", "SMK-37 Elite", "source:shrub"]);
        assert!(elite.description.contains("SMK-37 Elite"));
        match &elite.source {
            FirmwareSource::Hub { path, blob } => {
                assert_eq!(path, SMK_PACKAGES[0].1);
                assert_eq!(blob, &None);
            }
            _ => panic!("hub source expected"),
        }

        let pro = &listing[2];
        assert_eq!(pro.name, "SHRUB — SMK-37 Pro");
        assert_eq!(pro.version, "1.65");
        assert_eq!(pro.device, FirmwareDevice::Smk37);
        assert_eq!(pro.variant(), Some("SMK-37 Pro"));
        match &pro.source {
            FirmwareSource::Hub { path, .. } => assert_eq!(path, SMK_PACKAGES[1].1),
            _ => panic!("hub source expected"),
        }

        // Each row lands in exactly one device filter.
        use crate::filter::DeviceFilter;
        assert!(DeviceFilter::Fm1.shows(fm1) && !DeviceFilter::Fm1.shows(elite));
        assert!(DeviceFilter::Smk37Elite.shows(elite) && !DeviceFilter::Smk37Elite.shows(pro));
        assert!(DeviceFilter::Smk37Pro.shows(pro) && !DeviceFilter::Smk37Pro.shows(elite));
    }

    #[test]
    fn smk_rows_take_their_own_versions() {
        let page = r#"<meta name="description" content="SHRUB is a stripped-down Serum for the M-VAVE FM-1." />"#;
        // The current build.json: the shared record plus one version per SMK-37 model.
        let build = r#"{"date":"2026-12-16","commit":"c07ea21","dirty":false,"firmware":"2.43","smkFirmware":{"elite":"2.44","pro":"2.45"}}"#;
        let listing = parse_listing(page, build).unwrap();
        assert_eq!(listing[0].version, "2.43", "the FM-1 package keeps the shared version");
        assert_eq!(listing[1].version, "2.44", "the Elite package's own version");
        assert_eq!(listing[2].version, "2.45", "the Pro package's own version");
    }
}
