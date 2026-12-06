use super::*;
use fm1_performer::library::FirmwareDevice;

fn firmware(source: FirmwareSource, status: Status) -> Firmware {
    Firmware {
        name: "pkg".to_string(),
        byline: String::new(),
        version: "1.0".to_string(),
        description: String::new(),
        tags: Vec::new(),
        device: FirmwareDevice::Fm1,
        website: None,
        source_url: None,
        upgradable: false,
        status,
        source,
    }
}

#[test]
fn deletable_mirrors_the_remove_button() {
    let file = || FirmwareSource::File { path: "f.fwsc".to_string() };
    let installed = || FirmwareSource::Hub {
        path: "fw/f.fwsc".to_string(),
        blob: Some("key".to_string()),
    };
    let offer = || FirmwareSource::Hub {
        path: "fw/f.fwsc".to_string(),
        blob: None,
    };
    // Builtins stay, whatever their state.
    assert!(!deletable(&firmware(FirmwareSource::Builtin, Status::Available)));
    // Installed and at hand: imported files and downloaded hub packages.
    assert!(deletable(&firmware(file(), Status::Available)));
    assert!(deletable(&firmware(installed(), Status::Available)));
    // A bare hub offer is the catalog, not the library.
    assert!(!deletable(&firmware(offer(), Status::Available)));
    // Not at hand: downloading or missing.
    assert!(!deletable(&firmware(file(), Status::Downloading)));
    assert!(!deletable(&firmware(installed(), Status::Missing)));
}

/// The filter is space-separated tokens, each a case-insensitive substring of the
/// row's searchable text; every token must hit.
#[test]
fn filter_matches_all_tokens_as_substrings() {
    let mut felucca = firmware(FirmwareSource::Builtin, Status::Available);
    felucca.name = "Felucca".to_string();
    felucca.version = "1.2".to_string();
    felucca.tags = vec!["groove".to_string(), "dev".to_string()];
    felucca.byline = "author".to_string();
    felucca.description = "A live GROOVEBOX".to_string();
    assert!(matches_filter(&felucca, ""));
    assert!(matches_filter(&felucca, "fel gro"));
    assert!(matches_filter(&felucca, "GROOVE Dev 1.2"));
    assert!(matches_filter(&felucca, "author"));
    assert!(matches_filter(&felucca, "AUTHOR"));
    assert!(matches_filter(&felucca, "a LIVE groovebox"));
    assert!(!matches_filter(&felucca, "fel zzz"));
}

/// The device selector is a hard filter, FM-1 only by default like the GUI.
#[test]
fn device_filter_defaults_to_fm1_and_offers_every_variant() {
    assert_eq!(DeviceFilter::default(), DeviceFilter::Fm1);
    assert_eq!(DeviceFilter::ALL.len(), 6);
}

/// Every source row carries its links; sources and sinks sort by label so the
/// row indices hold still.
#[test]
fn graph_rows_list_links_and_connect_actions() {
    let keyboard = Port::System("kb".to_string());
    let unit = Port::Device("fm1".to_string());
    let out = Port::System("out".to_string());
    let endpoints = vec![
        Endpoint {
            port: out.clone(),
            label: "Out".to_string(),
            source: false,
            sink: true,
        },
        Endpoint {
            port: unit.clone(),
            label: "Unit".to_string(),
            source: true,
            sink: true,
        },
        Endpoint {
            port: keyboard.clone(),
            label: "Keyboard".to_string(),
            source: true,
            sink: false,
        },
    ];
    let links = vec![(keyboard.clone(), unit.clone())];
    let rows = graph_rows(&endpoints, &links);
    assert_eq!(
        rows,
        vec![
            GraphRow::Source(keyboard.clone()),
            GraphRow::Link(keyboard.clone(), unit.clone()),
            GraphRow::Source(unit.clone()),
        ]
    );
}
