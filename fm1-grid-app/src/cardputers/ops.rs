//! The one-off Cardputer jobs behind [`CardputerState`]'s methods: per-host lanes,
//! scans and uploads, and the catalog sync.

use super::*;

/// The host's lane, creating it when a scan reaches the host before any upload.
pub(super) fn lane_for(
    lanes: &Mutex<HashMap<String, Arc<Mutex<()>>>>,
    host: &str,
) -> Arc<Mutex<()>> {
    lanes
        .lock()
        .unwrap()
        .entry(host.to_string())
        .or_default()
        .clone()
}

/// Drop one queued/running upload from the host's count.
pub(super) fn end_upload(
    counts: &Mutex<HashMap<String, usize>>,
    generation: &AtomicU64,
    host: &str,
) {
    let mut counts = counts.lock().unwrap();
    if let Some(count) = counts.get_mut(host) {
        *count = count.saturating_sub(1);
        if *count == 0 {
            counts.remove(host);
        }
    }
    drop(counts);
    generation.fetch_add(1, Ordering::Relaxed);
}

/// Scan one host unless an upload owns or wants its lane. Each REST call takes
/// the lane on its own, so a queued copy waits for at most one in-flight request
/// and the scan stops at the next request boundary. A poisoned lane (a panicking
/// upload) still belongs to this process, so scan.
pub(super) fn fetch_online_if_free(
    lane: &Mutex<()>,
    uploads: &Mutex<HashMap<String, usize>>,
    last: Option<OnlineDevice>,
    discovery: cardputer::Discovery,
    detail: bool,
) -> Option<(OnlineDevice, bool)> {
    if upload_pending(uploads, &discovery.host) {
        return last.map(|last| (last, false));
    }
    let Some(status) = scan_request(lane, || cardputer::status(&discovery.host)) else {
        return last.map(|last| (last, false));
    };
    if upload_pending(uploads, &discovery.host) {
        return last.map(|last| (last, false));
    }
    let Some(list) = scan_request(lane, || cardputer::firmwares(&discovery.host, detail)) else {
        return last.map(|last| (last, false));
    };
    let mut device = OnlineDevice {
        name: discovery.name,
        host: discovery.host.clone(),
        status: None,
        firmwares: Vec::new(),
        error: None,
    };
    match status {
        Ok(status) => {
            if !status.name.trim().is_empty() {
                device.name = status.name.clone();
            }
            device.status = Some(status);
        }
        Err(error) => device.error = Some(error.to_string()),
    }
    match list {
        Ok(mut list) => {
            list.sort_by(|a, b| a.name.cmp(&b.name));
            device.firmwares = list;
        }
        Err(error) => {
            if device.error.is_none() {
                device.error = Some(error.to_string());
            }
        }
    }
    Some((device, true))
}

/// One gated REST call; None means an upload holds the lane right now.
pub(super) fn scan_request<T>(lane: &Mutex<()>, call: impl FnOnce() -> T) -> Option<T> {
    match lane.try_lock() {
        Ok(_gate) => Some(call()),
        Err(std::sync::TryLockError::WouldBlock) => None,
        Err(std::sync::TryLockError::Poisoned(_gate)) => Some(call()),
    }
}

pub(super) fn upload_pending(uploads: &Mutex<HashMap<String, usize>>, host: &str) -> bool {
    uploads.lock().unwrap().contains_key(host)
}

