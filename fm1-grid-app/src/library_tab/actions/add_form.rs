//! The Library tab's add-file form at the bottom of the list.

use super::*;

impl GridApp {
    /// The add-file form at the bottom of the list.
    pub(super) fn library_add_form(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (dim, border) = {
            let theme = cx.theme();
            (theme.muted_foreground, theme.border)
        };
        let chosen = self
            .lib_form
            .file
            .as_ref()
            .map(|path| path.display().to_string());
        let ready = self.lib_form.file.is_some();

        h_flex()
            .w_full()
            .flex_wrap()
            .items_center()
            .gap_2()
            .p_2()
            .border_t_1()
            .border_color(border)
            .child(
                Button::new("lib-add-file")
                    .label("Add file…")
                    .icon(Icon::new(Lucide::FilePlus))
                    .small()
                    .on_click(cx.listener(|this, _, window, cx| {
                        let Some(path) = rfd::FileDialog::new()
                            .set_title("Choose an FM-1 firmware")
                            .add_filter("FM-1 firmware", &["fwsc", "bin", "xip"])
                            .add_filter("All files", &["*"])
                            .pick_file()
                        else {
                            return;
                        };
                        // Pre-fill the name from the file when the field is empty.
                        if this.lib_form.name.read(cx).value().trim().is_empty() {
                            let stem = path
                                .file_stem()
                                .map(|s| s.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            this.lib_form
                                .name
                                .update(cx, |state, cx| state.set_value(stem, window, cx));
                        }
                        this.lib_form.file = Some(path);
                        cx.notify();
                    })),
            )
            .when_some(chosen, |el, path| {
                el.child(
                    div()
                        .text_size(px(10.0))
                        .text_color(dim)
                        .max_w(px(220.0))
                        .truncate()
                        .child(path),
                )
            })
            .child(div().w(px(140.0)).child(Input::new(&self.lib_form.name)))
            .child(div().w(px(90.0)).child(Input::new(&self.lib_form.version)))
            .child(
                div()
                    .w(px(220.0))
                    .flex_1()
                    .min_w(px(140.0))
                    .child(Input::new(&self.lib_form.description)),
            )
            .child(
                Button::new("lib-add-save")
                    .label("Save")
                    .icon(Icon::new(Lucide::Save))
                    .small()
                    .primary()
                    .disabled(!ready)
                    .on_click(cx.listener(|this, _, window, cx| {
                        let Some(path) = this.lib_form.file.take() else {
                            return;
                        };
                        let name = this.lib_form.name.read(cx).value().trim().to_string();
                        let version = this.lib_form.version.read(cx).value().trim().to_string();
                        let description = this
                            .lib_form
                            .description
                            .read(cx)
                            .value()
                            .trim()
                            .to_string();
                        this.library.import_file(
                            path.to_string_lossy().as_ref(),
                            if name.is_empty() { "imported" } else { &name },
                            &version,
                            &description,
                        );
                        for field in [
                            &this.lib_form.name,
                            &this.lib_form.version,
                            &this.lib_form.description,
                        ] {
                            field.update(cx, |state, cx| state.set_value("", window, cx));
                        }
                        this.refresh_firmware_combos(window, cx);
                        cx.notify();
                    })),
            )
    }
}
