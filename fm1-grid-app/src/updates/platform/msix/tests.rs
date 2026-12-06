use super::*;
use std::io::Write;

fn manifest(version: &str) -> Vec<u8> {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10">
  <Identity Name="FM1.Grid" Publisher="CN=FM1" Version="{version}" ProcessorArchitecture="x64" />
  <Properties><DisplayName>FM1 Grid</DisplayName></Properties>
</Package>"#
    )
    .into_bytes()
}

/// The real shape MakeAppx emits for a multi-architecture bundle.
fn bundle_manifest(identity_version: &str, package_version: &str) -> Vec<u8> {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<Bundle SchemaVersion="2.0" xmlns="http://schemas.microsoft.com/appx/2013/bundle">
  <Identity Name="FM1.Grid" Publisher="CN=FM1" Version="{identity_version}"/>
  <Packages>
<Package Type="application" Version="{package_version}" Architecture="x64" FileName="FM1.Grid_{package_version}_x64.msix"/>
<Package Type="application" Version="{package_version}" Architecture="arm64" FileName="FM1.Grid_{package_version}_arm64.msix"/>
  </Packages>
</Bundle>"#
    )
    .into_bytes()
}

/// Minimal ZIP writer: one stored and one deflated member plus the central
/// directory, enough to exercise the reader without a zip dependency.
fn archive(members: &[(&str, &[u8], bool)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut directory = Vec::new();
    for &(name, data, deflate) in members {
        let offset = out.len() as u32;
        let payload = if deflate {
            let mut encoder =
                flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
            encoder.write_all(data).unwrap();
            encoder.finish().unwrap()
        } else {
            data.to_vec()
        };
        let method: u16 = if deflate { 8 } else { 0 };
        let mut local = Vec::with_capacity(LOCAL_HEADER_LEN + name.len());
        local.extend_from_slice(&LOCAL_SIGNATURE.to_le_bytes());
        local.extend_from_slice(&[0; 4]); // version needed, flags
        local.extend_from_slice(&method.to_le_bytes());
        local.extend_from_slice(&[0; 4]); // time, date
        local.extend_from_slice(&[0; 4]); // crc
        local.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        local.extend_from_slice(&(data.len() as u32).to_le_bytes());
        local.extend_from_slice(&(name.len() as u16).to_le_bytes());
        local.extend_from_slice(&0u16.to_le_bytes());
        local.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&local);
        out.extend_from_slice(&payload);

        directory.extend_from_slice(&CENTRAL_SIGNATURE.to_le_bytes());
        directory.extend_from_slice(&[0; 4]); // versions
        directory.extend_from_slice(&[0; 2]); // flags
        directory.extend_from_slice(&method.to_le_bytes());
        directory.extend_from_slice(&[0; 8]); // time, date, crc
        directory.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        directory.extend_from_slice(&(data.len() as u32).to_le_bytes());
        directory.extend_from_slice(&(name.len() as u16).to_le_bytes());
        directory.extend_from_slice(&[0; 8]); // extra, comment, disk, internal
        directory.extend_from_slice(&[0; 4]); // external attributes
        directory.extend_from_slice(&offset.to_le_bytes());
        directory.extend_from_slice(name.as_bytes());
    }
    let directory_offset = out.len() as u32;
    out.extend_from_slice(&directory);
    out.extend_from_slice(&EOCD_SIGNATURE.to_le_bytes());
    out.extend_from_slice(&[0; 4]); // disk, central-directory disk
    out.extend_from_slice(&(members.len() as u16).to_le_bytes()); // entries on disk
    out.extend_from_slice(&(members.len() as u16).to_le_bytes()); // total entries
    out.extend_from_slice(&(directory.len() as u32).to_le_bytes());
    out.extend_from_slice(&directory_offset.to_le_bytes());
    out.extend_from_slice(&[0; 2]);
    out
}

/// Rewrites a fixture's trailer the way MakeAppx does: a ZIP64 EOCD record
/// and locator, then the standard EOCD with sentinel fields.
fn zip64_archive(members: &[(&str, &[u8], bool)]) -> Vec<u8> {
    let mut out = archive(members);
    let eocd = out.len() - EOCD_LEN;
    let count = read_u16(&out, eocd + 10).unwrap() as u64;
    let size = read_u32(&out, eocd + 12).unwrap() as u64;
    let offset = read_u32(&out, eocd + 16).unwrap() as u64;
    out.truncate(eocd);

    let record = out.len() as u64;
    out.extend_from_slice(&ZIP64_EOCD_SIGNATURE.to_le_bytes());
    out.extend_from_slice(&44u64.to_le_bytes()); // remaining record size
    out.extend_from_slice(&45u16.to_le_bytes()); // version made by
    out.extend_from_slice(&45u16.to_le_bytes()); // version needed
    out.extend_from_slice(&0u32.to_le_bytes()); // disk
    out.extend_from_slice(&0u32.to_le_bytes()); // central-directory disk
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&offset.to_le_bytes());

    out.extend_from_slice(&ZIP64_LOCATOR_SIGNATURE.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // disk
    out.extend_from_slice(&record.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes()); // disks

    out.extend_from_slice(&EOCD_SIGNATURE.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&u16::MAX.to_le_bytes());
    out.extend_from_slice(&u16::MAX.to_le_bytes());
    out.extend_from_slice(&u32::MAX.to_le_bytes());
    out.extend_from_slice(&u32::MAX.to_le_bytes());
    out.extend_from_slice(&[0; 2]);
    out
}

