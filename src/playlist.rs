use std::path::{Path, PathBuf};

pub const SUPPORTED_EXTENSIONS: &[&str] = &[
    // Waiting for rodio support of: "ogg", "webm", "wma", "opus", "flac"
    "mp3", "wav", "m4a", "aac",
];

#[derive(Debug, PartialEq, Eq, Hash, Clone, Default)]
pub enum RepeatMode {
    #[default]
    None,
    All,
    /// Loop only the songs in the current track's folder.
    Folder,
    One,
}

impl RepeatMode {
    pub fn next(&self) -> Self {
        match self {
            RepeatMode::None => RepeatMode::All,
            RepeatMode::All => RepeatMode::Folder,
            RepeatMode::Folder => RepeatMode::One,
            RepeatMode::One => RepeatMode::None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Track {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    /// How many folders below its scan directory the file is (0 = top level).
    pub depth: usize,
}

impl Track {
    pub fn new(path: PathBuf) -> Self {
        let title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Unknown")
            .to_string();

        Self {
            path,
            title,
            artist: String::new(),
            album: String::new(),
            duration_ms: 0,
            depth: 0,
        }
    }

    /// Folders containing this track, outermost first. The scan directory
    /// itself is not included.
    pub fn folders(&self) -> Vec<&Path> {
        let mut dirs: Vec<&Path> = self.path.ancestors().skip(1).take(self.depth).collect();
        dirs.reverse();
        dirs
    }

    /// The folder directly containing this track, or `None` at the top level.
    pub fn folder(&self) -> Option<&Path> {
        self.path.parent().filter(|_| self.depth > 0)
    }

    pub fn display_name(&self) -> String {
        let ext = self.path.extension().and_then(|e| e.to_str()).unwrap_or("");
        let ext_suffix = if !ext.is_empty() {
            format!(".{}", ext)
        } else {
            String::new()
        };

        if self.artist.is_empty() {
            format!("{}{}", self.title, ext_suffix)
        } else {
            format!("{} - {}{}", self.artist, self.title, ext_suffix)
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Playlist {
    tracks: Vec<Track>,
}

impl Playlist {
    pub fn new() -> Self {
        Self { tracks: Vec::new() }
    }

    pub fn from_tracks(tracks: Vec<Track>) -> Self {
        Self { tracks }
    }

    pub fn len(&self) -> usize {
        self.tracks.len()
    }

    pub fn get(&self, index: usize) -> Option<&Track> {
        self.tracks.get(index)
    }

    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    pub fn index_of(&self, path: &Path) -> Option<usize> {
        self.tracks.iter().position(|t| t.path == path)
    }

    pub fn push(&mut self, track: Track) -> usize {
        if let Some(idx) = self.index_of(&track.path) {
            // Already exists, don't add
            return idx;
        }

        self.tracks.push(track);

        self.tracks.len() - 1
    }

    /// Tracks that next/prev/shuffle may pick from: the current track's folder
    /// with [`RepeatMode::Folder`], otherwise the whole playlist.
    fn scope(&self, current: Option<usize>, repeat: &RepeatMode) -> Vec<usize> {
        match current.and_then(|i| self.tracks.get(i)) {
            Some(track) if *repeat == RepeatMode::Folder => {
                let folder = track.folder();
                (0..self.tracks.len())
                    .filter(|&i| self.tracks[i].folder() == folder)
                    .collect()
            }
            _ => (0..self.tracks.len()).collect(),
        }
    }

    pub fn next_index(
        &self,
        current: Option<usize>,
        repeat: RepeatMode,
        shuffle: bool,
    ) -> Option<usize> {
        let scope = self.scope(current, &repeat);
        let first = *scope.first()?;
        let Some(pos) = scope.iter().position(|&i| Some(i) == current) else {
            return Some(first);
        };

        if repeat == RepeatMode::One {
            return current;
        }

        if shuffle && scope.len() > 1 {
            // Pick uniformly among the *other* tracks so the same song
            // doesn't repeat back-to-back.
            let mut r = rand::random_range(0..scope.len() - 1);
            if r >= pos {
                r += 1;
            }
            return Some(scope[r]);
        }

        Some(scope.get(pos + 1).copied().unwrap_or(first))
    }

    pub fn prev_index(&self, current: Option<usize>, repeat: RepeatMode) -> Option<usize> {
        let scope = self.scope(current, &repeat);
        let first = *scope.first()?;

        match scope.iter().position(|&i| Some(i) == current) {
            Some(pos) if pos > 0 => Some(scope[pos - 1]),
            Some(_) if matches!(repeat, RepeatMode::All | RepeatMode::Folder) => {
                scope.last().copied()
            }
            _ => Some(first),
        }
    }
}

pub fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| SUPPORTED_EXTENSIONS.contains(&ext.to_lowercase().as_str()))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playlist_of(n: usize) -> Playlist {
        Playlist::from_tracks(
            (0..n)
                .map(|i| Track::new(format!("/tmp/{i}.mp3").into()))
                .collect(),
        )
    }

    #[test]
    fn repeat_mode_cycles() {
        assert_eq!(RepeatMode::None.next(), RepeatMode::All);
        assert_eq!(RepeatMode::All.next(), RepeatMode::Folder);
        assert_eq!(RepeatMode::Folder.next(), RepeatMode::One);
        assert_eq!(RepeatMode::One.next(), RepeatMode::None);
    }

    #[test]
    fn is_audio_file_checks_extension_case_insensitively() {
        assert!(is_audio_file(Path::new("song.mp3")));
        assert!(is_audio_file(Path::new("song.MP3")));
        assert!(is_audio_file(Path::new("song.M4a")));
        assert!(!is_audio_file(Path::new("song.txt")));
        assert!(!is_audio_file(Path::new("noext")));
    }

    #[test]
    fn next_index_empty_is_none() {
        let pl = playlist_of(0);
        assert_eq!(pl.next_index(None, RepeatMode::None, false), None);
        assert_eq!(pl.next_index(Some(0), RepeatMode::All, true), None);
    }

    #[test]
    fn next_index_advances_and_wraps() {
        let pl = playlist_of(3);
        assert_eq!(pl.next_index(None, RepeatMode::None, false), Some(0));
        assert_eq!(pl.next_index(Some(0), RepeatMode::None, false), Some(1));
        assert_eq!(pl.next_index(Some(2), RepeatMode::None, false), Some(0));
        assert_eq!(pl.next_index(Some(2), RepeatMode::All, false), Some(0));
    }

    #[test]
    fn next_index_repeat_one_stays() {
        let pl = playlist_of(3);
        assert_eq!(pl.next_index(Some(1), RepeatMode::One, false), Some(1));
    }

    #[test]
    fn next_index_shuffle_never_repeats_current() {
        let pl = playlist_of(5);
        for _ in 0..1000 {
            let n = pl.next_index(Some(2), RepeatMode::None, true).unwrap();
            assert!(n < 5 && n != 2, "shuffle returned {n}");
        }
        // Single-track playlist must still yield the only index.
        assert_eq!(
            playlist_of(1).next_index(Some(0), RepeatMode::None, true),
            Some(0)
        );
    }

    #[test]
    fn prev_index_behaviour() {
        let pl = playlist_of(3);
        assert_eq!(pl.prev_index(Some(2), RepeatMode::None), Some(1));
        assert_eq!(pl.prev_index(Some(0), RepeatMode::None), Some(0));
        assert_eq!(pl.prev_index(Some(0), RepeatMode::All), Some(2));
        assert_eq!(playlist_of(0).prev_index(Some(0), RepeatMode::None), None);
    }

    #[test]
    fn folder_repeat_stays_in_folder() {
        let track = |path: &str, depth| Track {
            depth,
            ..Track::new(path.into())
        };
        let pl = Playlist::from_tracks(vec![
            track("/m/rock/live/a.mp3", 2),
            track("/m/rock/b.mp3", 1),
            track("/m/rock/c.mp3", 1),
            track("/m/rock/d.mp3", 1),
            track("/m/e.mp3", 0),
            // Top level of a second scan directory.
            track("/other/f.mp3", 0),
        ]);
        let next = |i| pl.next_index(Some(i), RepeatMode::Folder, false);
        assert_eq!(next(0), Some(0));
        assert_eq!(next(1), Some(2));
        assert_eq!(next(3), Some(1));
        assert_eq!(next(4), Some(5));
        assert_eq!(next(5), Some(4));
        assert_eq!(pl.prev_index(Some(1), RepeatMode::Folder), Some(3));
        for _ in 0..200 {
            let n = pl.next_index(Some(2), RepeatMode::Folder, true);
            assert!(matches!(n, Some(1 | 3)), "shuffle returned {n:?}");
        }
    }

    #[test]
    fn push_dedups_by_path() {
        let mut pl = playlist_of(0);
        let a = pl.push(Track::new("/tmp/a.mp3".into()));
        let b = pl.push(Track::new("/tmp/b.mp3".into()));
        let a_again = pl.push(Track::new("/tmp/a.mp3".into()));
        assert_eq!(a, 0);
        assert_eq!(b, 1);
        assert_eq!(a_again, 0);
        assert_eq!(pl.len(), 2);
    }
}
