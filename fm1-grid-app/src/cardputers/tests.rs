use super::*;

fn entry(name: &str, sha256: Option<&str>) -> cardputer::InstalledFirmware {
    cardputer::InstalledFirmware {
        name: name.into(),
        sha256: sha256.map(str::to_string),
        ..Default::default()
    }
}

#[test]
fn duplicate_decision_uses_hashes_then_the_same_name() {
    let list = [entry("a.fwsc", Some("AAA")), entry("b.fwsc", None)];
    assert_eq!(duplicate_decision(&list, "AAA", "c.fwsc"), Duplicate::Already);
    assert_eq!(duplicate_decision(&list, "AAA", "a.fwsc"), Duplicate::Already);
    assert_eq!(duplicate_decision(&list, "BBB", "b.fwsc"), Duplicate::CheckInfo);
    assert_eq!(duplicate_decision(&list, "BBB", "c.fwsc"), Duplicate::Upload);
    assert_eq!(duplicate_decision(&list, "BBB", "a.fwsc"), Duplicate::Upload);
}

#[test]
fn catalog_upload_is_skipped_only_for_matching_hashes() {
    let info = |sha: Option<&str>| cardputer::CatalogInfo {
        sha256: sha.map(str::to_string),
        ..Default::default()
    };
    assert!(catalog_is_current(Some(&info(Some("ABCD"))), "abcd"));
    assert!(!catalog_is_current(Some(&info(Some("abcd"))), "abce"));
    assert!(!catalog_is_current(Some(&info(None)), "abcd"));
    assert!(!catalog_is_current(None, "abcd"));
}

#[test]
fn a_fast_scan_keeps_the_metadata_it_already_fetched() {
    let mut fresh = vec![entry("a.fwsc", None)];
    let previous = [cardputer::InstalledFirmware {
        name: "a.fwsc".into(),
        size: Some(1024),
        title: "Sloop".into(),
        author: "isod89".into(),
        version: "2.8.5".into(),
        description: "A groovebox".into(),
        tags: "groove".into(),
        product: "FM-1_900".into(),
        ..Default::default()
    }];
    merge_firmware_metadata(&mut fresh, &previous);
    assert_eq!(fresh[0].size, Some(1024));
    assert_eq!(fresh[0].title, "Sloop");
    assert_eq!(fresh[0].author, "isod89");
    assert_eq!(fresh[0].version, "2.8.5");
    assert_eq!(fresh[0].description, "A groovebox");
    assert_eq!(fresh[0].tags, "groove");
    assert_eq!(fresh[0].product, "FM-1_900");
}

fn test_state(name: &str) -> CardputerState {
    CardputerState {
        serial: Arc::new(Mutex::new(Vec::new())),
        online: Arc::new(Mutex::new(Arc::new(Vec::new()))),
        busy: Arc::new(Mutex::new(HashSet::new())),
        lanes: Arc::new(Mutex::new(HashMap::new())),
        upload_counts: Arc::new(Mutex::new(HashMap::new())),
        send_seq: Arc::new(AtomicU64::new(0)),
        theme_sent: Arc::new(Mutex::new(HashMap::new())),
        theme_inflight: Arc::new(Mutex::new(HashSet::new())),
        events: Arc::new(Mutex::new(Vec::new())),
        generation: Arc::new(AtomicU64::new(0)),
        wanted_network: Arc::new(AtomicBool::new(false)),
        wanted_serial: Arc::new(AtomicBool::new(false)),
        detail_hosts: Arc::new(Mutex::new(HashSet::new())),
        theme_pass: Arc::new(AtomicBool::new(false)),
        store: Store::in_dir(&std::env::temp_dir().join(format!(
            "fm1-grid-cardputer-{name}-{}",
            std::process::id()
        ))),
        enabled: Arc::new(AtomicBool::new(false)),
        listing: Arc::new(Mutex::new(None)),
        needs_pass: Arc::new(AtomicBool::new(false)),
        garden: Arc::new(Mutex::new(())),
    }
}

#[test]
fn busy_keys_are_one_job_at_a_time() {
    let state = test_state("busy");
    assert!(state.claim("1.2.3.4".into()));
    assert!(!state.claim("1.2.3.4".into()));
    assert!(state.claim("5.6.7.8".into()));
    state.busy.lock().unwrap().remove("1.2.3.4");
    assert!(state.claim("1.2.3.4".into()));
}

/// A busy host keeps its last row and retries; a queued upload also holds
/// scans off; a poisoned lane still scans.
#[test]
fn a_busy_lane_keeps_the_last_scan_snapshot() {
    let state = test_state("scan-gate");
    let host = "127.0.0.1:1";
    let lane = state.lane(host);
    let previous = OnlineDevice {
        name: "Card".into(),
        host: host.into(),
        status: None,
        firmwares: Vec::new(),
        error: None,
    };
    let discovery = cardputer::Discovery {
        name: "Card".into(),
        host: host.into(),
        addr: host.parse().unwrap(),
    };
    {
        let _held = lane.lock().unwrap();
        assert_eq!(
            fetch_online_if_free(
                &lane,
                &state.upload_counts,
                Some(previous.clone()),
                discovery.clone(),
                false
            ),
            Some((previous.clone(), false))
        );
        assert_eq!(
            fetch_online_if_free(
                &lane,
                &state.upload_counts,
                None,
                discovery.clone(),
                false
            ),
            None
        );
    }

    // A copy waiting behind another upload skips the scan even though the
    // lane itself is momentarily free.
    state.begin_upload(host);
    assert_eq!(
        fetch_online_if_free(
            &lane,
            &state.upload_counts,
            Some(previous.clone()),
            discovery.clone(),
            false
        ),
        Some((previous.clone(), false))
    );
    state.end_upload(host);

    let poisoned = lane.clone();
    std::thread::spawn(move || {
        let _guard = poisoned.lock().unwrap();
        panic!("poison the lane");
    })
    .join()
    .ok();
    assert!(lane.try_lock().is_err(), "the lane must now be poisoned");
    let scanned =
        fetch_online_if_free(&lane, &state.upload_counts, Some(previous), discovery, false);
    assert_eq!(scanned.as_ref().map(|(_, fresh)| *fresh), Some(true));
}

