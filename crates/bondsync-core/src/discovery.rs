use std::fs;
use std::path::{Path, PathBuf};

use crate::windows::software_hive::read_product_name;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    Bluez,
    Windows,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbedSource {
    pub kind: SourceKind,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredMount {
    pub path: PathBuf,
    pub fstype: String,
}

/// Inspect `root` and return `(kind, friendly-label)` if it looks like a
/// supported OS install. Returns `None` on unknown.
pub fn probe(root: &Path) -> Option<ProbedSource> {
    if root.join("var/lib/bluetooth").is_dir() {
        let label = probe_bluez_label(root).unwrap_or_else(|| basename_or_root(root));
        return Some(ProbedSource {
            kind: SourceKind::Bluez,
            label: sanitize_label(&label),
        });
    }
    if root.join("Windows/System32/config/SYSTEM").is_file() {
        let label = read_product_name(root).unwrap_or_else(|| "Windows".to_string());
        return Some(ProbedSource {
            kind: SourceKind::Windows,
            label: sanitize_label(&label),
        });
    }
    None
}

fn probe_bluez_label(root: &Path) -> Option<String> {
    let bytes = fs::read(root.join("etc/os-release")).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    parse_os_release_name(&text)
}

// Parse NAME= from os-release. Handles quoted and unquoted forms.
fn parse_os_release_name(text: &str) -> Option<String> {
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("NAME=") {
            let v = rest.trim();
            let unquoted = v
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .or_else(|| v.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
                .unwrap_or(v);
            if !unquoted.is_empty() {
                return Some(unquoted.to_string());
            }
        }
    }
    None
}

fn basename_or_root(root: &Path) -> String {
    root.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.to_string_lossy().into_owned())
}

// Strip characters that would break downstream `label=path` parsing.
fn sanitize_label(s: &str) -> String {
    s.chars().filter(|c| *c != ',' && *c != '=').collect()
}

// Fstypes that could host one of the OSes we support. Bias toward including
// unfamiliar entries — probe weeds out false positives.
const OS_FSTYPES: &[&str] = &[
    "ext2", "ext3", "ext4", "btrfs", "xfs", "ntfs", "ntfs3", "fuseblk", "hfs", "hfsplus", "apfs",
];

/// Read `/proc/mounts` and return mountpoints whose fstype plausibly hosts
/// an OS install. Deduplicates by canonical mountpoint path (first wins), so
/// bind-mounts and btrfs subvols at the same target collapse to one entry.
pub fn discover_mounts() -> Vec<DiscoveredMount> {
    let Ok(text) = fs::read_to_string("/proc/mounts") else {
        return Vec::new();
    };
    parse_proc_mounts(&text)
}

fn parse_proc_mounts(text: &str) -> Vec<DiscoveredMount> {
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut out: Vec<DiscoveredMount> = Vec::new();
    for line in text.lines() {
        let mut fields = line.split_whitespace();
        let _device = fields.next();
        let mount = fields.next();
        let fstype = fields.next();
        let (Some(mount), Some(fstype)) = (mount, fstype) else {
            continue;
        };
        if !OS_FSTYPES.contains(&fstype) {
            continue;
        }
        // Un-escape /proc/mounts octal escapes (e.g. \040 for space).
        let mount = unescape_proc(mount);
        let path = PathBuf::from(&mount);
        let canon = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if seen.iter().any(|p| p == &canon) {
            continue;
        }
        seen.push(canon);
        out.push(DiscoveredMount {
            path,
            fstype: fstype.to_string(),
        });
    }
    out
}

