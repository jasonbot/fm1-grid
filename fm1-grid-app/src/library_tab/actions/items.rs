//! The Library list's rows: the firmware item, the hub-status header and the grouped
//! stream they build.

use super::*;

impl GridApp {
    /// One item of the flattened stream, rendered at its pinned height.
    pub(super) fn lib_item(
        &mut self,
        item: &LibItem,
        view: &[Firmware],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match item {
            LibItem::Header(header) => {
                let (dim, border) = {
                    let theme = cx.theme();
                    (theme.muted_foreground, theme.border)
                };
                v_flex()
                    .w_full()
                    .h(LIB_HEADER_H)
                    .justify_end()
                    .child(
                        div()
                            .w_full()
                            .pb_1()
                            .text_size(px(9.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(dim)
                            .child(*header)
                            .border_b_1()
                            .border_color(border),
                    )
                    .into_any_element()
            }
            LibItem::Row(view_ix) => match view.get(*view_ix).cloned() {
                Some(firmware) => self.library_item(&firmware, cx),
                // The view is fixed while the cached stream is valid; a missing row
                // costs one blank item rather than a panic.
                None => div().w_full().h(LIB_ROW_H).into_any_element(),
            },
            LibItem::Empty => {
                let dim = cx.theme().muted_foreground;
                let needle = self.lib_form.filter.read(cx).value().trim().to_lowercase();
                div()
                    .w_full()
                    .h(LIB_EMPTY_H)
                    .text_size(px(11.0))
                    .text_color(dim)
                    .child(if needle.is_empty() {
                        "No firmwares? That can't be right."
                    } else {
                        "No firmware matches the filter."
                    })
                    .into_any_element()
            }
            LibItem::HubStatus => div()
                .w_full()
                .h(LIB_STATUS_H)
                .overflow_hidden()
                .child(self.hub_status_item(cx))
                .into_any_element(),
        }
    }
    /// The list's last item: the hub's fetch status — a spinner while it loads, then
    /// the Download All toggle and Reload ("Retry" after a failure) as one group.
    pub(super) fn hub_status_item(&mut self, cx: &mut Context<Self>) -> AnyElement {
        use fm1_performer::library::HubStatus;
        let (dim, danger, border) = {
            let theme = cx.theme();
            (theme.muted_foreground, theme.danger, theme.border)
        };
        let status = self.library.hub_status();
        let loading = matches!(status, HubStatus::Loading);
        let failed = matches!(status, HubStatus::Failed(_));

        let text = match &status {
            HubStatus::Loading => "checking the FM-1 Firmware Hub…".to_string(),
            HubStatus::Failed(e) => format!("the hub didn't answer: {e}"),
            HubStatus::Idle => {
                let n = self.library.hub_len();
                if n > 0 {
                    format!("{n} firmwares on the hub")
                } else {
                    "the hub hasn't been checked".to_string()
                }
            }
        };

        h_flex()
            .id("hub-status")
            .test_support()
            .w_full()
            .items_center()
            .gap_2()
            .pt_2()
            .child(div().w(px(14.0)).h(px(14.0)).child(if loading {
                Spinner::new().into_any_element()
            } else {
                div()
                    .size_full()
                    .rounded_full()
                    .bg(if failed { danger } else { dim })
                    .into_any_element()
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(10.0))
                    .text_color(if failed { danger } else { dim })
                    .child(text),
            )
            .child(action_group(
                vec![
                    // Download All is a toggle: while on, the tick walks the list,
                    // downloading one item at a time (see GridApp::tick).
                    Button::new("hub-download-all")
                        .label("Download All")
                        .icon(Icon::new(Lucide::Download))
                        .xsmall()
                        .ghost()
                        .rounded_none()
                        .selected(self.download_all)
                        .toggled(self.download_all)
                        .tooltip(
                            "Download every downloadable or upgradable firmware, one at a time",
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.download_all = !this.download_all;
                            // Turning it on sweeps at once (and retries what failed
                            // last time); from there the tick's pump only advances
                            // on a finished download or a hub swap.
                            this.library.set_download_all(this.download_all);
                            this.shared_dirty.download_all = true;
                            this.save_session(cx);
                            cx.notify();
                        }))
                        .into_any_element(),
                    // Reload shows pressed while the fetch is in flight.
                    Button::new("hub-reload")
                        .label(if failed { "Retry" } else { "Reload" })
                        .icon(Icon::new(Lucide::RefreshCw))
                        .xsmall()
                        .ghost()
                        .rounded_none()
                        .selected(loading)
                        .toggled(loading)
                        .disabled(loading)
                        .tooltip("Fetch every online listing again")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.library.reload_hub();
                            cx.notify();
                        }))
                        .into_any_element(),
                ],
                border,
            ))
            .into_any_element()
    }
    /// One firmware row: name + pills over byline + description, then the actions.
    pub(super) fn library_item(&mut self, firmware: &Firmware, cx: &mut Context<Self>) -> AnyElement {
        let (ink, dim, border, warning) = {
            let theme = cx.theme();
            (
                theme.foreground,
                theme.muted_foreground,
                theme.border,
                theme.warning,
            )
        };
        let firmware = firmware.clone();
        let name = firmware.name.clone();
        let last_installed = self.library.last_installed_date(&firmware);
        let pick = pick_of(&firmware);
        let flashable = flashable(&firmware, pick.as_ref());
        let downloading = firmware.status == Status::Downloading;
        let percent = self.library.download_percent(&firmware);

        // The pills: the favorite glyph (★ by default, ☆ when not a favorite) first,
        // then one per tag, then the device. A tag pill click toggles the tag's words
        // in the filter box. One row only — a taller wrap would break the row's fixed
        // height; extras clip instead.
        let favorite = self.favorites.contains(&favorite_key(&firmware.name));
        let glyph = fav_glyph(&self.favorite_glyphs, &firmware.name, favorite).to_string();
        // A NoThanks favorite greys its row out.
        let no_thanks = favorite && glyph == NO_THANKS_GLYPH;
        let installs = firmware
            .tags
            .iter()
            .filter(|tag| tag.starts_with("installs: "))
            .cloned();
        let tags = std::iter::once(glyph.clone())
            .chain(installs)
            .chain(
                firmware
                    .tags
                    .iter()
                    .filter(|tag| !tag.starts_with("installs: "))
                    .cloned(),
            );
        // The pill hues follow the theme: the accent for the computed families,
        // the primary otherwise. Same tag, same slice of the wheel.
        let base = if matches!(
            self.theme_id.as_str(),
            crate::theme::INFLUENZA | crate::theme::MELTYSAND | crate::theme::VISUALIA
        ) {
            crate::themes::color(crate::themes::accent(&self.accent))
        } else {
            cx.theme().primary
        };
        let palette = tag_palette(base);
        let mut pills = h_flex().gap_1().flex_nowrap().min_w_0().overflow_hidden();
        // The upgrade marker leads the pill row so a long tag list can't clip it.
        if firmware.upgradable {
            pills = pills.child(
                div()
                    .flex_none()
                    .rounded_full()
                    .px(px(6.0))
                    .py(px(1.0))
                    .text_size(px(9.0))
                    .bg(warning.opacity(0.16))
                    .text_color(warning)
                    .child("↑ upgrade"),
            );
        }
        for tag in tags {
            let color = palette[tag_index(&tag)];
            let id_tag = tag.clone();
            pills = pills.child(
                div()
                    .id(("lib-tag", pill_id(&firmware.name, &id_tag)))
                    .test_support()
                    .rounded_full()
                    .px(px(6.0))
                    .py(px(1.0))
                    .text_size(px(9.0))
                    .bg(color.opacity(0.16))
                    .text_color(color)
                    .cursor_pointer()
                    .hover(move |el| el.bg(color.opacity(0.3)))
                    .tooltip(|window, cx| {
                        Tooltip::new("Toggle this tag in the filter").build(window, cx)
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let text = this.lib_form.filter.read(cx).value().to_string();
                        let next = toggle_tag(&text, &tag);
                        this.lib_form.filter.update(cx, |state, cx| {
                            state.set_value(next, window, cx);
                        });
                        this.refocus(window, cx);
                        cx.notify();
                    }))
                    .child(id_tag),
            );
        }
        let device = match firmware.device {
            FirmwareDevice::Fm1 => "FM-1".to_string(),
            // The model (Pro, Elite, MKE-P37) is the variant tag.
            FirmwareDevice::Smk37 => firmware.variant().unwrap_or("SMK-37").to_string(),
        };
        pills = pills.child(
            div()
                .rounded_full()
                .px(px(6.0))
                .py(px(1.0))
                .text_size(px(9.0))
                .bg(cx.theme().muted)
                .text_color(dim)
                .child(device),
        );

        // The favorite toggle + glyph menu, promoted to the title row and sized
        // large: the glyph pill in the tag row stays its searchable readout.
        let favorite_control = {
            let name = name.clone();
            let glyph = glyph.clone();
            let star_name = name.clone();
            let star = Button::new(format!("lib-fav-{star_name}"))
                .label(glyph.clone())
                .large()
                .ghost()
                .rounded_none()
                .px_1()
                .selected(favorite)
                .toggled(favorite)
                .tooltip(if favorite {
                    "Drop the favorite"
                } else {
                    "Mark as a favorite (its glyph pill filters the list)"
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_favorite(&star_name, cx);
                    cx.notify();
                }))
                .into_any_element();

            let current = glyph.clone();
            let app = cx.entity().clone();
            let caret = Button::new(format!("lib-fav-glyph-{name}"))
                .icon(Icon::new(Lucide::ChevronDown))
                .small()
                .ghost()
                .rounded_none()
                .px_1()
                .tooltip("Choose the favorite's glyph")
                .dropdown_menu(move |menu, _, _| {
                    let mut menu = menu;
                    for glyph in GLYPHS {
                        let app = app.clone();
                        let name = name.clone();
                        let shown = glyph.to_string();
                        menu = menu.item(
                            PopupMenuItem::new(glyph)
                                .checked(current == shown)
                                .on_click(move |_, _, cx| {
                                    app.update(cx, |this, cx| {
                                        this.set_favorite_glyph(&name, &shown, cx);
                                        cx.notify();
                                    });
                                }),
                        );
                    }
                    menu
                })
                .into_any_element();

            // The same fused, border-only chrome as the row's action group: two
            // ghost hit areas divided by a hairline, no fill of its own.
            action_group(vec![star, caret], border)
        };

        // The actions as one fused group: the website/source link pair (disabled when
        // the listing carries no such link), Remove (never builtins, and only when
        // the package is at hand), Download (hub offers; its percent while in
        // flight), Flash To…
        let locally = pick.is_some() && firmware.status == Status::Available;
        let mut buttons: Vec<AnyElement> = Vec::new();
        for (kind, label, icon, url) in [
            ("website", "Web site", Lucide::Globe, &firmware.website),
            ("source", "Github", Lucide::Github, &firmware.source_url),
        ] {
            let url = url.clone();
            buttons.push(
                Button::new(format!("lib-{kind}-{name}"))
                    .label(label)
                    .icon(Icon::new(icon))
                    .small()
                    .ghost()
                    .rounded_none()
                    .disabled(url.is_none())
                    .tooltip(match &url {
                        Some(url) => format!("Open the {kind}: {url}"),
                        None => format!("No {kind} link known"),
                    })
                    .on_click(move |_, _, cx| {
                        if let Some(url) = &url {
                            cx.open_url(url);
                        }
                    })
                    .into_any_element(),
            );
        }
        if !matches!(firmware.source, FirmwareSource::Builtin) {
            let name = name.clone();
            buttons.push(
                Button::new(format!("lib-remove-{name}"))
                    .label("Remove")
                    .icon(Icon::new(Lucide::Trash))
                    .small()
                    .ghost()
                    .rounded_none()
                    .disabled(!locally)
                    .tooltip(if locally {
                        "Forget this firmware (the package stays on disk)"
                    } else {
                        "Only a firmware that's here can be removed"
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.remove_firmware(&name);
                        this.refresh_firmware_combos(window, cx);
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        // Hub offers download; a stored hub blob that's gone (or a web page saved by
        // the page-link bug) offers the download again. An upgradable entry takes the
        // newer hub package under its own name, so its button reads as an upgrade.
        let upgradable = firmware.upgradable;
        let downloadable = upgradable
            || match &firmware.source {
                FirmwareSource::Hub { blob: None, .. } => true,
                FirmwareSource::Hub { .. } => firmware.status == Status::Missing,
                _ => false,
            };
        if downloadable {
            if downloading {
                buttons.push(
                    Button::new(format!("lib-download-{name}"))
                        .label(format!("{}%", percent.unwrap_or(0)))
                        .icon(Icon::new(Lucide::Download))
                        .small()
                        .ghost()
                        .rounded_none()
                        .disabled(true)
                        .into_any_element(),
                );
            } else {
                let name = name.clone();
                let row = firmware.clone();
                buttons.push(
                    Button::new(format!("lib-download-{name}"))
                        .label(if upgradable { "Upgrade" } else { "Download" })
                        .icon(Icon::new(if upgradable {
                            Lucide::RefreshCw
                        } else {
                            Lucide::Download
                        }))
                        .small()
                        .ghost()
                        .rounded_none()
                        .tooltip(if upgradable {
                            "Download the newer FM-1 Firmware Hub version; it replaces this entry"
                        } else {
                            "Download from the FM-1 Firmware Hub into the library"
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.library.start_download(&row);
                            // On completion the row lands in Installed; scroll to it.
                            this.lib_scroll_to = Some(name.clone());
                            cx.notify();
                        }))
                        .into_any_element(),
                );
            }
        }
        buttons.push(self.flash_to_menu(&firmware, pick, flashable, cx));

        let mut line = String::new();
        if !firmware.byline.is_empty() {
            line.push_str(&format!("by {} — ", firmware.byline));
        }
        line.push_str(&firmware.description);

        // A row the Installed section just gained snaps in: a 6 px rise on the
        // spring curve, faded in over the first 120 ms. Settled entries are gone
        // from lib_added, so a resting row pays one map lookup.
        let (nudge, fade) = match self.lib_added.get(&firmware.name) {
            Some(at) => {
                let t = at.elapsed().as_secs_f32();
                ((1.0 - snap_in(t)) * 6.0, (t / 0.12).min(1.0))
            }
            None => (0.0, 1.0),
        };

        // Fixed height (the virtual list positions rows from LIB_ROW_H): the
        // description is one truncated line and overflow clips.
        v_flex()
            .w_full()
            .h(LIB_ROW_H)
            .overflow_hidden()
            .items_start()
            .gap_1()
            .py_1()
            .pt(px(4.0 + nudge))
            .opacity(fade * if no_thanks { 0.5 } else { 1.0 })
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .gap_2()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .min_w_0()
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(ink)
                                    .child(firmware.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(dim)
                                    .child(firmware.version.clone()),
                            )
                            .child(favorite_control),
                    )
                    .child(pills),
            )
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(10.5))
                            .text_color(dim)
                            .truncate()
                            .child(line),
                    )
                    .when_some(last_installed, |row, date| {
                        row.child(
                            div()
                                .flex_none()
                                .text_size(px(9.5))
                                .text_color(dim)
                                .child(format!("last installed {date} UTC")),
                        )
                    }),
            )
            .child(action_group(buttons, border))
            .into_any_element()
    }
}
