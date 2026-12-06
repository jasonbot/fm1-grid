//! fm1-tty's state: the shared library/hardware/clock pieces from `fm1-performer` plus the
//! TUI's own selection, focus, filter, popup and MIDI-graph state. Drawing lives in
//! `ui/`, the event loop in `main.rs`.

use fm1_performer::clock::Clock;
use fm1_performer::firmware_picker::{pick_of, FirmwarePick};
use fm1_performer::hardware::{device_type, package_fits, DeviceRow, FlashState, Hardware};
use fm1_performer::library::{Firmware, FirmwareDevice, FirmwareSource, HubStatus, Library, Status};
use fm1_performer::routing::{Endpoint, Port, Routing};
use fm1_performer::store::Store;

use fm1_performer::session::{Dirty, Shared};
use ratatui::layout::Rect;
use ratatui::widgets::ListState;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long a transient footer message stays up.
const STATUS_TTL: Duration = Duration::from_secs(5);

/// Which section has the computer keyboard.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Library,
    Graph,
    /// The library's filter field; printable keys edit the needle.
    Filter,
}

/// One target in the flash picker: a live MIDI unit/rescue port, or a unit in the
/// chip's USB download mode.
#[derive(Clone)]
pub enum FlashTarget {
    Midi { name: String, rescue: bool },
    Recovery { path: String },
    /// A running fm1-card Cardputer on the LAN; the package is copied to its SD
    /// card rather than flashed into an FM-1.
    Cardputer { name: String, host: String },
}

/// A modal over the main screen; while one is up it gets every key.
#[derive(Clone)]
pub enum Popup {
    /// The flash target picker: selected row, targets, and what to flash.
    FlashTarget(usize, Vec<FlashTarget>, FirmwarePick),
    /// The library's device filter: the highlighted row (0 FM-1, 1 SMK-37).
    DeviceFilter(usize),
    /// The MIDI graph's connect menu: the source and the highlighted sink candidate.
    GraphSinks(Port, usize),
    /// Live units to switch into the chip's download mode.
    DownloadMode(usize, Vec<String>),
}

/// Which device families the library lists, shared with the GUI.
pub use fm1_performer::session::DeviceFilter;

/// A row of the MIDI-graph panel, in draw order. Sources are always shown, linked or
/// not; each source's links follow.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum GraphRow {
    Source(Port),
    Link(Port, Port),
}

/// Mouse hit regions, refilled by every draw. Plain data; `ui/` writes, `main.rs`
/// reads.
#[derive(Default)]
pub struct Regions {
    /// The library list's inner area; each item is two lines, so the clicked item is
    /// `lib_offset + (y − top) / 2`.
    pub lib_rows: Rect,
    pub lib_offset: usize,
    /// The filter field and the device-filter field above the list.
    pub lib_filter: Rect,
    pub lib_devices: Rect,
    /// The graph rows: (rect, row index into `TuiApp::graph_rows`).
    pub graph_rows: Vec<(Rect, usize)>,
    /// The graph's scrolling list area (wheel events).
    pub graph_list: Rect,
    /// The clock switch: starts/stops the metronome.
    pub metro_toggle: Rect,
    pub bpm_minus: Rect,
    pub bpm_plus: Rect,
    /// The open popup's rows: (rect, item index).
    pub popup_items: Vec<(Rect, usize)>,
}

