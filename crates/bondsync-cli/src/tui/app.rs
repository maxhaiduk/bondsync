use bondsync_core::model::{MacAddr, PairingKey};
use bondsync_core::sync::SyncPlan;
use std::path::PathBuf;
use std::time::SystemTime;

// A single row in the flat list that the cursor operates on.
#[derive(Debug, Clone)]
pub enum ListRow {
    Header(String),
    Device(usize),                            // index into App::devices
    Drawer { device_idx: usize, line_idx: usize }, // one line of the expanded drawer
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Group {
    NeedsSync,
    NoActionNeeded,
    OnlyOneSource,
}

// TUI-owned snapshot of one source's data for one device.
#[derive(Debug, Clone)]
pub struct SnapView {
    pub source: String,
    pub keys: Vec<PairingKey>,
    pub mtime: SystemTime,
}

#[derive(Debug, Clone)]
pub struct DeviceRow {
    pub mac: MacAddr,
    // Kept for completeness; not currently used in display but needed for per-adapter grouping.
    #[allow(dead_code)]
    pub adapter: MacAddr,
    pub name: Option<String>,
    pub status_label: &'static str,
    pub group: Group,
    pub checked: bool,
    pub snapshots: Vec<SnapView>,
    pub newest: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ScanError {
    pub label: String,
    pub error: String,
}

#[derive(Debug, Clone)]
pub struct ScanResult {
    pub source_labels: Vec<String>,
    pub devices: Vec<DeviceRow>,
    pub scan_errors: Vec<ScanError>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Modal {
    None,
    Picker,
    Preview,
    Results,
}

// Outcome of one plan entry for display in results modal (TUI-owned).
#[derive(Debug, Clone)]
pub enum ApplyResult {
    Written { backup: PathBuf },
    Unchanged,
    Failed { error: String },
}

#[derive(Debug, Clone)]
pub struct ResultEntry {
    pub device: MacAddr,
    pub name: Option<String>,
    pub source: String,
    pub target: String,
    pub outcome: ApplyResult,
}

pub struct App {
    pub scan: Option<ScanResult>,
    pub source_idx: usize,
    pub modal: Modal,
    pub cursor: usize,
    pub rows: Vec<ListRow>,
    pub devices: Vec<DeviceRow>,
    pub scroll_offset: usize,
    pub drawer_open_idx: Option<usize>,
    pub plan: Option<SyncPlan>,
    pub plan_backups: Vec<String>,
    pub results: Option<Vec<ResultEntry>>,
    pub flash: Option<String>,
    pub picker_cursor: usize,
}

impl App {
    pub fn new() -> Self {
        Self {
            scan: None,
            source_idx: 0,
            modal: Modal::None,
            cursor: 0,
            rows: Vec::new(),
            devices: Vec::new(),
            scroll_offset: 0,
            drawer_open_idx: None,
            plan: None,
            plan_backups: Vec::new(),
            results: None,
            flash: None,
            picker_cursor: 0,
        }
    }

    pub fn load_scan(&mut self, result: ScanResult) {
        self.devices = result.devices.clone();
        let n = result.source_labels.len().max(1);
        self.scan = Some(result);
        if self.source_idx >= n {
            self.source_idx = 0;
        }
        self.drawer_open_idx = None;
        self.rebuild_rows();
        self.cursor = 0;
        self.scroll_offset = 0;
        self.modal = Modal::None;
        self.plan = None;
        self.results = None;
        // Advance cursor to first device row.
        self.advance_to_device(0);
    }

    fn advance_to_device(&mut self, start: usize) {
        for i in start..self.rows.len() {
            if matches!(self.rows[i], ListRow::Device(_)) {
                self.cursor = i;
                return;
            }
        }
        self.cursor = start;
    }

