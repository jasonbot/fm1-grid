//! mutant.cloud's catalog (mutant.cloud/catalog.json): the Firmware Hub's JSON
//! format, one row per installable package. Its separate `firmware.json` also lists
//! tools (editors, emulators, installers); the catalog carries firmwares only, so
//! nothing here needs a kind filter. Additive to the hub.

use crate::library::Firmware;
use crate::sources::hub;

/// The catalog itself.
pub(crate) const CATALOG: &str = "https://mutant.cloud/catalog.json";

/// Fetch the catalog and parse it with the hub's format, tagged `source:mutant`.
pub(crate) fn fetch_listing(url: &str) -> Result<Vec<Firmware>, String> {
    let body = crate::download_heuristics::fetch_text(url)?;
    hub::parse_catalog_with(&body, "source:mutant")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{FirmwareDevice, FirmwareSource};

    #[test]
    fn mutant_catalog_parses_as_firmware() {
        // The real catalog's shape: absolute package and link URLs, explicit
        // devices; `kind` may be one string or a list.
        let json = r#"{"hub": "https://mutant.cloud", "firmwares": [
            {"name": "NACHTFAHRT", "author": "FartyPants", "version": "0.9.9",
             "what": "Berlin School sequencer.", "kind": "groove", "tags": ["generative"], "product": "FM-1_900",
             "pkg": "https://github.com/o/r/releases/download/v0.9.9/nachtfahrt.fwsc",
             "site": "https://o.github.io/r/", "source": "https://github.com/o/r",
             "devices": ["fm1"]},
            {"name": "SMK Mod", "version": "022", "kind": ["other"],
             "product": "MKE-P37_900", "pkg": "https://example.test/smk.fwsc",
             "devices": ["smk37"]}
        ]}"#;
        let listing = hub::parse_catalog_with(json, "source:mutant").unwrap();
        assert_eq!(listing.len(), 2);
        let entry = &listing[0];
        assert_eq!(entry.tags, vec!["groove", "generative", "source:mutant"]);
        assert_eq!(entry.device, FirmwareDevice::Fm1);
        assert_eq!(entry.website.as_deref(), Some("https://o.github.io/r/"));
        match &entry.source {
            FirmwareSource::Hub { path, blob } => {
                assert_eq!(
                    path,
                    "https://github.com/o/r/releases/download/v0.9.9/nachtfahrt.fwsc"
                );
                assert_eq!(blob, &None);
            }
            _ => panic!("hub source expected"),
        }
        // The package's `product` names its board (MKE-P37 is an SMK-37 model); the
        // product also names the model, which becomes a tag and a name suffix so the
        // model rows stay apart. The `devices` list is only a fallback.
        assert_eq!(listing[1].device, FirmwareDevice::Smk37);
        assert_eq!(listing[1].name, "SMK Mod — MKE-P37");
        assert_eq!(listing[1].tags, vec!["other", "MKE-P37", "source:mutant"]);
    }

    /// A product naming a model `parse_device` did not know (the Donner Starrykey)
    /// is still SMK-37, and an entry with no product falls back to `devices`.
    #[test]
    fn the_product_names_the_board_and_devices_only_falls_back() {
        let json = r#"{"firmwares": [
            {"name": "Starry", "version": "1", "kind": "groove", "product": "STARRYKEY37 PLAY_727",
             "pkg": "https://example.test/starry.fwsc", "devices": []},
            {"name": "No Product", "version": "1", "kind": "groove", "product": "",
             "pkg": "https://example.test/np.fwsc", "devices": ["m-vave-smk-37-elite"]},
            {"name": "Dual", "version": "1", "kind": "groove", "product": "FM-1_3030",
             "pkg": "https://example.test/dual.fwsc", "devices": ["m-vave-fm-1", "m-vave-smk-37-elite"]}
        ]}"#;
        let listing = hub::parse_catalog_with(json, "source:hub").unwrap();
        assert_eq!(listing[0].device, FirmwareDevice::Smk37, "the Starrykey runs the Pro build");
        assert_eq!(listing[0].tags, vec!["groove", "SMK-37 Pro", "source:hub"]);
        assert_eq!(listing[1].device, FirmwareDevice::Smk37, "no product: devices decide");
        assert_eq!(listing[2].device, FirmwareDevice::Fm1, "an FM-1 package stays FM-1");
    }
}
