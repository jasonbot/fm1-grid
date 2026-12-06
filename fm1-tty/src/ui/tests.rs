use super::*;
use ratatui::buffer::Buffer;
use ratatui::widgets::{ListState, StatefulWidget};

fn firmware(description: &str) -> Firmware {
    Firmware {
        name: "Felucca".to_string(),
        byline: "author".to_string(),
        version: "1.2".to_string(),
        description: description.to_string(),
        tags: Vec::new(),
        device: FirmwareDevice::Fm1,
        upgradable: false,
        status: Status::Available,
        website: None,
        source_url: None,
        source: FirmwareSource::Builtin,
    }
}

#[test]
fn flash_picker_shows_the_usb_path() {
    let row = DeviceRow {
        name: "24:0 FM-1:MIDI 1".to_string(),
        port: "FM-1 MIDI 1".to_string(),
        number: Some(24),
        usb: Some("1-2.4".to_string()),
        identity: Some("FM-1_916".to_string()),
        display: "Felucca".to_string(),
        flash: None,
        outcome: None,
    };
    let label = flash_target_text(&row.name, Some(&row));
    assert!(label.contains("usb 1-2.4"), "{label}");
    let mut other = row.clone();
    other.usb = Some("1-2.3".to_string());
    assert_ne!(label, flash_target_text(&other.name, Some(&other)));
}

#[test]
fn library_row_shows_the_smk_submodel() {
    let mut firmware = firmware("desc");
    firmware.device = FirmwareDevice::Smk37;
    firmware.tags = vec!["SMK-37 Pro".to_string()];
    let item = library_row(&firmware, None, 0, 80);
    let area = Rect::new(0, 0, 80, 2);
    let mut buf = Buffer::empty(area);
    let mut state = ListState::default();
    StatefulWidget::render(List::new([item]), area, &mut buf, &mut state);
    let line = (0..80).map(|x| buf[(x, 0)].symbol()).collect::<String>();
    assert!(line.contains("SMK-37 Pro"));
}

#[test]
fn library_row_puts_the_install_count_on_the_far_right() {
    let item = library_row(&firmware("desc"), None, 3, 60);
    let area = Rect::new(0, 0, 60, 2);
    let mut buf = Buffer::empty(area);
    let mut state = ListState::default();
    StatefulWidget::render(List::new([item]), area, &mut buf, &mut state);
    let line = (0..60).map(|x| buf[(x, 0)].symbol()).collect::<String>();
    assert!(line.trim_end().ends_with("3×"), "{line:?}");
}

#[test]
fn library_row_puts_the_description_on_a_second_dim_line() {
    let item = library_row(&firmware(&"x".repeat(100)), None, 0, 40);
    assert_eq!(item.height(), 2);

    let area = Rect::new(0, 0, 40, 2);
    let mut buf = Buffer::empty(area);
    let mut state = ListState::default();
    StatefulWidget::render(List::new([item]), area, &mut buf, &mut state);

    let text = |y: u16| (0..40).map(|x| buf[(x, y)].symbol()).collect::<String>();
    assert!(text(0).contains("Felucca 1.2"));
    assert_eq!(text(1), format!(" {}", "x".repeat(39)));
    assert_eq!(buf[(0, 1)].fg, DIM);
}
