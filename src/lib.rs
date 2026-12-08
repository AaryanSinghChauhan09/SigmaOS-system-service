#![forbid(unsafe_code)]
// SPDX-License-Identifier: GPL-3.0-or-later
//! system-service — systemd unit-file catalog.
//!
//! Real implementation inspired by `systemctl list-unit-files` and
//! `systemctl is-enabled`:
//! - Parse `systemctl list-unit-files` STATE/PRESET table.
//! - Model unit enablement states: static, enabled, enabled-runtime,
//!   linked, linked-runtime, alias, masked, masked-runtime, disabled,
//!   indirect, generated, transient, bad.
//! - Catalog queries: by state, by preset, search.
//! - Optional live `systemctl is-enabled` backend per unit.
//!
//! Env: SIGMAOS_SYSTEMCTL (default "systemctl"), SIGMAOS_LIST_UNIT_FILES
//! (fixture path; if set, read table from file instead of invoking).

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::Path;
use std::process::Command;

fn systemctl() -> String {
    std::env::var("SIGMAOS_SYSTEMCTL").unwrap_or_else(|_| "systemctl".into())
}

/// Unit enablement state (systemctl(1) STATE column).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum UnitState {
    Static,
    Enabled,
    EnabledRuntime,
    Linked,
    LinkedRuntime,
    Alias,
    Masked,
    MaskedRuntime,
    Disabled,
    Indirect,
    Generated,
    Transient,
    Bad,
    Unknown,
}

impl UnitState {
    pub fn parse(s: &str) -> Self {
        match s.trim() {
            "static" => Self::Static,
            "enabled" => Self::Enabled,
            "enabled-runtime" => Self::EnabledRuntime,
            "linked" => Self::Linked,
            "linked-runtime" => Self::LinkedRuntime,
            "alias" => Self::Alias,
            "masked" => Self::Masked,
            "masked-runtime" => Self::MaskedRuntime,
            "disabled" => Self::Disabled,
            "indirect" => Self::Indirect,
            "generated" => Self::Generated,
            "transient" => Self::Transient,
            "bad" => Self::Bad,
            _ => Self::Unknown,
        }
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Static => "static",
            Self::Enabled => "enabled",
            Self::EnabledRuntime => "enabled-runtime",
            Self::Linked => "linked",
            Self::LinkedRuntime => "linked-runtime",
            Self::Alias => "alias",
            Self::Masked => "masked",
            Self::MaskedRuntime => "masked-runtime",
            Self::Disabled => "disabled",
            Self::Indirect => "indirect",
            Self::Generated => "generated",
            Self::Transient => "transient",
            Self::Bad => "bad",
            Self::Unknown => "unknown",
        }
    }
    /// Whether the unit will be started at boot (barring dependencies).
    pub fn enabled_at_boot(&self) -> bool {
        matches!(
            self,
            Self::Enabled
                | Self::EnabledRuntime
                | Self::Linked
                | Self::LinkedRuntime
                | Self::Static
                | Self::Indirect
                | Self::Alias
        )
    }
}

impl fmt::Display for UnitState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A catalog entry: unit file + its vendor preset.
#[derive(Debug, Clone)]
pub struct CatalogEntry {
    pub unit_file: String,
    pub state: UnitState,
    pub preset: Option<String>,
}

/// The unit-file catalog.
#[derive(Debug, Default)]
pub struct Catalog {
    pub entries: BTreeMap<String, CatalogEntry>,
}

impl Catalog {
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    pub fn get(&self, unit: &str) -> Option<&CatalogEntry> {
        self.entries.get(unit)
    }
    pub fn by_state(&self, state: UnitState) -> Vec<&CatalogEntry> {
        self.entries.values().filter(|e| e.state == state).collect()
    }
    pub fn enabled_at_boot(&self) -> Vec<&CatalogEntry> {
        self.entries
            .values()
            .filter(|e| e.state.enabled_at_boot())
            .collect()
    }
    pub fn masked(&self) -> Vec<&CatalogEntry> {
        self.entries
            .values()
            .filter(|e| matches!(e.state, UnitState::Masked | UnitState::MaskedRuntime))
            .collect()
    }
    pub fn search(&self, needle: &str) -> Vec<&CatalogEntry> {
        let n = needle.to_lowercase();
        self.entries
            .values()
            .filter(|e| e.unit_file.to_lowercase().contains(&n))
            .collect()
    }
    pub fn state_counts(&self) -> BTreeMap<UnitState, usize> {
        let mut m = BTreeMap::new();
        for e in self.entries.values() {
            *m.entry(e.state).or_insert(0) += 1;
        }
        m
    }
}

