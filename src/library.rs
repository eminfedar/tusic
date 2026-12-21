//! Scans the music directories and lays the tracks out as a folder tree.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::collate::sort_key;
use crate::playlist::{is_audio_file, Track};

/// One visible line of the playlist panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Folder {
        path: PathBuf,
        depth: usize,
        expanded: bool,
        /// Number of tracks inside, including nested folders.
        track_count: usize,
    },
    /// Index into the playlist.
    Track(usize),
}

/// Recursively collect the audio files below `roots`, in tree order: at every
/// level folders come first, then files, both alphabetically.
///
/// A root nested inside another root shows up as a folder of the outer one.
/// Hidden folders are skipped unless they are configured as a root.
pub fn scan(roots: &[PathBuf]) -> Vec<Track> {
    // Outer directories first, so that they claim the nested ones.
    let mut roots: Vec<&PathBuf> = roots.iter().collect();
    roots.sort_by_key(|r| r.components().count());

    let mut tracks = Vec::new();
    // Canonical paths; also protects against symlink cycles.
    let mut visited = HashSet::new();
    for root in roots {
        scan_dir(root, 0, &mut visited, &mut tracks);
    }

    tracks.sort_by_cached_key(tree_key);
    tracks
}

fn scan_dir(dir: &Path, depth: usize, visited: &mut HashSet<PathBuf>, tracks: &mut Vec<Track>) {
    let Ok(canonical) = dir.canonicalize() else {
        return;
    };
    if !visited.insert(canonical) {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };

    for entry in entries.filter_map(|e| e.ok()) {
        let path = entry.path();
        if path.is_dir() {
            if !entry.file_name().to_string_lossy().starts_with('.') {
                scan_dir(&path, depth + 1, visited, tracks);
            }
        } else if is_audio_file(&path) {
            let mut track = Track::new(path);
            track.depth = depth;
            tracks.push(track);
        }
    }
}

/// Path of a track as (is_file, name, full path) levels. Comparing these
/// yields tree order; the full path keeps equally named entries apart.
fn tree_key(track: &Track) -> Vec<(bool, Vec<u32>, PathBuf)> {
    let mut key: Vec<_> = track
        .folders()
        .into_iter()
        .map(|dir| (false, sort_key(&folder_name(dir)), dir.to_path_buf()))
        .collect();
    key.push((true, sort_key(&track.display_name()), track.path.clone()));
    key
}

pub fn folder_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// Visible rows for `tracks` (which must be in tree order), hiding everything
/// below folders that are not in `expanded`.
pub fn build_rows(tracks: &[Track], expanded: &HashSet<PathBuf>) -> Vec<Row> {
    let mut counts: HashMap<&Path, usize> = HashMap::new();
    for track in tracks {
        for dir in track.folders() {
            *counts.entry(dir).or_default() += 1;
        }
    }

    let mut rows = Vec::new();
    let mut previous: Vec<&Path> = Vec::new();
    for (idx, track) in tracks.iter().enumerate() {
        let folders = track.folders();
        let mut visible = true;
        for (depth, dir) in folders.iter().enumerate() {
            let is_expanded = expanded.contains(*dir);
            if visible && previous.get(depth) != Some(dir) {
                rows.push(Row::Folder {
                    path: dir.to_path_buf(),
                    depth,
                    expanded: is_expanded,
                    track_count: counts[dir],
                });
            }
            visible &= is_expanded;
        }
        if visible {
            rows.push(Row::Track(idx));
        }
        previous = folders;
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Temporary directory tree, removed on drop.
    struct TempTree(PathBuf);

    impl TempTree {
        fn new(name: &str, files: &[&str]) -> Self {
            let root = std::env::temp_dir().join(format!("tusic-{}-{name}", std::process::id()));
            for file in files {
                let path = root.join(file);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, "").unwrap();
            }
            Self(root)
        }

        fn relative(&self, tracks: &[Track]) -> Vec<String> {
            tracks
                .iter()
                .map(|t| {
                    let rel = t.path.strip_prefix(&self.0).unwrap();
                    rel.to_string_lossy().replace('\\', "/")
                })
                .collect()
        }
    }

    impl Drop for TempTree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn scans_recursively_in_tree_order() {
        let tree = TempTree::new(
            "order",
            &[
                "Duman.mp3",
                "Çağla.mp3",
                "Ceza.mp3",
                "notes.txt",
                "Şarkı/a.mp3",
                "Rock/z.mp3",
                "Rock/Live/b.mp3",
                ".hidden/x.mp3",
            ],
        );
        // The nested root is part of the outer one and must not be duplicated.
        let tracks = scan(&[tree.0.join("Rock"), tree.0.clone()]);
        assert_eq!(
            tree.relative(&tracks),
            [
                "Rock/Live/b.mp3",
                "Rock/z.mp3",
                "Şarkı/a.mp3",
                "Ceza.mp3",
                "Çağla.mp3",
                "Duman.mp3",
            ]
        );
        assert_eq!(tracks[0].depth, 2);
    }

    #[test]
    fn rows_follow_expansion() {
        let tree = TempTree::new("rows", &["Rock/Live/b.mp3", "Rock/z.mp3", "a.mp3"]);
        let tracks = scan(std::slice::from_ref(&tree.0));
        let rock = tree.0.join("Rock");
        let folder = |path: &Path, depth, expanded, track_count| Row::Folder {
            path: path.to_path_buf(),
            depth,
            expanded,
            track_count,
        };

        let mut expanded = HashSet::new();
        // An expanded folder inside a collapsed one stays hidden.
        expanded.insert(rock.join("Live"));
        let rows = build_rows(&tracks, &expanded);
        assert_eq!(rows, [folder(&rock, 0, false, 2), Row::Track(2)]);

        expanded.insert(rock.clone());
        let rows = build_rows(&tracks, &expanded);
        assert_eq!(
            rows,
            [
                folder(&rock, 0, true, 2),
                folder(&rock.join("Live"), 1, true, 1),
                Row::Track(0),
                Row::Track(1),
                Row::Track(2),
            ]
        );
    }
}