pub struct TuiApp {
    pub clock: Arc<Clock>,
    routing: Routing,
    pub hardware: Hardware,
    store: Option<Store>,
    library: Option<Library>,
    /// The full library view from the last tick, in library order.
    pub firmwares: Vec<Firmware>,
    /// The firmware a live/rescue flash is installing; it yields once on success.
    flash_install: fm1_performer::flash_install::FlashInstall<Firmware>,
    /// Firmware waiting on a download-mode recovery flash, keyed by unit path.
    recovery_pending: std::collections::HashMap<String, Firmware>,
    /// The library view generation `firmwares` was copied from. The catalog is only
    /// cloned and refiltered when this moves, not on every 16 ms tick.
    lib_view_generation: u64,
    /// Shared fields changed since the last write; tempo changes are debounced.
    shared_dirty: Dirty,
    shared_flush_at: Option<Instant>,
    /// The rows the filter and device selector leave: indices into `firmwares`, in
    /// draw order. `sel` indexes this.
    pub view: Vec<usize>,
    /// The live FM-1 units from the last tick.
    pub devices: Vec<DeviceRow>,
    /// The selected row in `view`.
    pub sel: usize,
    pub focus: Focus,
    pub popup: Option<Popup>,
    /// The library filter needle; space-separated tokens must all match.
    pub filter: String,
    pub device_filter: DeviceFilter,
    /// The MIDI graph from the last tick: every endpoint and link.
    pub endpoints: Vec<Endpoint>,
    pub links: Vec<(Port, Port)>,
    /// The highlighted graph row (an index into `graph_rows`).
    pub graph_sel: usize,
    /// The graph list's scroll state (the widget owns the offset).
    pub graph_state: ListState,
    /// A dismissed flash board stays down until the next flash starts.
    flash_dismissed: bool,
    /// The Download All toggle: sweeps run on toggle-on, on a hub swap and when a
    /// download finishes (the library's pump); never on a poll. Saved in the tty
    /// session record.
    pub download_all: bool,
    /// The rescue toggle: offer every system MIDI port as a flash target too, for
    /// units too bricked to answer to their name. `rescue_ports` is the last sweep.
    pub rescue: bool,
    pub rescue_ports: Vec<String>,
    /// The rescue port sweep's cadence (the hardware scanner's own poll rate).
    rescue_at: Instant,
    /// Raw download-mode units and their firmware flashing.
    pub recovery: crate::recovery::Recovery,
    /// LAN Cardputers offered by the flash menu.
    cardputers: crate::cardputers::Cardputers,
    /// The Cardputer upload modal; the hardware board is separate.
    cardputer_board: Arc<Mutex<Option<FlashState>>>,
    /// The upload thread's footer message, drained by `tick`.
    cardputer_note: Arc<Mutex<Option<String>>>,
    /// A transient footer message and when it was set.
    status: Option<(String, Instant)>,
    /// Mouse hit regions from the last draw.
    pub regions: Regions,
    /// The library list's scroll state (selection is `sel`; the widget owns offset).
    pub list_state: ListState,
    pub quit: bool,
    /// OSC bookkeeping: last tick's rows by name, for the add/remove/complete diff.
    osc_prev: HashMap<String, OscRow>,
    /// Set once the baseline is seeded — the library's startup contents aren't news.
    osc_seeded: bool,
    /// The percent last pushed to the terminal's progress bar; None = bar hidden.
    osc_percent: Option<u32>,
    /// A failed download's error bar clears this long after.
    osc_error_until: Option<Instant>,
}

/// What the OSC tracker remembers about a library row.
#[derive(Clone, Copy)]
struct OscRow {
    /// In the library proper (builtin, imported file, downloaded package) — bare
    /// hub offers are the catalog, not the library.
    installed: bool,
    /// A download was in flight.
    downloading: bool,
}

/// Whether the entry is part of the library proper: builtins, imported files and
/// downloaded hub packages. A hub offer without its blob is the catalog, not the
/// library.
fn in_library(firmware: &Firmware) -> bool {
    match &firmware.source {
        FirmwareSource::Hub { blob, .. } => blob.is_some(),
        _ => true,
    }
}

/// Whether the entry can leave the library: installed, at hand and not a builtin.
/// Mirrors the GUI's Remove button.
fn deletable(firmware: &Firmware) -> bool {
    in_library(firmware)
        && firmware.status == Status::Available
        && !matches!(firmware.source, FirmwareSource::Builtin)
}

/// The filter box's match, as in the GUI: every space-separated token of the needle
/// must appear as a case-insensitive substring of name, version, tags, byline or
/// description.
/// Library rows are one line; source descriptions can hold paragraph breaks.
fn one_line(text: &str) -> String {
    if text.contains(['\n', '\r', '\t']) {
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        text.to_string()
    }
}

