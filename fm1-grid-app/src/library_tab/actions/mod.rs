use super::*;

/// Whether the row can offer Flash To…. SMK-37 rows are allowed; the target menu
/// limits them to live units.
pub(super) fn flashable(firmware: &Firmware, pick: Option<&FirmwarePick>) -> bool {
    pick.is_some() && firmware.status == Status::Available
}

impl GridApp {
    /// The Library tab's content: the grouped list, then the add-file form.
    pub(crate) fn library_tab(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let needle = self.lib_form.filter.read(cx).value().trim().to_string();
        // `list()` folds finished downloads in and re-stats missing files (throttled);
        // calling it here keeps those side effects, then the cached stream below only
        // rebuilds when its view, the filter or the favorites moved.
        self.library.list();
        self.ensure_lib_stream(&needle);
        let view = Rc::clone(&self.lib_view);
        let items = Rc::clone(&self.lib_items);
        let sizes = Rc::clone(&self.lib_sizes);

        // A freshly downloaded firmware jumps into the Installed section; bring it
        // into view. Set by the Download button; clears when hit. (A filter hiding
        // the row just delays the scroll until the filter clears.)
        if let Some(target) = self.lib_scroll_to.clone() {
            let hit = items.iter().position(|item| match item {
                LibItem::Row(ix) => {
                    let firmware = &view[*ix];
                    firmware.name == target && section_of(firmware) == Section::Installed
                }
                _ => false,
            });
            if let Some(ix) = hit {
                self.lib_scroll.scroll_to_item(ix, ScrollStrategy::Center);
                self.lib_scroll_to = None;
            }
        }

        let devices = self.device_filter;
        let device_label = devices.label();
        let device_app = cx.entity().clone();
        v_flex()
            .size_full()
            .child(
                h_flex()
                    .w_full()
                    .px_2()
                    .pt_2()
                    .gap_2()
                    .items_center()
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.lib_form.filter)
                                .id("library-filter")
                                .prefix(Icon::new(IconName::Search).xsmall()),
                        ),
                    )
                    .child(
                        // Medium, like the filter input beside it.
                        Button::new("library-devices")
                            .label(device_label)
                            .icon(Icon::new(Lucide::ListFilter))
                            .outline()
                            .tooltip("Which device family the library lists")
                            .dropdown_menu({
                                let app = device_app.clone();
                                move |menu, _, _| {
                                    let mut menu = menu;
                                    for choice in DeviceFilter::ALL {
                                        let app = app.clone();
                                        let on = choice == devices;
                                        menu = menu.item(
                                            PopupMenuItem::new(choice.label()).checked(on).on_click(
                                                move |_, _, cx| {
                                                    app.update(cx, |this, cx| {
                                                        this.device_filter = choice;
                                                        this.library
                                                            .set_device_filter(Some(choice));
                                                        this.shared_dirty.device_filter = true;
                                                        this.save_session(cx);
                                                        cx.notify();
                                                    });
                                                },
                                            ),
                                        );
                                    }
                                    menu
                                }
                            }),
                    ),
            )
            .child(
                // The scrollbar pins to this outer element; the scrolling virtual
                // list is inside it (stacking them on one element scrolled the bar
                // away).
                div()
                    .id("library-list")
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .vertical_scrollbar(&self.lib_scroll)
                    // PgUp/PgDn scroll by the viewport; record it.
                    .on_prepaint({
                        let app = cx.entity().clone();
                        move |bounds, _, cx| {
                            let height: f32 = bounds.size.height.into();
                            app.update(cx, |this, _| this.lib_view_h = height);
                        }
                    })
                    .child(
                        v_virtual_list(cx.entity().clone(), "library-items", sizes, {
                            let items = Rc::clone(&items);
                            let view = Rc::clone(&view);
                            move |this, range, _window, cx| {
                                range
                                    .map(|ix| this.lib_item(&items[ix], &view, cx))
                                    .collect()
                            }
                        })
                        .track_scroll(&self.lib_scroll)
                        // The scrollbar overlays the list's right edge (16 px,
                        // gpui-base's WIDTH); keep the content out from under it.
                        .p_2()
                        .pr(px(16.0)),
                    ),
            )
            .child(self.library_add_form(window, cx))
    }
    /// Rebuild the flattened row stream and its size table when an input moves.
    /// Favorites sort first within each section.
    pub(super) fn ensure_lib_stream(&mut self, needle: &str) {
        let key = (
            self.library.view_generation(),
            self.library.generation(),
            needle.to_string(),
            self.favorites_rev,
            self.device_filter,
        );
        if self.lib_stream_key.as_ref() == Some(&key) {
            return;
        }
        let view: Vec<Firmware> = self.library.list().to_vec();
        let items = flatten_library(
            &view,
            needle,
            &self.favorites,
            &self.favorite_glyphs,
            self.device_filter,
        );
        let sizes: Vec<Size<Pixels>> = items
            .iter()
            .map(|item| size(px(0.0), item.height()))
            .collect();

        self.lib_view = Rc::new(view);
        self.lib_sizes = Rc::new(sizes);
        self.lib_items = Rc::new(items);
        self.lib_stream_key = Some(key);
    }
}

mod items;
mod add_form;
