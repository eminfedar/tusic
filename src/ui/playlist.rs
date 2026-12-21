use crate::library::{folder_name, Row};
use crate::model::{ActivePanel, Model};
use ratatui::{
    layout::Rect,
    style::{Color, Style},
    text::{Line, Span},
    widgets::{Block, Scrollbar, ScrollbarOrientation},
    Frame,
};
use tui_widget_list::{ListBuilder, ListState, ListView};

#[derive(Default)]
pub struct PlaylistState {
    pub list_state: ListState,
}

pub fn render_playlist(f: &mut Frame, area: Rect, model: &Model, state: &mut PlaylistState) {
    let tracks = model.playlist.tracks();
    let rows = &model.rows;
    let current_index = model.current_index;
    let current_track = model.current_track();

    let is_active = matches!(model.ui.active_panel, ActivePanel::Playlist);
    let border_style = if is_active {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default().fg(Color::DarkGray)
    };

    let title = format!(" Playlist [{} tracks] ", tracks.len());

    let block = Block::default()
        .title(title)
        .borders(ratatui::widgets::Borders::ALL)
        .border_style(border_style);

    let scrollbar = Scrollbar::new(ScrollbarOrientation::VerticalRight);

    let list = ListView::new(
        ListBuilder::new(move |context| {
            let selected = context.is_selected;
            // Highlight the whole row by swapping the terminal's own text and
            // background colors, which stays readable on light and dark themes.
            let row_style = if selected && is_active {
                Style::default().reversed()
            } else {
                Style::default()
            };

            let (prefix, depth, name, mut style) = match &rows[context.index] {
                Row::Folder {
                    path,
                    depth,
                    expanded,
                    track_count,
                } => {
                    let marker = if *expanded { "▼" } else { "►" };
                    let name = format!("{marker} {} ({track_count})", folder_name(path));
                    // A collapsed folder hiding the current track is marked
                    // like the track itself.
                    let holds_current =
                        !expanded && current_track.is_some_and(|t| t.path.starts_with(path));
                    let (prefix, color) = if holds_current {
                        ("♪ ", Color::Green)
                    } else if selected {
                        ("  ", Color::Yellow)
                    } else {
                        ("  ", Color::Blue)
                    };
                    (prefix, *depth, name, Style::default().fg(color).bold())
                }
                Row::Track(idx) => {
                    let track = &tracks[*idx];
                    let is_current = current_index == Some(*idx);
                    let has_error = is_current && model.ui.playback_error.is_some();

                    let (prefix, style) = if has_error {
                        ("⚠️", Style::default().fg(Color::Red))
                    } else if is_current {
                        ("♪ ", Style::default().fg(Color::Green).bold())
                    } else if selected {
                        ("  ", Style::default().fg(Color::Yellow).bold())
                    } else {
                        ("  ", Style::default())
                    };
                    (prefix, track.depth, track.display_name(), style)
                }
            };

            if !is_active {
                style = style.dim()
            } else if selected {
                // No own color: it could clash with the inverted background.
                style = Style::default().bold()
            }

            let line = Line::from(vec![
                Span::raw(prefix),
                Span::raw("  ".repeat(depth)),
                Span::styled(name, style),
            ])
            .style(row_style);
            (line, 1)
        }),
        rows.len(),
    )
    .block(block)
    .scrollbar(scrollbar)
    .infinite_scrolling(true);

    state.list_state.select(Some(model.ui.selected));

    f.render_stateful_widget(list, area, &mut state.list_state);
}
