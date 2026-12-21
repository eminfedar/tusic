use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;

use crate::{
    config::Config,
    library::{build_rows, Row},
    playlist::{Playlist, RepeatMode, Track},
    youtube::SearchState,
};

const MAX_LOG_MESSAGES: usize = 1000;

/// Which field of the Settings popup is currently focused.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum SettingsField {
    /// The list of configured directories (navigate, remove, set primary).
    #[default]
    DirList,
    /// The text input for adding a new directory.
    NewDir,
    /// The "use working directory" checkbox.
    UseCurrentDir,
}

/// Editable, in-progress state of the Settings popup. Committed to [`Config`]
/// only when the user saves.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SettingsState {
    /// Working copy of the scan directories. First entry is the download target.
    pub dirs: Vec<String>,
    /// Text being typed for a new directory entry.
    pub new_dir: String,
    /// Currently highlighted entry in `dirs`.
    pub selected: usize,
    /// When `Some(i)`, the entry `dirs[i]` is being edited in place using
    /// `edit_buf` as the working text.
    pub editing: Option<usize>,
    pub edit_buf: String,
    pub use_current_dir: bool,
    pub field: SettingsField,
}

impl SettingsState {
    pub fn from_config(config: &Config) -> Self {
        Self {
            dirs: config.scan_dirs.clone(),
            new_dir: String::new(),
            selected: 0,
            editing: None,
            edit_buf: String::new(),
            use_current_dir: config.use_current_dir,
            // Start focused on the "add directory" row, which is rendered (and
            // navigated) first, above the directory list.
            field: SettingsField::NewDir,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum ActivePanel {
    #[default]
    Playlist,
    SearchInput,
    SearchResults,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum PlaybackStatus {
    #[default]
    Stopped,
    Playing,
    Paused,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct PlaybackState {
    pub status: PlaybackStatus,
    pub position_ms: u64,
    pub duration_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct UiState {
    pub scroll: usize,
    /// Highlighted playlist row (index into `Model::rows`, not a track index).
    pub selected: usize,
    pub show_help: bool,
    pub show_logs: bool,
    pub show_youtube: bool,
    pub show_settings: bool,
    pub settings: SettingsState,
    pub log_messages: VecDeque<String>,
    pub log_scroll: usize,
    pub log_selected: usize,
    pub playback_error: Option<String>,
    /// When `Some(i)`, a "delete this track?" confirmation popup is open for
    /// playlist entry `i`. Cleared on confirm or cancel.
    pub confirm_delete: Option<usize>,
    pub active_panel: ActivePanel,
    pub search_scroll: usize,
    pub search_selected: usize,
    // Visible row counts of each scrollable panel, updated every frame from the
    // real layout so scrolling stays correct at any terminal size.
    pub playlist_viewport: usize,
    pub search_viewport: usize,
    pub log_viewport: usize,
    /// Free-running frame counter bumped every `Tick`. Drives time-based UI
    /// animations (e.g. the download skeleton shimmer) without needing wall
    /// clock access in the render layer.
    pub anim_tick: u64,
}

#[derive(Debug)]
pub struct Model {
    pub playlist: Playlist,
    /// Visible playlist lines (folders and tracks), derived from `playlist` and
    /// `expanded`.
    pub rows: Vec<Row>,
    /// Folders currently expanded in the playlist.
    pub expanded: HashSet<PathBuf>,
    /// Set when files changed on disk; the next `Tick` re-scans the library.
    pub library_dirty: bool,
    pub current_index: Option<usize>,
    pub playback: PlaybackState,
    pub volume: u8,
    pub repeat: RepeatMode,
    pub shuffle: bool,
    pub ui: UiState,
    pub search: SearchState,
    pub config: Config,
}

impl Model {
    pub fn new(config: Config) -> Self {
        Self {
            playlist: Playlist::new(),
            rows: Vec::new(),
            expanded: HashSet::new(),
            library_dirty: false,
            current_index: None,
            playback: PlaybackState::default(),
            volume: 100, // Volume default is 100
            repeat: RepeatMode::None,
            shuffle: false,
            ui: UiState {
                show_help: true,
                show_youtube: true,
                ..Default::default()
            },
            search: SearchState::default(),
            config,
        }
    }
}

impl Default for Model {
    fn default() -> Self {
        Self::new(Config::default())
    }
}

impl Model {
    pub fn current_track(&self) -> Option<&Track> {
        self.current_index.and_then(|i| self.playlist.get(i))
    }

    pub fn set_tracks(&mut self, tracks: Vec<Track>) {
        // Indices change when the library does, so carry them over by path.
        let path_of =
            |i: Option<usize>| i.and_then(|i| self.playlist.get(i)).map(|t| t.path.clone());
        let current = path_of(self.current_index);
        let confirm = path_of(self.ui.confirm_delete);
        let selected = match self.rows.get(self.ui.selected) {
            Some(Row::Track(i)) => path_of(Some(*i)),
            Some(Row::Folder { path, .. }) => Some(path.clone()),
            None => None,
        };

        self.playlist = Playlist::from_tracks(tracks);
        self.rebuild_rows();

        self.current_index = current.and_then(|p| self.playlist.index_of(&p));
        self.ui.confirm_delete = confirm.and_then(|p| self.playlist.index_of(&p));
        if let Some(selected) = selected {
            let row = self.rows.iter().position(|row| match row {
                Row::Track(i) => self.playlist.get(*i).is_some_and(|t| t.path == selected),
                Row::Folder { path, .. } => *path == selected,
            });
            if let Some(row) = row {
                self.ui.selected = row;
            }
        }
    }

    /// Recompute the visible rows after `playlist` or `expanded` changed.
    pub fn rebuild_rows(&mut self) {
        self.rows = build_rows(self.playlist.tracks(), &self.expanded);
        self.ui.selected = self.ui.selected.min(self.rows.len().saturating_sub(1));
    }

    /// Playlist index of the highlighted row, unless it is a folder.
    pub fn selected_track(&self) -> Option<usize> {
        match self.rows.get(self.ui.selected) {
            Some(Row::Track(i)) => Some(*i),
            _ => None,
        }
    }

    /// Scan directories nested in another one appear as folders; start with
    /// them open since the user configured them explicitly.
    pub fn expand_scan_dirs(&mut self) {
        self.expanded.extend(self.config.resolved_dirs());
        self.rebuild_rows();
    }

    /// Expand all folders containing the given track.
    pub fn reveal_track(&mut self, idx: usize) {
        let Some(track) = self.playlist.get(idx) else {
            return;
        };
        let folders: Vec<PathBuf> = track.folders().iter().map(|d| d.to_path_buf()).collect();
        self.expanded.extend(folders);

        let selected = self.rows.get(self.ui.selected).cloned();
        self.rebuild_rows();
        // Rows above may have been inserted; stay on the same entry.
        let row = selected.and_then(|old| {
            self.rows.iter().position(|row| match (row, &old) {
                (Row::Folder { path: a, .. }, Row::Folder { path: b, .. }) => a == b,
                (a, b) => a == b,
            })
        });
        if let Some(row) = row {
            self.ui.selected = row;
        }
    }

    pub fn select_track(&mut self, idx: usize) {
        self.reveal_track(idx);
        if let Some(row) = self.rows.iter().position(|row| *row == Row::Track(idx)) {
            self.ui.selected = row;
        }
    }

    pub fn add_log(&mut self, msg: &str) {
        for m in msg.split('\n') {
            self.ui.log_messages.push_back(m.to_string());
        }
        while self.ui.log_messages.len() > MAX_LOG_MESSAGES {
            self.ui.log_messages.pop_front();
        }
    }
}