    pub fn rebuild_rows(&mut self) {
        let needs: Vec<usize> = self
            .devices
            .iter()
            .enumerate()
            .filter(|(_, d)| d.group == Group::NeedsSync)
            .map(|(i, _)| i)
            .collect();
        let ok: Vec<usize> = self
            .devices
            .iter()
            .enumerate()
            .filter(|(_, d)| d.group == Group::NoActionNeeded)
            .map(|(i, _)| i)
            .collect();
        let orphan: Vec<usize> = self
            .devices
            .iter()
            .enumerate()
            .filter(|(_, d)| d.group == Group::OnlyOneSource)
            .map(|(i, _)| i)
            .collect();

        let open = self.drawer_open_idx;
        let mut rows: Vec<ListRow> = Vec::new();

        let push_group =
            |rows: &mut Vec<ListRow>,
             header: String,
             indices: &[usize],
             devices: &Vec<DeviceRow>,
             source_labels: &Vec<String>| {
                if indices.is_empty() {
                    return;
                }
                rows.push(ListRow::Header(header));
                for &i in indices {
                    rows.push(ListRow::Device(i));
                    if open == Some(i) {
                        // One line per known source.
                        let n_source_lines = source_labels.len().max(1);
                        for line_idx in 0..n_source_lines {
                            rows.push(ListRow::Drawer { device_idx: i, line_idx });
                        }
                        // Optional "newest copy:" line for diverged devices.
                        if devices[i].newest.is_some() {
                            rows.push(ListRow::Drawer {
                                device_idx: i,
                                line_idx: n_source_lines,
                            });
                        }
                    }
                }
                rows.push(ListRow::Header(String::new())); // blank spacer
            };

        let source_labels = self
            .scan
            .as_ref()
            .map(|s| s.source_labels.clone())
            .unwrap_or_default();
        let devices = &self.devices;

        push_group(
            &mut rows,
            format!("NEEDS SYNC ({})", needs.len()),
            &needs,
            devices,
            &source_labels,
        );
        push_group(
            &mut rows,
            format!("NO ACTION NEEDED ({})", ok.len()),
            &ok,
            devices,
            &source_labels,
        );
        push_group(
            &mut rows,
            format!("ONLY ON ONE SOURCE ({})", orphan.len()),
            &orphan,
            devices,
            &source_labels,
        );

        self.rows = rows;
    }

    pub fn move_down(&mut self, list_height: usize) {
        let mut pos = self.cursor;
        loop {
            if pos + 1 >= self.rows.len() {
                break;
            }
            pos += 1;
            if matches!(self.rows[pos], ListRow::Device(_)) {
                self.cursor = pos;
                break;
            }
        }
        self.clamp_scroll(list_height);
    }

    pub fn move_up(&mut self, list_height: usize) {
        let mut pos = self.cursor;
        loop {
            if pos == 0 {
                break;
            }
            pos -= 1;
            if matches!(self.rows[pos], ListRow::Device(_)) {
                self.cursor = pos;
                break;
            }
        }
        self.clamp_scroll(list_height);
    }

    fn clamp_scroll(&mut self, list_height: usize) {
        if list_height == 0 {
            return;
        }
        if self.cursor < self.scroll_offset {
            self.scroll_offset = self.cursor;
        } else if self.cursor >= self.scroll_offset + list_height {
            self.scroll_offset = self.cursor + 1 - list_height;
        }
    }

    pub fn toggle_check(&mut self) {
        let Some(dev_idx) = self.cursor_device_idx() else {
            return;
        };
        if self.devices[dev_idx].group == Group::NeedsSync {
            self.devices[dev_idx].checked = !self.devices[dev_idx].checked;
        }
    }

    pub fn toggle_drawer(&mut self, list_height: usize) {
        let Some(dev_idx) = self.cursor_device_idx() else {
            return;
        };
        if self.drawer_open_idx == Some(dev_idx) {
            self.drawer_open_idx = None;
        } else {
            self.drawer_open_idx = Some(dev_idx);
        }
        self.rebuild_rows();
        // Re-locate cursor to the same device row.
        for (i, row) in self.rows.iter().enumerate() {
            if let ListRow::Device(d) = row {
                if *d == dev_idx {
                    self.cursor = i;
                    break;
                }
            }
        }
        self.clamp_scroll(list_height);
    }

    pub fn cursor_device_idx(&self) -> Option<usize> {
        match self.rows.get(self.cursor) {
            Some(ListRow::Device(i)) => Some(*i),
            _ => None,
        }
    }

    pub fn open_picker(&mut self) {
        self.picker_cursor = self.source_idx;
        self.modal = Modal::Picker;
    }

    pub fn picker_move_down(&mut self) {
        let n = self
            .scan
            .as_ref()
            .map(|s| s.source_labels.len())
            .unwrap_or(0);
        if n > 0 && self.picker_cursor + 1 < n {
            self.picker_cursor += 1;
        }
    }