/// Parse `systemctl list-unit-files` output.
/// Format: `UNIT FILE<spaces>STATE<spaces>PRESET` with a header line
/// and possibly a footer line ("N unit files listed.").
pub fn parse_list_unit_files(text: &str) -> Catalog {
    let mut cat = Catalog::default();
    for line in text.lines() {
        let t = line.trim_end();
        if t.trim().is_empty() {
            continue;
        }
        // skip header and footer
        if t.starts_with("UNIT FILE") || t.contains("unit files listed") {
            continue;
        }
        // columns are whitespace-separated; unit file names contain no
        // spaces, state is one token, preset is rest (may be "-")
        let mut it = t.split_whitespace();
        let (Some(unit), Some(state), preset) = (it.next(), it.next(), it.next()) else {
            continue;
        };
        let preset = preset.filter(|p| *p != "-").map(str::to_string);
        cat.entries.insert(
            unit.to_string(),
            CatalogEntry {
                unit_file: unit.to_string(),
                state: UnitState::parse(state),
                preset,
            },
        );
    }
    cat
}

/// Fetch the live catalog via `systemctl list-unit-files`.
/// Honors SIGMAOS_LIST_UNIT_FILES fixture override.
pub fn load_catalog() -> std::io::Result<Catalog> {
    if let Ok(f) = std::env::var("SIGMAOS_LIST_UNIT_FILES") {
        let text = fs::read_to_string(Path::new(&f))?;
        return Ok(parse_list_unit_files(&text));
    }
    let out = Command::new(systemctl())
        .args(["list-unit-files", "--no-legend", "--no-pager"])
        .output()?;
    if !out.status.success() {
        return Err(std::io::Error::other("systemctl list-unit-files failed"));
    }
    Ok(parse_list_unit_files(&String::from_utf8_lossy(&out.stdout)))
}

/// Live `systemctl is-enabled <unit>` → normalized state string.
pub fn is_enabled(unit: &str) -> Option<String> {
    let out = Command::new(systemctl())
        .args(["is-enabled", unit])
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

/// Compare catalog state vs live is-enabled (drift detection).
/// Returns units whose live state differs from catalog state.
pub fn drift(cat: &Catalog) -> Vec<(String, UnitState, String)> {
    let mut out = vec![];
    for (name, e) in &cat.entries {
        if let Some(live) = is_enabled(name) {
            let live_state = UnitState::parse(&live);
            if live_state != UnitState::Unknown && live_state != e.state {
                out.push((name.clone(), e.state, live));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static LOCK: Mutex<()> = Mutex::new(());

    const SAMPLE: &str = "UNIT FILE                                STATE           PRESET\n\
        dbus.service                              static          -\n\
        cron.service                              enabled         enabled\n\
        man-db.timer                              disabled        enabled\n\
        getty@.service                            static          -\n\
        systemd-oomd.service                      masked-runtime  enabled\n\
        cups.path                                 masked          enabled\n\
        6 unit files listed.\n";

    #[test]
    fn parse_sample() {
        let c = parse_list_unit_files(SAMPLE);
        assert_eq!(c.len(), 6);
        assert_eq!(c.get("dbus.service").unwrap().state, UnitState::Static);
        assert_eq!(
            c.get("cron.service").unwrap().preset.as_deref(),
            Some("enabled")
        );
        assert_eq!(c.get("man-db.timer").unwrap().state, UnitState::Disabled);
        assert_eq!(c.get("cups.path").unwrap().state, UnitState::Masked);
    }

    #[test]
    fn state_queries() {
        let c = parse_list_unit_files(SAMPLE);
        assert_eq!(c.by_state(UnitState::Masked).len(), 1);
        assert!(c
            .masked()
            .iter()
            .any(|e| e.unit_file == "systemd-oomd.service"));
        // static units count as boot-enabled per systemctl semantics
        assert!(c
            .enabled_at_boot()
            .iter()
            .any(|e| e.unit_file == "dbus.service"));
        assert_eq!(c.search("getty").len(), 1);
        let counts = c.state_counts();
        assert_eq!(counts[&UnitState::Static], 2);
    }

    #[test]
    fn enabled_at_boot_semantics() {
        assert!(UnitState::Enabled.enabled_at_boot());
        assert!(UnitState::Static.enabled_at_boot());
        assert!(!UnitState::Disabled.enabled_at_boot());
        assert!(!UnitState::Masked.enabled_at_boot());
        assert!(!UnitState::Generated.enabled_at_boot());
    }

    #[test]
    fn load_from_fixture() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join("sig-svc-cat.txt");
        fs::write(&tmp, SAMPLE).unwrap();
        std::env::set_var("SIGMAOS_LIST_UNIT_FILES", &tmp);
        let c = load_catalog().unwrap();
        assert_eq!(c.len(), 6);
        std::env::remove_var("SIGMAOS_LIST_UNIT_FILES");
        let _ = fs::remove_file(&tmp);
    }
}