pub(super) fn sync_catalog_inner(
    host: &str,
    store: &Store,
    garden: &Mutex<()>,
    listing: &Mutex<Option<(Vec<Firmware>, bool)>>,
) -> Result<CatalogOutcome, String> {
    let mut catalog = fm1_performer::library::load_remote_catalog(store);
    if catalog.entries.is_empty() {
        // Nothing gardened yet (or every link failed): build from the listing the
        // library already fetched, once.
        let _guard = garden.lock().unwrap();
        catalog = fm1_performer::library::load_remote_catalog(store);
        if catalog.entries.is_empty() {
            let (entries, complete) = listing
                .lock()
                .unwrap()
                .clone()
                .ok_or("the online firmware listing has not loaded yet")?;
            fm1_performer::library::garden_remote_catalog(store, entries, complete)?;
            catalog = fm1_performer::library::load_remote_catalog(store);
        }
    }
    if catalog.entries.is_empty() {
        return Err(
            "no package links could be resolved yet; the catalog will fill in as the \
             online feeds answer"
                .to_string(),
        );
    }
    let manifest = serde_json::to_vec(&catalog.entries)
        .map_err(|error| format!("serialize catalog: {error}"))?;
    let digest = cardputer::sha256(&manifest);
    let installed = cardputer::catalog(host).map_err(|error| error.to_string())?;
    if catalog_is_current(installed.as_ref(), &digest) {
        return Ok(CatalogOutcome::UpToDate);
    }
    let reply =
        cardputer::upload_catalog(host, &manifest).map_err(|error| error.to_string())?;
    Ok(CatalogOutcome::Synced {
        entries: reply.entries,
        pending: catalog.pending.len() as u64,
    })
}

/// The card's manifest hash is the whole check: same bytes means no upload.
pub(super) fn catalog_is_current(info: Option<&cardputer::CatalogInfo>, digest: &str) -> bool {
    info.and_then(|info| info.sha256.as_deref())
        .is_some_and(|sha| sha.eq_ignore_ascii_case(digest))
}

/// Fill in what a fast name-only scan can never return from the previous listing.
pub(super) fn merge_firmware_metadata(
    fresh: &mut [cardputer::InstalledFirmware],
    previous: &[cardputer::InstalledFirmware],
) {
    for entry in fresh {
        let Some(old) = previous.iter().find(|old| old.name == entry.name) else {
            continue;
        };
        entry.size = entry.size.or(old.size);
        if entry.sha256.is_none() {
            entry.sha256 = old.sha256.clone();
        }
        if entry.title.is_empty() {
            entry.title = old.title.clone();
        }
        if entry.author.is_empty() {
            entry.author = old.author.clone();
        }
        if entry.version.is_empty() {
            entry.version = old.version.clone();
        }
        if entry.description.is_empty() {
            entry.description = old.description.clone();
        }
        if entry.tags.is_empty() {
            entry.tags = old.tags.clone();
        }
        if entry.product.is_empty() {
            entry.product = old.product.clone();
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Duplicate {
    Already,
    CheckInfo,
    Upload,
}

pub(super) fn duplicate_decision(list: &[cardputer::InstalledFirmware], local: &str, file: &str) -> Duplicate {
    if list
        .iter()
        .any(|entry| entry.sha256.as_deref() == Some(local))
    {
        return Duplicate::Already;
    }
    match list.iter().find(|entry| entry.name == file) {
        Some(entry) if entry.sha256.is_none() => Duplicate::CheckInfo,
        _ => Duplicate::Upload,
    }
}

pub(super) fn send_inner(
    host: &str,
    file: &str,
    bytes: &[u8],
    metadata: &cardputer::UploadMetadata,
) -> Result<SendOutcome, cardputer::Error> {
    let local = cardputer::sha256(bytes);
    let list = cardputer::firmwares(host, true)?;
    match duplicate_decision(&list, &local, file) {
        Duplicate::Already => Ok(SendOutcome::Already),
        Duplicate::Upload => {
            cardputer::upload(host, file, bytes, metadata)?;
            Ok(SendOutcome::Sent)
        }
        Duplicate::CheckInfo => {
            let info = cardputer::firmware_info(host, file)?;
            if info.sha256.eq_ignore_ascii_case(&local) {
                Ok(SendOutcome::Already)
            } else {
                cardputer::upload(host, file, bytes, metadata)?;
                Ok(SendOutcome::Sent)
            }
        }
    }
}