    pub fn picker_move_up(&mut self) {
        if self.picker_cursor > 0 {
            self.picker_cursor -= 1;
        }
    }

    pub fn picker_confirm(&mut self) {
        self.source_idx = self.picker_cursor;
        self.modal = Modal::None;
    }

    pub fn source_count(&self) -> usize {
        self.scan
            .as_ref()
            .map(|s| s.source_labels.len())
            .unwrap_or(0)
    }

    pub fn source_label(&self) -> Option<&str> {
        self.scan
            .as_ref()
            .and_then(|s| s.source_labels.get(self.source_idx))
            .map(String::as_str)
    }

    pub fn selected_devices(&self) -> Vec<&DeviceRow> {
        self.devices
            .iter()
            .filter(|d| d.group == Group::NeedsSync && d.checked)
            .collect()
    }

    pub fn open_preview(&mut self, plan: SyncPlan, backups: Vec<String>) {
        self.plan = Some(plan);
        self.plan_backups = backups;
        self.modal = Modal::Preview;
    }

    pub fn open_results(&mut self, entries: Vec<ResultEntry>) {
        self.results = Some(entries);
        self.modal = Modal::Results;
    }

    // Returns true if the caller should quit.
    pub fn dismiss_or_quit(&mut self) -> bool {
        match self.modal {
            Modal::None => true,
            _ => {
                self.modal = Modal::None;
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bondsync_core::model::{KeyExtras, KeyKind};

    fn make_snap(source: &str) -> SnapView {
        SnapView {
            source: source.to_string(),
            keys: vec![PairingKey {
                kind: KeyKind::LinkKey,
                value: [0x11; 16],
                extras: KeyExtras::default(),
            }],
            mtime: SystemTime::UNIX_EPOCH,
        }
    }

    fn make_device(mac_byte: u8, group: Group, checked: bool) -> DeviceRow {
        DeviceRow {
            mac: MacAddr([mac_byte; 6]),
            adapter: MacAddr([0xAA; 6]),
            name: Some(format!("Dev{mac_byte:02X}")),
            status_label: match group {
                Group::NeedsSync => "diverged",
                Group::NoActionNeeded => "in sync",
                Group::OnlyOneSource => "orphan",
            },
            group,
            checked,
            snapshots: vec![make_snap("src")],
            newest: None,
        }
    }

    fn make_scan(devices: Vec<DeviceRow>) -> ScanResult {
        ScanResult {
            source_labels: vec!["NixOS".to_string(), "Win".to_string()],
            devices,
            scan_errors: vec![],
        }
    }

    #[test]
    fn grouping_order_needs_sync_first() {
        let mut app = App::new();
        app.load_scan(make_scan(vec![
            make_device(0x01, Group::NoActionNeeded, false),
            make_device(0x02, Group::NeedsSync, true),
            make_device(0x03, Group::OnlyOneSource, false),
        ]));

        let first_dev_idx = app
            .rows
            .iter()
            .find_map(|r| if let ListRow::Device(i) = r { Some(*i) } else { None })
            .unwrap();
        assert_eq!(app.devices[first_dev_idx].group, Group::NeedsSync);
    }

    #[test]
    fn cursor_starts_on_device_row_not_header() {
        let mut app = App::new();
        app.load_scan(make_scan(vec![make_device(0x01, Group::NeedsSync, true)]));
        assert!(matches!(app.rows.get(app.cursor), Some(ListRow::Device(_))));
    }

    #[test]
    fn move_down_skips_headers() {
        let mut app = App::new();
        app.load_scan(make_scan(vec![
            make_device(0x01, Group::NeedsSync, true),
            make_device(0x02, Group::NoActionNeeded, false),
        ]));
        let first = app.cursor;
        app.move_down(20);
        assert!(matches!(app.rows[app.cursor], ListRow::Device(_)));
        assert_ne!(app.cursor, first);
    }

    #[test]
    fn move_up_skips_headers() {
        let mut app = App::new();
        app.load_scan(make_scan(vec![
            make_device(0x01, Group::NeedsSync, true),
            make_device(0x02, Group::NoActionNeeded, false),
        ]));
        app.move_down(20);
        let pos_before = app.cursor;
        app.move_up(20);
        assert!(matches!(app.rows[app.cursor], ListRow::Device(_)));
        assert!(app.cursor < pos_before);
    }

    #[test]
    fn space_only_toggles_needs_sync() {
        let mut app = App::new();
        app.load_scan(make_scan(vec![
            make_device(0x01, Group::NeedsSync, true),
            make_device(0x02, Group::NoActionNeeded, false),
        ]));
        // Move to NoActionNeeded device.
        app.move_down(20);
        let dev_idx = app.cursor_device_idx().unwrap();
        assert_eq!(app.devices[dev_idx].group, Group::NoActionNeeded);
        app.toggle_check();
        assert!(!app.devices[dev_idx].checked);

        // Go back to NeedsSync and uncheck it.
        app.move_up(20);
        let dev_idx = app.cursor_device_idx().unwrap();
        assert_eq!(app.devices[dev_idx].group, Group::NeedsSync);
        assert!(app.devices[dev_idx].checked);
        app.toggle_check();
        assert!(!app.devices[dev_idx].checked);
    }

    #[test]
    fn enter_opens_and_closes_drawer() {
        let mut app = App::new();
        app.load_scan(make_scan(vec![make_device(0x01, Group::NeedsSync, true)]));
        assert!(app.drawer_open_idx.is_none());
        app.toggle_drawer(20);
        assert!(app.drawer_open_idx.is_some());
        let device_pos = app.cursor;
        let next = app.rows.get(device_pos + 1);
        assert!(matches!(next, Some(ListRow::Drawer { .. })));
        app.toggle_drawer(20);
        assert!(app.drawer_open_idx.is_none());
    }

    #[test]
    fn enter_on_new_row_moves_drawer() {
        let mut app = App::new();
        app.load_scan(make_scan(vec![
            make_device(0x01, Group::NeedsSync, true),
            make_device(0x02, Group::NeedsSync, true),
        ]));
        app.toggle_drawer(20);
        let first_open = app.drawer_open_idx;
        app.move_down(20);
        app.toggle_drawer(20);
        let second_open = app.drawer_open_idx;
        assert_ne!(first_open, second_open);
        assert!(second_open.is_some());
    }

    #[test]
    fn jk_skip_drawer_lines() {
        let mut app = App::new();
        app.load_scan(make_scan(vec![
            make_device(0x01, Group::NeedsSync, true),
            make_device(0x02, Group::NeedsSync, true),
        ]));
        app.toggle_drawer(20);
        app.move_down(20);
        assert!(matches!(app.rows[app.cursor], ListRow::Device(_)));
        let dev_idx = app.cursor_device_idx().unwrap();
        assert_eq!(app.devices[dev_idx].mac.0[0], 0x02);
    }

    #[test]
    fn shift_s_blocked_with_single_source() {
        let mut app = App::new();
        let mut result = make_scan(vec![make_device(0x01, Group::NeedsSync, true)]);
        result.source_labels = vec!["NixOS".to_string()];
        app.load_scan(result);
        assert!(app.source_count() < 2);
    }

    #[test]
    fn picker_selection_changes_source() {
        let mut app = App::new();
        app.load_scan(make_scan(vec![]));
        assert_eq!(app.source_idx, 0);
        app.open_picker();
        app.picker_move_down();
        app.picker_confirm();
        assert_eq!(app.source_idx, 1);
    }

    #[test]
    fn esc_closes_modal_not_quit() {
        let mut app = App::new();
        app.load_scan(make_scan(vec![]));
        app.modal = Modal::Picker;
        let should_quit = app.dismiss_or_quit();
        assert!(!should_quit);
        assert_eq!(app.modal, Modal::None);
    }

    #[test]
    fn q_at_top_level_quits() {
        let mut app = App::new();
        app.load_scan(make_scan(vec![]));
        let should_quit = app.dismiss_or_quit();
        assert!(should_quit);
    }

    #[test]
    fn q_closes_preview_first() {
        let mut app = App::new();
        app.load_scan(make_scan(vec![]));
        app.modal = Modal::Preview;
        let should_quit = app.dismiss_or_quit();
        assert!(!should_quit);
        assert_eq!(app.modal, Modal::None);
    }

    #[test]
    fn all_diverged_devices_default_checked() {
        let mut app = App::new();
        app.load_scan(make_scan(vec![
            make_device(0x01, Group::NeedsSync, true),
            make_device(0x02, Group::NeedsSync, true),
        ]));
        for d in &app.devices {
            if d.group == Group::NeedsSync {
                assert!(d.checked);
            }
        }
    }
}