fn matches_filter(firmware: &Firmware, needle: &str) -> bool {
    let needle = needle.to_lowercase();
    let haystack = format!(
        "{} {} {} {} {}",
        firmware.name,
        firmware.version,
        firmware.tags.join(" "),
        firmware.byline,
        firmware.description
    )
    .to_lowercase();
    needle
        .split_whitespace()
        .all(|token| haystack.contains(token))
}

/// Flatten the graph into draw rows: every source, its links (sorted by sink label so
/// the row indices hold still), then its connect action. The cache keeps `main.rs`
/// acting on the same rows the last frame drew.
fn graph_rows(endpoints: &[Endpoint], links: &[(Port, Port)]) -> Vec<GraphRow> {
    let label = |port: &Port| -> String {
        endpoints
            .iter()
            .find(|endpoint| &endpoint.port == port)
            .map_or_else(|| "gone".to_string(), |endpoint| endpoint.label.clone())
    };
    let mut sources: Vec<&Endpoint> = endpoints.iter().filter(|endpoint| endpoint.source).collect();
    sources.sort_by_key(|endpoint| endpoint.label.clone());
    let mut rows = Vec::new();
    for source in sources {
        rows.push(GraphRow::Source(source.port.clone()));
        let mut sinks: Vec<&(Port, Port)> = links
            .iter()
            .filter(|(from, _)| from == &source.port)
            .collect();
        sinks.sort_by_key(|(_, sink)| label(sink));
        for (_, sink) in sinks {
            rows.push(GraphRow::Link(source.port.clone(), sink.clone()));
        }
    }
    rows
}

impl TuiApp {
    /// Start the shared machinery: clock, MIDI graph, USB scanner, keyboard poller,
    /// store and library (the GUI's store directory, so downloads are shared). The
    /// hub catalog starts fetching in the background.
    pub fn new() -> Self {
        // No emulator panes here; the hardware module's USB targets carry the clock.
        let clock = Arc::new(Clock::start(1));
        let routing = Routing::start();
        let store = match Store::new() {
            Ok(store) => Some(store),
            Err(e) => {
                eprintln!("fm1-tty: no on-disk store: {e}");
                None
            }
        };
        // The store comes first: the scanner loads its remembered probe names from it.
        let hardware = Hardware::start(clock.clone(), routing.clone());
        let shared = Shared::load(store.as_ref());
        clock.set_bpm(shared.bpm);
        let mut library = store.as_ref().map(Library::load);
        if let Some(library) = &mut library {
            library.refresh_hub();
            library.set_device_filter(Some(shared.device_filter));
            library.set_download_all(shared.download_all);
        }
        Self {
            clock,
            routing,
            hardware,
            store,
            library,
            firmwares: Vec::new(),
            lib_view_generation: u64::MAX,
            shared_dirty: Dirty::default(),
            shared_flush_at: None,
            view: Vec::new(),
            devices: Vec::new(),
            sel: 0,
            focus: Focus::Library,
            popup: None,
            filter: String::new(),
            device_filter: shared.device_filter,
            endpoints: Vec::new(),
            links: Vec::new(),
            graph_sel: 0,
            graph_state: ListState::default(),
            flash_dismissed: false,
            flash_install: Default::default(),
            recovery_pending: HashMap::new(),
            download_all: shared.download_all,
            rescue: false,
            rescue_ports: Vec::new(),
            rescue_at: Instant::now() - Duration::from_secs(1),
            recovery: crate::recovery::Recovery::start(),
            cardputers: crate::cardputers::Cardputers::start(),
            cardputer_board: Arc::new(Mutex::new(None)),
            cardputer_note: Arc::new(Mutex::new(None)),
            status: None,
            regions: Regions::default(),
            list_state: ListState::default().with_selected(Some(0)),
            quit: false,
            osc_prev: HashMap::new(),
            osc_seeded: false,
            osc_percent: None,
            osc_error_until: None,
        }
    }