#[test]
fn version_order_and_display() {
    let old = Version::parse("1.2.3.4").unwrap();
    let new = Version::parse("1.2.4.0").unwrap();
    assert!(new > old);
    assert_eq!(new.to_string(), "1.2.4.0");
    assert_eq!(Version::parse("65535.0.0.65535").unwrap().revision, 65535);
    assert_eq!(Version::parse("1.1.1"), None);
    assert_eq!(Version::parse("1.1.1.1.1"), None);
    assert_eq!(Version::parse("1.1.1.x"), None);
    assert_eq!(Version::parse("1..1.1"), None);
    assert_eq!(Version::parse(""), None);
}

#[test]
fn identity_version_reads_the_attribute() {
    assert_eq!(
        identity_version(&manifest("2.10.0.7")).unwrap(),
        Version::new(2, 10, 0, 7)
    );
    assert_eq!(identity_version(b"<Package/>"), None);
    // A different element must not shadow the identity.
    assert_eq!(
        identity_version(
            b"<Properties Version=\"9.9.9.9\"><Identity Version='3.4.5.6'/></Properties>"
        )
        .unwrap(),
        Version::new(3, 4, 5, 6)
    );
}

#[test]
fn package_version_reads_deflated_and_stored_members() {
    for deflate in [false, true] {
        let zip = archive(&[
            ("[Content_Types].xml", b"<Types/>", true),
            (MANIFEST_NAME, &manifest("7.8.9.10"), deflate),
        ]);
        assert_eq!(
            package_version(&zip, "x64"),
            Some(Version::new(7, 8, 9, 10))
        );
    }
}

#[test]
fn package_version_reads_bundle_manifests() {
    for deflate in [false, true] {
        let zip = archive(&[
            ("[Content_Types].xml", b"<Types/>", true),
            (
                BUNDLE_MANIFEST_NAME,
                &bundle_manifest("2.4.6.8", "2.4.6.8"),
                deflate,
            ),
            ("FM1.Grid_2.4.6.8_x64.msix", b"inner", false),
            ("FM1.Grid_2.4.6.8_arm64.msix", b"inner", false),
        ]);
        for architecture in ["x64", "arm64"] {
            assert_eq!(
                package_version(&zip, architecture),
                Some(Version::new(2, 4, 6, 8)),
                "{architecture}"
            );
        }
        // A bundle without the running architecture installs nothing.
        assert_eq!(package_version(&zip, "x86"), None);
    }
}

#[test]
fn bundle_version_prefers_package_entries_over_the_bundle_identity() {
    // Store bundles number the bundle independently of the packages, so the
    // installed package must be compared against its own entry.
    let manifest = bundle_manifest("3001.1.0.0", "1.1.0.0");
    assert_eq!(
        bundle_version(&manifest, "x64"),
        Some(Version::new(1, 1, 0, 0))
    );
    assert_eq!(
        bundle_version(&manifest, "arm64"),
        Some(Version::new(1, 1, 0, 0))
    );
    assert_eq!(bundle_version(&manifest, "x86"), None);
}

#[test]
fn bundle_version_falls_back_to_a_neutral_package() {
    let manifest = br#"<Bundle><Packages>
  <Package Type="application" Version="4.5.6.7" FileName="app.msix"/>
  <Package Type="resource" Version="9.9.9.9" Architecture="x64" FileName="res.msix"/>
</Packages></Bundle>"#;
    assert_eq!(
        bundle_version(manifest, "x64"),
        Some(Version::new(4, 5, 6, 7))
    );
}

#[test]
fn bundle_manifest_wins_over_a_root_package_manifest() {
    let zip = archive(&[
        (MANIFEST_NAME, &manifest("1.0.0.0"), true),
        (
            BUNDLE_MANIFEST_NAME,
            &bundle_manifest("2.0.0.0", "2.0.0.0"),
            true,
        ),
    ]);
    assert_eq!(package_version(&zip, "x64"), Some(Version::new(2, 0, 0, 0)));
}

