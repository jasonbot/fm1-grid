use super::*;
use fm1_performer::builtin::BUILTINS;
use fm1_performer::hardware::device_type;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::WindowExt;

/// Whether a live unit can take this package. A plain/unknown unit never matches.
pub(super) fn unit_accepts(firmware: &Firmware, identity: Option<&str>) -> bool {
let package_model = match firmware.device {
    FirmwareDevice::Fm1 => Some("FM-1"),
    FirmwareDevice::Smk37 => firmware.variant(),
};
package_model.is_none_or(|model| {
    identity.is_some_and(|identity| {
        fm1_performer::hardware::package_fits(identity, &format!("{model}_0"))
    })
})
}

impl GridApp {

    /// The Flash To… dropdown: live flashable units, then powered-off unpinned panes.
    pub(super) fn flash_to_menu(
        &mut self,
        firmware: &Firmware,
        pick: Option<FirmwarePick>,
        flashable: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = firmware.name.clone();
        let installed = firmware.clone();
        let units: Vec<(String, Option<&'static str>)> = self
            .hardware
            .devices()
            .iter()
            .filter(|row| row.flash.is_none() && unit_accepts(firmware, row.identity.as_deref()))
            .map(|row| (row.name.clone(), row.identity.as_deref().and_then(device_type)))
            .collect();
        // Every pane is listed; one that is on or pinned is disabled with the reason,
        // so "no target" never hides why a pane cannot take a flash.
        let panes: Vec<(usize, &'static str)> = (0..fm1_performer::MAX_SLOTS)
            .map(|slot| {
                let reason = if self.powered[slot] {
                    "power it off first"
                } else if self.slots[slot].pinned {
                    "unpin it first"
                } else {
                    ""
                };
                (slot, reason)
            })
            .collect();
        let cardputers = if self.cardputers_enabled {
            self.cardputers.targets()
        } else {
            Vec::new()
        };
        let networked = !cardputers.is_empty();
        // Both boards run in a pane now (the package's identity picks the panel), so
        // a pane is a target for FM-1 and SMK-37 firmware alike. Any Cardputer can
        // store any package on its SD card.
        let has_targets = !units.is_empty() || !panes.is_empty() || networked;
        let app = cx.entity().clone();
        Button::new(format!("lib-flash-{name}"))
            .label("Flash To…")
            .icon(Icon::new(Lucide::Zap))
            .small()
            .ghost()
            .rounded_none()
            .disabled(!flashable || !has_targets)
            .when(!(flashable && has_targets), |button| {
                button.tooltip(
                    "Flashable needs the package at hand (builtin, on disk, or downloaded) \
                     and a target (a live unit on USB, a powered-off unpinned pane, or a \
                     Cardputer on the network)",
                )
            })
            .dropdown_menu(move |menu, _, _| {
                let mut menu = menu;
                let Some(pick) = pick.clone() else {
                    return menu;
                };
                for (unit, kind) in &units {
                    let app = app.clone();
                    let unit = unit.clone();
                    let kind = *kind;
                    let pick = pick.clone();
                    let firmware = installed.clone();
                    let label = kind.map_or_else(
                        || format!("USB: {unit}"),
                        |kind| format!("USB: {unit} ({kind})"),
                    );
                    menu = menu.item(PopupMenuItem::new(label).on_click(
                        move |_, window, cx| {
                            let unit = unit.clone();
                            let pick = pick.clone();
                            let firmware = firmware.clone();
                            app.update(cx, |this, cx| {
                                this.flash_to_unit(unit, &firmware, pick, window, cx)
                            });
                        },
                    ));
                }
                for (slot, reason) in &panes {
                    let app = app.clone();
                    let (slot, reason) = (*slot, *reason);
                    let pick = pick.clone();
                    let label = if reason.is_empty() {
                        format!("Pane {}", slot + 1)
                    } else {
                        format!("Pane {} — {reason}", slot + 1)
                    };
                    menu = menu.item(
                        PopupMenuItem::new(label).disabled(!reason.is_empty()).on_click(
                            move |_, window, cx| {
                                let pick = pick.clone();
                                app.update(cx, |this, cx| {
                                    this.flash_to_slot(slot, pick, window, cx)
                                });
                            },
                        ),
                    );
                }
                for (cardputer, host) in &cardputers {
                    let app = app.clone();
                    let cardputer = cardputer.clone();
                    let host = host.clone();
                    let pick = pick.clone();
                    let firmware = installed.clone();
                    menu = menu.item(
                        PopupMenuItem::new(format!("Cardputer: {cardputer} ({host})")).on_click(
                            move |_, window, cx| {
                                let host = host.clone();
                                let cardputer = cardputer.clone();
                                let pick = pick.clone();
                                let firmware = firmware.clone();
                                app.update(cx, |this, cx| {
                                    this.send_to_cardputer(
                                        host,
                                        cardputer,
                                        &firmware,
                                        pick,
                                        window,
                                        cx,
                                    )
                                });
                            },
                        ),
                    );
                }
                menu
            })
            .into_any_element()
    }
    /// Flash a library firmware to a live FM-1 unit: the blocking dialog shows the
    /// flash board's progress and message log.
    pub(crate) fn flash_to_unit(
        &mut self,
        unit: String,
        firmware: &Firmware,
        pick: FirmwarePick,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match pick.bytes(self.store.as_ref()) {
            Ok(bytes) => {
                self.flash_install.start(firmware.clone());
                self.hardware.flash(&unit, bytes);
                crate::flash_dialog::FlashDialog::open(
                    cx.entity(),
                    window,
                    cx,
                    &firmware.name,
                );
            }
            Err(e) => self.hardware.report(&unit, e),
        }
    }
    /// Copy a library firmware onto a running Cardputer's SD card. The sent
    /// package is named after its local file; the completion notification
    /// replaces the "sending" one.
    pub(crate) fn send_to_cardputer(
        &mut self,
        host: String,
        device: String,
        firmware: &Firmware,
        pick: FirmwarePick,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let file = cardputer_file_name(firmware, &pick);
        let key = format!("{host}:{file}");
        let bytes = match pick.bytes(self.store.as_ref()) {
            Ok(bytes) => bytes,
            Err(error) => {
                window.push_notification(
                    Notification::error(format!(
                        "Could not copy {} to {}: {error}",
                        firmware.name, device
                    ))
                    .title("Cardputer firmware")
                    .id1::<crate::app::CardputerSendNotification>(key),
                    cx,
                );
                return;
            }
        };
        let metadata = fm1_cardputer::UploadMetadata {
            title: firmware.name.clone(),
            author: firmware.byline.clone(),
            version: firmware.version.clone(),
            description: firmware.description.clone(),
            tags: firmware.tags.join(" "),
        };
        let Some(id) = self.cardputers.send(
            host,
            device.clone(),
            firmware.name.clone(),
            file,
            bytes,
            metadata,
        ) else {
            // The send thread failed to start; its event reports the error.
            return;
        };
        // Uploads queue behind one another; the toast stays until this copy's
        // completion event replaces it. The identity is the copy, not the file,
        // so two queued copies of the same package keep separate toasts.
        window.push_notification(
            Notification::info(format!("Sending {} to {}…", firmware.name, device))
                .title("Cardputer firmware")
                .id1::<crate::app::CardputerSendNotification>(id)
                .autohide(false),
            cx,
        );
    }
    /// Flash a library firmware to a grid pane: install it and power the pane on.
    pub(crate) fn flash_to_slot(
        &mut self,
        slot: usize,
        pick: FirmwarePick,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.install_pick(slot, pick);
        self.set_power(slot, true);
        self.refresh_firmware_combos(window, cx);
        self.active_tab = 0;
        cx.notify();
    }
}

/// The name the Cardputer stores one package under. Every source goes through
/// `safe_file_name`, so a local file or hub name cannot carry a FAT32-hostile
/// character; a blob key with a hash suffix falls back to the display name.
pub(super) fn cardputer_file_name(firmware: &Firmware, pick: &FirmwarePick) -> String {
    let candidate = match pick {
        FirmwarePick::Builtin(index) => Some(BUILTINS[*index].file.to_string()),
        FirmwarePick::File(path) => path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned()),
        FirmwarePick::HubBlob(key) => key
            .rsplit('/')
            .next()
            .filter(|name| name.to_ascii_lowercase().ends_with(".fwsc"))
            .map(str::to_string),
    };
    fm1_cardputer::safe_file_name(&candidate.unwrap_or_else(|| {
        format!("{}-{}", firmware.name, firmware.version)
    }))
}