    /// Write the shared fields this app changed. The quit path, the two toggles and
    /// the tempo debounce call it.
    pub fn save_session(&mut self) {
        if self.shared_dirty.any() {
            Shared {
                bpm: self.clock.bpm(),
                download_all: self.download_all,
                device_filter: self.device_filter,
            }
            .save(self.store.as_ref(), self.shared_dirty);
            self.shared_dirty = Dirty::default();
        }
        self.shared_flush_at = None;
    }

    /// The per-frame update: fold in finished downloads, track the devices, refresh
    /// the filter view and the graph snapshot, and keep the picked keyboard's graph
    /// links matched to the units that are actually plugged in.
    pub fn tick(&mut self) {
        let note = self
            .cardputer_note
            .lock()
            .ok()
            .and_then(|mut note| note.take());
        if let Some(note) = note {
            self.say(note);
        }
        if let Some(library) = &mut self.library {
            library.pump_downloads();
            // `list()` also runs the 500 ms on-disk status sweep; it is cheap when
            // nothing moved. Only the copy and the filter pass are guarded.
            library.list();
            let generation = library.view_generation();
            if generation != self.lib_view_generation {
                self.lib_view_generation = generation;
                self.firmwares = library.list().to_vec();
                for firmware in &mut self.firmwares {
                    firmware.description = one_line(&firmware.description);
                }
                self.rebuild_view();
            }
        }
        let board = self.hardware.flash_state();
        if let Some(firmware) = self.flash_install.observe(board.as_ref()) {
            if let Some(library) = &mut self.library {
                library.record_install(&firmware);
            }
        }
        if !self.recovery_pending.is_empty() {
            self.record_recovery_installs();
        }
        self.devices = self.hardware.devices();
        // The rescue target list, swept at the scanner's own cadence.
        if self.rescue_at.elapsed() >= Duration::from_millis(500) {
            self.rescue_at = Instant::now();
            self.rescue_ports = self.hardware.midi_ports();
        }

        self.endpoints = self.routing.endpoints();
        self.links = self.routing.links();
        let rows = self.graph_rows().len();
        self.graph_sel = if rows == 0 { 0 } else { self.graph_sel.min(rows - 1) };

        if self
            .status
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() > STATUS_TTL)
        {
            self.status = None;
        }
        if self.shared_flush_at.is_some_and(|at| Instant::now() >= at) {
            self.save_session();
        }
        self.osc_track();
    }

    /// Terminal-side signals for the library: OSC 9;4 progress while downloads run
    /// (cleared when they finish), and an OSC 9 desktop notification when an item
    /// joins or leaves the library — a completed download, or an add/remove made by
    /// the GUI app against this shared store. The first call only seeds the diff
    /// baseline; the startup contents aren't news.
    fn osc_track(&mut self) {
        // Progress: the downloads in flight (usually one), averaged.
        let percents: Vec<u32> = self
            .firmwares
            .iter()
            .filter(|firmware| firmware.status == Status::Downloading)
            .filter_map(|firmware| self.download_percent(firmware))
            .collect();
        if percents.is_empty() {
            if self.osc_percent.take().is_some() {
                crate::osc::progress_clear();
            }
        } else {
            let percent = percents.iter().sum::<u32>() / percents.len() as u32;
            if self.osc_percent != Some(percent) {
                self.osc_percent = Some(percent);
                crate::osc::progress(percent);
            }
        }
        // A failed download's red bar hides again after a beat.
        if self
            .osc_error_until
            .is_some_and(|until| Instant::now() >= until)
        {
            self.osc_error_until = None;
            if self.osc_percent.is_none() {
                crate::osc::progress_clear();
            }
        }

        // The add/remove/complete diff against last tick's rows.
        let current: HashMap<String, OscRow> = self
            .firmwares
            .iter()
            .map(|firmware| {
                (
                    firmware.name.clone(),
                    OscRow {
                        installed: in_library(firmware),
                        downloading: firmware.status == Status::Downloading,
                    },
                )
            })
            .collect();
        let prev = std::mem::replace(&mut self.osc_prev, current);
        if !self.osc_seeded {
            self.osc_seeded = true;
            return;
        }
        for firmware in &self.firmwares {
            let installed = in_library(firmware);
            match prev.get(&firmware.name) {
                // A download that just ended (it was in flight last tick, it isn't
                // now — in-flight ticks are Downloading and must not fire). Success
                // folds the package in: installed and Available. Anything else
                // failed: back to a bare offer (the download errored) or installed
                // but Missing (the "package" was a web page).
                Some(row) if row.downloading && firmware.status != Status::Downloading => {
                    if installed && firmware.status == Status::Available {
                        crate::osc::notify(&format!("{} added to the library", firmware.name));
                    } else {
                        crate::osc::progress_error();
                        self.osc_percent = None;
                        self.osc_error_until = Some(Instant::now() + Duration::from_secs(2));
                        crate::osc::notify(&format!("{} download failed", firmware.name));
                    }
                }
                // A newly appeared installed row (the GUI app added it).
                None if installed => {
                    crate::osc::notify(&format!("{} added to the library", firmware.name));
                }
                _ => {}
            }
        }
        // A vanished installed row (the GUI app removed it). Vanished bare offers
        // are just catalog churn from a refresh.
        for (name, row) in &prev {
            if row.installed && !self.firmwares.iter().any(|f| f.name == *name) {
                crate::osc::notify(&format!("{name} removed from the library"));
            }
        }
    }

    // ---- library filter + selection --------------------------------------------

    /// Rebuild the visible rows from the full library, the filter needle and the
    /// device selector, and keep `sel` inside the result.
    fn rebuild_view(&mut self) {
        let needle = self.filter.trim();
        self.view = self
            .firmwares
            .iter()
            .enumerate()
            .filter(|(_, firmware)| {
                self.device_filter.shows(firmware) && matches_filter(firmware, needle)
            })
            .map(|(index, _)| index)
            .collect();
        self.sel = match self.view.len() {
            0 => 0,
            len => self.sel.min(len - 1),
        };
    }

    /// Append a character to the filter needle (the filter field has the keyboard).
    pub fn filter_push(&mut self, c: char) {
        self.filter.push(c);
        self.rebuild_view();
    }

    /// Remove the last character of the filter needle.
    pub fn filter_backspace(&mut self) {
        self.filter.pop();
        self.rebuild_view();
    }

    /// Clear the filter needle.
    pub fn filter_clear(&mut self) {
        self.filter.clear();
        self.rebuild_view();
    }

    /// The rows the filter leaves, in draw order.
    pub fn visible(&self) -> impl Iterator<Item = &Firmware> {
        self.view
            .iter()
            .filter_map(|&index| self.firmwares.get(index))
    }

    /// The device selector's label, as in the GUI.
    pub fn device_filter_label(&self) -> String {
        self.device_filter.label().to_string()
    }

    /// Pick one row of the device selector; `row` indexes [`DeviceFilter::ALL`].
    pub fn select_device(&mut self, row: usize) {
        let Some(choice) = DeviceFilter::ALL.get(row).copied() else {
            return;
        };
        self.device_filter = choice;
        if let Some(library) = &mut self.library {
            library.set_device_filter(Some(choice));
        }
        self.rebuild_view();
        self.shared_dirty.device_filter = true;
        self.save_session();
    }

    /// Move the library selection (negative up).
    pub fn scroll(&mut self, delta: isize) {
        if self.view.is_empty() {
            self.sel = 0;
            return;
        }
        let last = self.view.len() - 1;
        self.sel = (self.sel.saturating_add_signed(delta)).min(last);
    }

    /// The selected firmware, when there is one.
    fn selected(&self) -> Option<&Firmware> {
        self.view
            .get(self.sel)
            .and_then(|&index| self.firmwares.get(index))
    }

    // ---- library ---------------------------------------------------------------

    /// Download the selected hub offer, or upgrade the selected entry when the
    /// hub carries a newer version (the newer package lands under the same name).
    /// A no-op with a hint otherwise.
    pub fn download_selected(&mut self) {
        let Some(firmware) = self.selected() else {
            return;
        };
        let downloadable = firmware.status == Status::Available
            && (matches!(firmware.source, FirmwareSource::Hub { ref blob, .. } if blob.is_none())
                || firmware.upgradable);
        if !downloadable {
            self.say(match firmware.status {
                Status::Downloading => "already downloading".to_string(),
                _ => format!("{} is already installed", firmware.name),
            });
            return;
        }
        let target = firmware.clone();
        if let Some(library) = &mut self.library {
            library.start_download(&target);
        }
    }

    /// Delete the selected library entry (the `x` key); a no-op with a hint
    /// otherwise. A hub entry's downloaded package goes with it; an imported file
    /// stays on disk (see `Library::remove`).
    pub fn delete_selected(&mut self) {
        let Some(firmware) = self.selected() else {
            return;
        };
        if !deletable(firmware) {
            self.say(format!("{} can't be deleted", firmware.name));
            return;
        }
        let name = firmware.name.clone();
        if let Some(library) = &mut self.library {
            library.remove(&name);
            self.say(format!("{name} deleted"));
        }
    }

    /// Whether the selected entry takes an upgrade, for the footer's `d` hint.
    pub fn selected_upgradable(&self) -> bool {
        self.selected().is_some_and(|firmware| firmware.upgradable)
    }

    /// Whether the selected entry can be deleted, for the footer's `x` hint.
    pub fn selected_deletable(&self) -> bool {
        self.selected().is_some_and(deletable)
    }

    /// Re-fetch the hub catalog now.
    pub fn reload_hub(&mut self) {
        if let Some(library) = &mut self.library {
            library.reload_hub();
        }
    }

    /// The Download All toggle (the `a` key). Turning it on sweeps at once and
    /// retries what failed last time; a finished download or a hub swap kicks the
    /// next step from the tick's pump.
    pub fn toggle_download_all(&mut self) {
        self.download_all = !self.download_all;
        if let Some(library) = &mut self.library {
            library.set_download_all(self.download_all);
        }
        self.say(if self.download_all {
            "downloading everything, one at a time".to_string()
        } else {
            "download all off".to_string()
        });
        self.shared_dirty.download_all = true;
        self.save_session();
    }


    // ---- metronome ---------------------------------------------------------------

    /// Start or stop the MIDI clock.
    pub fn toggle_clock(&self) {
        self.clock.set_enabled(!self.clock.enabled());
    }

    /// Nudge the tempo (clamped by the clock).
    pub fn bump_bpm(&mut self, delta: i32) {
        self.clock.set_bpm(self.clock.bpm().saturating_add_signed(delta));
        // Key repeat can fire many times a second; write once the user stops.
        self.shared_dirty.bpm = true;
        self.shared_flush_at = Some(Instant::now() + Duration::from_millis(300));
    }

    // ---- flash board + status ----------------------------------------------------

    /// The pane-level flash state for the modal, unless the user dismissed it. A
    /// Cardputer upload shares the same modal while it runs.
    pub fn flash_board(&self) -> Option<FlashState> {
        if self.flash_dismissed {
            return None;
        }
        if let Some(board) = self.cardputer_board.lock().ok().and_then(|board| board.clone()) {
            return Some(board);
        }
        self.hardware.flash_state()
    }

    /// Dismiss the flash board; a running flash continues on its own thread.
    pub fn dismiss_flash(&mut self) {
        self.flash_dismissed = true;
    }

    /// Show a transient footer message.
    pub fn say(&mut self, message: String) {
        self.status = Some((message, Instant::now()));
    }

    /// The current transient message, if fresh.
    pub fn status(&self) -> Option<&str> {
        self.status.as_ref().map(|(message, _)| message.as_str())
    }
}

mod graph;
mod devices;

#[cfg(test)]
mod tests;