#[test]
fn bundle_manifest_offsets_work_from_a_tail() {
    let zip = archive(&[
        ("padding.bin", &[0x55; 4096], false),
        (
            BUNDLE_MANIFEST_NAME,
            &bundle_manifest("3.1.4.1", "3.1.4.1"),
            true,
        ),
        ("FM1.Grid_3.1.4.1_x64.msix", &[0; 1024], false),
    ]);
    let base = 4096;
    let tail = &zip[base..];
    let manifest = find_manifest_entry(tail, base as u64).unwrap();
    let entry = manifest.entry();
    let local = &zip[entry.local_header_offset as usize..];
    let (start, last) = entry.data_range(&local[..LOCAL_HEADER_LEN]).unwrap();
    let data = &zip[start as usize..last as usize + 1];
    let decoded = read_compressed(entry, data).unwrap();
    assert_eq!(
        manifest.version(&decoded, "arm64"),
        Some(Version::new(3, 1, 4, 1))
    );
}

#[test]
fn zip64_trailers_resolve_the_directory() {
    // Both a bundle and a plain package, because MakeAppx emits the ZIP64
    // trailer for either.
    let bundle = zip64_archive(&[
        ("padding.bin", &[0x55; 4096], false),
        (
            BUNDLE_MANIFEST_NAME,
            &bundle_manifest("5.6.7.8", "5.6.7.8"),
            true,
        ),
    ]);
    assert_eq!(
        package_version(&bundle, "x64"),
        Some(Version::new(5, 6, 7, 8))
    );

    let package = zip64_archive(&[
        ("padding.bin", &[0x55; 4096], false),
        (MANIFEST_NAME, &manifest("6.0.0.1"), true),
    ]);
    assert_eq!(
        package_version(&package, "x64"),
        Some(Version::new(6, 0, 0, 1))
    );

    // The tail path must resolve the locator's absolute record offset.
    let base = 4096;
    let tail = &bundle[base..];
    let found = find_manifest_entry(tail, base as u64).unwrap();
    let entry = found.entry();
    let local = &bundle[entry.local_header_offset as usize..];
    let (start, last) = entry.data_range(&local[..LOCAL_HEADER_LEN]).unwrap();
    let decoded = read_compressed(entry, &bundle[start as usize..last as usize + 1]).unwrap();
    assert_eq!(
        found.version(&decoded, "arm64"),
        Some(Version::new(5, 6, 7, 8))
    );
}

#[test]
fn central_directory_offsets_work_from_a_tail() {
    let zip = archive(&[
        ("padding.bin", &[0x55; 4096], false),
        (MANIFEST_NAME, &manifest("1.0.0.2"), true),
    ]);
    let base = 4096;
    let tail = &zip[base..];
    let entry = find_entry(tail, base as u64, MANIFEST_NAME).unwrap();
    // The manifest data is beyond the tail; fetch the local header and its
    // byte range exactly like the updater does over HTTP.
    let local = &zip[entry.local_header_offset as usize..];
    let (start, last) = entry.data_range(&local[..LOCAL_HEADER_LEN]).unwrap();
    assert!(start as usize >= base);
    let data = &zip[start as usize..last as usize + 1];
    let decoded = read_compressed(entry, data).unwrap();
    assert_eq!(identity_version(&decoded), Some(Version::new(1, 0, 0, 2)));
}

#[test]
fn malformed_members_are_rejected() {
    let zip = archive(&[(MANIFEST_NAME, &manifest("1.0.0.1"), true)]);
    let entry = find_entry(&zip, 0, MANIFEST_NAME).unwrap();
    assert_eq!(
        read_compressed(
            Entry {
                method: 14,
                ..entry
            },
            &[0; 1]
        ),
        None
    );
    assert_eq!(find_entry(&zip[..10], 0, MANIFEST_NAME), None);
    assert_eq!(read_entry(&zip[..10], entry), None);
}

#[test]
fn hosted_url_parsing() {
    assert_eq!(
        HostedUrl::parse("https://cdn.example.com/a/b.msix?x=1").unwrap(),
        HostedUrl {
            secure: true,
            host: "cdn.example.com".into(),
            port: 443,
            path: "/a/b.msix?x=1".into(),
        }
    );
    assert_eq!(
        HostedUrl::parse("http://example.com:8080").unwrap().path,
        "/"
    );
    assert_eq!(
        HostedUrl::parse("https://[2001:db8::1]:8443/x").unwrap(),
        HostedUrl {
            secure: true,
            host: "2001:db8::1".into(),
            port: 8443,
            path: "/x".into(),
        }
    );
    for bad in [
        "ftp://example.com/x",
        "example.com/x",
        "https:///x",
        "https://user@example.com/x",
        "https://example.com?x=1",
    ] {
        assert_eq!(HostedUrl::parse(bad), None, "{bad}");
    }
}

#[test]
fn content_range_parsing() {
    assert_eq!(
        parse_content_range("bytes 100-199/200"),
        Some((100, 199, 200))
    );
    assert_eq!(parse_content_range("bytes 0-1/2"), Some((0, 1, 2)));
    assert_eq!(parse_content_range("bytes 0-1/2\u{0}"), Some((0, 1, 2)));
    assert_eq!(parse_content_range("bytes */200"), None);
    assert_eq!(parse_content_range("bytes 200-100/300"), None);
    assert_eq!(parse_content_range("garbage"), None);
}