/// Uploads to one host share an exclusive lane; the host stays busy until the
/// last queued upload ends, while another host runs independently.
#[test]
fn uploads_serialize_per_host() {
    let state = test_state("lanes");
    let first = state.begin_upload("1.2.3.4");
    let second = state.begin_upload("1.2.3.4");
    let other = state.begin_upload("5.6.7.8");
    {
        let _held = first.lock().unwrap();
        assert!(
            second.try_lock().is_err(),
            "a second upload must wait for the first"
        );
        assert!(other.try_lock().is_ok(), "another host has its own lane");
    }
    state.end_upload("1.2.3.4");
    assert!(
        state.busy("1.2.3.4"),
        "a queued upload still owns the host"
    );
    state.end_upload("1.2.3.4");
    assert!(!state.busy("1.2.3.4"));
    state.end_upload("5.6.7.8");
    assert!(!state.busy("5.6.7.8"));

    // A catalog sync ending must not clear the host while copies are queued.
    let sync_host = "9.9.9.9";
    assert!(state.claim(sync_host.into()));
    state.begin_upload(sync_host);
    state.busy.lock().unwrap().remove(sync_host);
    assert!(state.busy(sync_host), "a queued upload still owns the host");
    state.end_upload(sync_host);
    assert!(!state.busy(sync_host));
}

/// The card never sees overlapping upload requests: two copies queue up and
/// both finish, but the fake card records one request at a time.
#[test]
fn queued_uploads_do_not_overlap_requests() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicBool, AtomicU64};

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let host = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
    let active = Arc::new(AtomicU64::new(0));
    let peak = Arc::new(AtomicU64::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let server = {
        let active = active.clone();
        let peak = peak.clone();
        let stop = stop.clone();
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                let Ok((mut stream, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(1));
                    continue;
                };
                let active = active.clone();
                let peak = peak.clone();
                std::thread::spawn(move || {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let mut request = Vec::new();
                    let mut chunk = [0u8; 4096];
                    let header_end = loop {
                        match stream.read(&mut chunk) {
                            Ok(0) | Err(_) => return,
                            Ok(read) => request.extend_from_slice(&chunk[..read]),
                        }
                        if let Some(at) = request.windows(4).position(|w| w == b"\r\n\r\n")
                        {
                            break at;
                        }
                    };
                    let headers = String::from_utf8_lossy(&request[..header_end + 4])
                        .to_ascii_lowercase();
                    let length: usize = headers
                        .lines()
                        .find_map(|line| line.strip_prefix("content-length:"))
                        .and_then(|value| value.trim().parse().ok())
                        .unwrap_or(0);
                    while request.len() < header_end + 4 + length {
                        match stream.read(&mut chunk) {
                            Ok(0) | Err(_) => break,
                            Ok(read) => request.extend_from_slice(&chunk[..read]),
                        }
                    }
                    let now = active.fetch_add(1, Ordering::SeqCst) + 1;
                    peak.fetch_max(now, Ordering::SeqCst);
                    // Keep the request open long enough for an ungated second
                    // upload to overlap it, even on a heavily loaded machine.
                    std::thread::sleep(Duration::from_millis(500));
                    let line = String::from_utf8_lossy(&request[..header_end]);
                    let body = if line.starts_with("GET /firmwares") {
                        "[]"
                    } else {
                        r#"{"ok":true,"name":"x","product":"FM-1_1","size":1}"#
                    };
                    let reply = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                         Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(reply.as_bytes());
                    active.fetch_sub(1, Ordering::SeqCst);
                });
            }
        })
    };

    let state = test_state("serialize");
    let metadata = cardputer::UploadMetadata::default();
    let first = state
        .send(
            host.clone(),
            "fake card".into(),
            "First".into(),
            "a.fwsc".into(),
            b"first".to_vec(),
            metadata.clone(),
        )
        .expect("first copy queued");
    let second = state
        .send(
            host.clone(),
            "fake card".into(),
            "Second".into(),
            "b.fwsc".into(),
            b"second".to_vec(),
            metadata,
        )
        .expect("second copy queued");
    assert_ne!(first, second, "each copy needs its own notification");
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut outcomes = Vec::new();
    while outcomes.len() < 2 && Instant::now() < deadline {
        for event in state.take_events() {
            match event {
                CardputerEvent::Sent { result, .. } => outcomes.push(result),
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
    assert_eq!(outcomes.len(), 2, "both uploads must finish");
    assert!(outcomes.iter().all(|outcome| outcome.is_ok()));
    assert_eq!(
        peak.load(Ordering::SeqCst),
        1,
        "the card must never see two requests at once"
    );
    assert!(!state.busy(&host));
}
