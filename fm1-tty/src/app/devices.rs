//! Rescue, download mode, flashing and Cardputer sends (a slice of [`TuiApp`]).

use super::*;

impl TuiApp {
    /// The rescue toggle (shift-R): every system MIDI port becomes a flash target,
    /// for units too bricked to answer to their name.
    pub fn toggle_rescue(&mut self) {
        self.rescue = !self.rescue;
        self.say(if self.rescue {
            "rescue on: every MIDI port is a flash target".to_string()
        } else {
            "rescue off".to_string()
        });
    }

    /// The rescue warning: no FM-1 answered, but something MIDI is out there.
    pub fn rescue_warn(&self) -> bool {
        self.devices.is_empty() && !self.rescue_ports.is_empty()
    }

    /// The percent of a download in flight, for the list's pill.
    pub(super) fn record_recovery_installs(&mut self) {
        let units = self.recovery.units();
        let paths: Vec<String> = self.recovery_pending.keys().cloned().collect();
        for path in paths {
            let Some(firmware) = self.recovery_pending.get(&path).cloned() else {
                continue;
            };
            let Some(unit) = units.iter().find(|unit| unit.path == path) else {
                self.recovery_pending.remove(&path);
                continue;
            };
            if unit.busy {
                continue;
            }
            let Some(outcome) = &unit.outcome else {
                self.recovery_pending.remove(&path);
                continue;
            };
            if outcome.starts_with("firmware flashed") {
                if let Some(library) = &mut self.library {
                    library.record_install(&firmware);
                }
            }
            self.recovery_pending.remove(&path);
        }
    }

    pub fn download_percent(&self, firmware: &Firmware) -> Option<u32> {
        self.library
            .as_ref()
            .and_then(|library| library.download_percent(firmware))
    }

    /// How many times the library entry has been installed.
    pub fn install_count(&self, firmware: &Firmware) -> u32 {
        self.library
            .as_ref()
            .map_or(0, |library| library.install_count(firmware))
    }

    /// Where the hub refresh stands, for the library block's title.
    pub fn hub_status(&self) -> Option<HubStatus> {
        self.library.as_ref().map(|library| library.hub_status())
    }

    /// Ask a live unit's firmware to restart into the chip's USB download mode.
    /// One unit goes straight there; several open a picker.
    pub fn prompt_download_mode(&mut self) {
        let units: Vec<String> = self
            .devices
            .iter()
            .filter(|device| device.flash.is_none())
            .map(|device| device.name.clone())
            .collect();
        match units.len() {
            0 => self.say("no live unit on USB".to_string()),
            1 => self.enter_download_mode(&units[0]),
            _ => self.popup = Some(Popup::DownloadMode(0, units)),
        }
    }

    /// Send the firmware soft key to the named live unit.
    pub fn enter_download_mode(&mut self, name: &str) {
        self.hardware.request_download_mode(name);
        self.say(format!(
            "download mode requested for {}",
            fm1_performer::routing::label_of(name)
        ));
        self.popup = None;
    }

    /// Flash the selected firmware: pick the target when several are around, flash
    /// directly when there is exactly one. Targets are the live units; with the
    /// rescue toggle on, every system MIDI port joins them, flagged `rescue`.
    pub fn flash_selected(&mut self) {
        let Some(firmware) = self.selected().cloned() else {
            return;
        };
        if firmware.status != Status::Available {
            self.say(format!("{} is not at hand", firmware.name));
            return;
        }
        let Some(pick) = pick_of(&firmware) else {
            self.say(format!("download {} first", firmware.name));
            return;
        };
        let package_model = match firmware.device {
            FirmwareDevice::Fm1 => Some("FM-1"),
            FirmwareDevice::Smk37 => firmware.variant(),
        };
        let compatible = |device: &DeviceRow| {
            package_model.is_none_or(|model| {
                device
                    .identity
                    .as_deref()
                    .is_some_and(|identity| package_fits(identity, &format!("{model}_0")))
            })
        };
        let mut targets: Vec<FlashTarget> = self
            .devices
            .iter()
            .filter(|device| device.flash.is_none() && compatible(device))
            .map(|device| FlashTarget::Midi {
                name: device.name.clone(),
                rescue: false,
            })
            .collect();
        if self.rescue {
            targets.extend(self.rescue_ports.iter().map(|port| FlashTarget::Midi {
                name: port.clone(),
                rescue: true,
            }));
        }
        for unit in self.recovery.units() {
            let Some(probe) = &unit.probe else { continue };
            if unit.busy {
                continue;
            }
            let fits = match package_model {
                Some("FM-1") => probe.model == "FM-1",
                Some(model) => probe.model.starts_with(model),
                None => true,
            };
            if fits {
                targets.push(FlashTarget::Recovery { path: unit.path });
            }
        }
        // Any Cardputer can store any package; the card's own screen flashes the
        // FM-1s it serves.
        targets.extend(
            self.cardputers
                .targets()
                .into_iter()
                .map(|(name, host)| FlashTarget::Cardputer { name, host }),
        );
        match targets.len() {
            0 => self.say(if self.rescue {
                "no MIDI port, download-mode unit or Cardputer in sight".to_string()
            } else {
                "no matching unit on USB or Cardputer on the network — R offers every MIDI port as a rescue target"
                    .to_string()
            }),
            1 => self.start_flash(&targets[0], &pick),
            _ => self.popup = Some(Popup::FlashTarget(0, targets, pick)),
        }
    }