fn unescape_proc(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 3 < bytes.len() {
            let a = bytes[i + 1];
            let b = bytes[i + 2];
            let c = bytes[i + 3];
            if a.is_ascii_digit() && b.is_ascii_digit() && c.is_ascii_digit() {
                let v = ((a - b'0') * 64 + (b - b'0') * 8 + (c - b'0')) as char;
                out.push(v);
                i += 4;
                continue;
            }
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

/// Post-pass: if two probed sources share an auto-label, disambiguate by
/// appending the last path segment of each colliding mount.
pub fn disambiguate_labels(entries: &mut [(ProbedSource, PathBuf)]) {
    let mut counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for (p, _) in entries.iter() {
        *counts.entry(p.label.clone()).or_default() += 1;
    }
    for (p, root) in entries.iter_mut() {
        if counts.get(&p.label).copied().unwrap_or(0) > 1 {
            let slug = root
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| root.to_string_lossy().into_owned());
            let slug = sanitize_label(&slug);
            p.label = format!("{} [{}]", p.label, slug);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn probe_detects_bluez_with_os_release_name() {
        let tmp = TempDir::new().unwrap();
        fs::create_dir_all(tmp.path().join("var/lib/bluetooth")).unwrap();
        fs::create_dir_all(tmp.path().join("etc")).unwrap();
        fs::write(
            tmp.path().join("etc/os-release"),
            "NAME=\"NixOS\"\nVERSION=\"24.05\"\n",
        )
        .unwrap();
        let p = probe(tmp.path()).unwrap();
        assert_eq!(p.kind, SourceKind::Bluez);
        assert_eq!(p.label, "NixOS");
    }

    #[test]
    fn probe_bluez_without_os_release_falls_back_to_basename() {
        let tmp = TempDir::new().unwrap();
        // Create a child directory so basename isn't the random tempdir name.
        let root = tmp.path().join("ubuntu-root");
        fs::create_dir_all(root.join("var/lib/bluetooth")).unwrap();
        let p = probe(&root).unwrap();
        assert_eq!(p.kind, SourceKind::Bluez);
        assert_eq!(p.label, "ubuntu-root");
    }

    #[test]
    fn probe_returns_none_for_empty_dir() {
        let tmp = TempDir::new().unwrap();
        assert!(probe(tmp.path()).is_none());
    }

    #[test]
    fn parse_os_release_handles_unquoted_and_single_quotes() {
        assert_eq!(
            parse_os_release_name("NAME=Ubuntu\nVERSION=22.04"),
            Some("Ubuntu".to_string())
        );
        assert_eq!(
            parse_os_release_name("NAME='Debian GNU/Linux'\n"),
            Some("Debian GNU/Linux".to_string())
        );
        assert_eq!(parse_os_release_name("ID=arch\n"), None);
    }

    #[test]
    fn sanitize_strips_comma_and_equals() {
        assert_eq!(sanitize_label("Foo, Bar=baz"), "Foo Barbaz");
    }

    #[test]
    fn disambiguate_appends_slug_on_collision() {
        let mut v = vec![
            (
                ProbedSource {
                    kind: SourceKind::Bluez,
                    label: "Ubuntu".to_string(),
                },
                PathBuf::from("/mnt/sda2"),
            ),
            (
                ProbedSource {
                    kind: SourceKind::Bluez,
                    label: "Ubuntu".to_string(),
                },
                PathBuf::from("/mnt/sdb1"),
            ),
            (
                ProbedSource {
                    kind: SourceKind::Windows,
                    label: "Windows 11".to_string(),
                },
                PathBuf::from("/mnt/win"),
            ),
        ];
        disambiguate_labels(&mut v);
        assert_eq!(v[0].0.label, "Ubuntu [sda2]");
        assert_eq!(v[1].0.label, "Ubuntu [sdb1]");
        assert_eq!(v[2].0.label, "Windows 11");
    }

    #[test]
    fn disambiguate_leaves_unique_labels_alone() {
        let mut v = vec![(
            ProbedSource {
                kind: SourceKind::Bluez,
                label: "NixOS".to_string(),
            },
            PathBuf::from("/"),
        )];
        disambiguate_labels(&mut v);
        assert_eq!(v[0].0.label, "NixOS");
    }

    #[test]
    fn parse_proc_mounts_filters_non_os_fstypes_and_dedupes() {
        let text = "\
proc /proc proc rw 0 0
/dev/sda1 /boot ext4 rw 0 0
/dev/sda2 / ext4 rw 0 0
tmpfs /tmp tmpfs rw 0 0
/dev/sda3 /mnt/win ntfs3 ro 0 0
/dev/sda2 / ext4 rw 0 0
/dev/sdb1 /mnt/with\\040space ext4 rw 0 0
";
        let m = parse_proc_mounts(text);
        let paths: Vec<_> = m
            .iter()
            .map(|d| d.path.to_string_lossy().into_owned())
            .collect();
        assert!(paths.contains(&"/boot".to_string()));
        assert!(paths.contains(&"/mnt/win".to_string()));
        assert!(paths.contains(&"/mnt/with space".to_string()));
        // "/" appears twice in input, should collapse to one.
        let root_count = paths.iter().filter(|p| *p == "/").count();
        assert_eq!(root_count, 1);
    }

    #[test]
    fn probe_windows_without_software_falls_back_to_generic_label() {
        // SYSTEM present (just an empty file is enough to trigger kind
        // detection; read_product_name will fail cleanly).
        let tmp = TempDir::new().unwrap();
        let cfg = tmp.path().join("Windows/System32/config");
        fs::create_dir_all(&cfg).unwrap();
        fs::write(cfg.join("SYSTEM"), b"").unwrap();
        let p = probe(tmp.path()).unwrap();
        assert_eq!(p.kind, SourceKind::Windows);
        assert_eq!(p.label, "Windows");
    }
}