    /// Flash the package to a live/rescue MIDI target, a raw download-mode unit, or
    /// copy it onto a LAN Cardputer.
    pub fn start_flash(&mut self, target: &FlashTarget, pick: &FirmwarePick) {
        let (name, rescue) = match target {
            FlashTarget::Midi { name, rescue } => (name.as_str(), *rescue),
            FlashTarget::Recovery { path } => {
                let firmware = self
                    .firmwares
                    .iter()
                    .find(|firmware| {
                        fm1_performer::firmware_picker::pick_of(firmware).as_ref() == Some(pick)
                    })
                    .cloned();
                match pick.bytes(self.store.as_ref()) {
                    Ok(bytes) => {
                        if let Some(firmware) = firmware {
                            self.recovery_pending.insert(path.clone(), firmware);
                        }
                        self.recovery.flash(path, bytes, self.store.clone());
                    }
                    Err(error) => self.say(error),
                }
                self.popup = None;
                return;
            }
            FlashTarget::Cardputer { name, host } => {
                self.send_to_cardputer(host.clone(), name.clone(), pick);
                self.popup = None;
                return;
            }
        };
        match pick.bytes(self.store.as_ref()) {
            Ok(bytes) => {
                if let Some(firmware) = self.firmwares.iter().find(|firmware| {
                    fm1_performer::firmware_picker::pick_of(firmware).as_ref() == Some(pick)
                }) {
                    self.flash_install.start(firmware.clone());
                }
                if rescue {
                    self.hardware.rescue_flash(name, bytes);
                } else {
                    self.hardware.flash(name, bytes);
                }
                self.flash_dismissed = false;
            }
            Err(e) if rescue => self.hardware.report_board(e),
            Err(e) => self.hardware.report(name, e),
        }
        self.popup = None;
    }

    /// Copy the picked package onto a running Cardputer's SD card. The upload runs
    /// on its own thread; the flash modal shows its phase and failure, and the
    /// footer reports success.
    fn send_to_cardputer(&mut self, host: String, device: String, pick: &FirmwarePick) {
        let Some(firmware) = self
            .firmwares
            .iter()
            .find(|firmware| pick_of(firmware).as_ref() == Some(pick))
            .cloned()
        else {
            self.say("that firmware left the library".to_string());
            return;
        };
        let bytes = match pick.bytes(self.store.as_ref()) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.say(error);
                return;
            }
        };
        let file = crate::cardputers::file_name(&firmware, pick);
        let metadata = fm1_cardputer::UploadMetadata {
            title: firmware.name.clone(),
            author: firmware.byline.clone(),
            version: firmware.version.clone(),
            description: firmware.description.clone(),
            tags: firmware.tags.join(" "),
        };
        let board = self.cardputer_board.clone();
        let note = self.cardputer_note.clone();
        if let Ok(mut state) = board.lock() {
            *state = Some(FlashState {
                step: format!("sending {} to {device}…", firmware.name),
                progress: None,
                error: false,
                log: vec![format!("{file} → {host}")],
            });
        }
        self.flash_dismissed = false;

        let failed_board = board.clone();
        let start_board = board.clone();
        let failed_device = device.clone();
        let failed_file = file.clone();
        let sent_file = file.clone();
        let spawned = std::thread::Builder::new()
            .name("fm1-tty-cardputer".into())
            .spawn(move || match fm1_cardputer::upload(&host, &file, &bytes, &metadata) {
                Ok(reply) if reply.ok => {
                    if let Ok(mut state) = board.lock() {
                        *state = None;
                    }
                    if let Ok(mut note) = note.lock() {
                        *note = Some(format!(
                            "sent {sent_file} to {device} ({} bytes)",
                            reply.size
                        ));
                    }
                }
                Ok(reply) => {
                    if let Ok(mut state) = failed_board.lock() {
                        *state = Some(FlashState {
                            step: format!("could not send to {failed_device}"),
                            progress: None,
                            error: true,
                            log: vec![format!(
                                "{}: the card refused it ({} {})",
                                failed_file, reply.name, reply.product
                            )],
                        });
                    }
                }
                Err(error) => {
                    if let Ok(mut state) = failed_board.lock() {
                        *state = Some(FlashState {
                            step: format!("could not send to {failed_device}"),
                            progress: None,
                            error: true,
                            log: vec![format!("{failed_file}: {error}")],
                        });
                    }
                }
            });
        if let Err(error) = spawned {
            if let Ok(mut state) = start_board.lock() {
                *state = None;
            }
            self.say(format!("could not start the Cardputer upload: {error}"));
        }
    }
}
