//! The menu of the right mouse button on a title or an episode: what is in it,
//! and what each line does. How it looks is in `ui/components/menu.slint`.

use std::sync::Arc;

use core_env::DesktopEnv;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use stremio_core::runtime::{
    Runtime, RuntimeAction,
    msg::{Action, ActionCtx},
};

use crate::{AppModel, MainWindow, MenuEntry, Menus, playback::find_meta_preview};

/// What is known of the title that was clicked.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct Title {
    in_library: bool,
    watched: bool,
    begun: bool,
    /// There is enough of it to put it in the library.
    known: bool,
}

pub fn setup(ui: &MainWindow, runtime: &Arc<Runtime<DesktopEnv, AppModel>>) {
    let menus = ui.global::<Menus>();
    menus.on_asked({
        let ui_weak = ui.as_weak();
        let runtime = runtime.clone();
        move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            let menus = ui.global::<Menus>();
            let id = menus.get_id();
            let playing = menus.get_place() == "player-episode";
            if menus.get_place() == "detail" {
                return choose_list(&menus);
            }
            let lines = if playing || menus.get_place() == "episode" {
                let season = if playing { ui.get_player_episodes() } else { ui.get_detail_episodes() };
                let mut lines = of_episode(
                    menus.get_kind() == "watched",
                    season.iter().all(|episode| episode.is_watched),
                );
                if !playing {
                    lines.push(("list", true));
                }
                lines
            } else {
                let Ok(model) = runtime.model() else { return };
                of_title(&menus.get_place(), &menus.get_kind(), title(&model, &id))
            };
            menus.set_entries(ModelRc::new(VecModel::from(
                lines
                    .into_iter()
                    .map(|(id, line)| MenuEntry { id: id.into(), label: Default::default(), line })
                    .collect::<Vec<_>>(),
            )));
            menus.set_open(true);
        }
    });
    menus.on_picked({
        let ui_weak = ui.as_weak();
        let runtime = runtime.clone();
        move |line| {
            if let Some(ui) = ui_weak.upgrade() {
                pick(&ui, &runtime, line.as_str());
            }
        }
    });
}

fn title(model: &AppModel, id: &str) -> Title {
    let item = model.ctx.library.items.get(id);
    Title {
        in_library: item.is_some_and(|item| !item.removed && !item.temp),
        watched: item.is_some_and(|item| item.watched()),
        begun: item.is_some_and(|item| item.state.time_offset > 0),
        known: item.is_some() || find_meta_preview(model, id).is_some(),
    }
}

/// The lines for a title, each with whether there is a line drawn above it.
fn of_title(place: &str, kind: &str, title: Title) -> Vec<(&'static str, bool)> {
    let continuing = place == "continue";
    let mut lines = Vec::with_capacity(5);
    if continuing {
        lines.push((if title.begun { "resume" } else { "play" }, false));
    }
    lines.push((
        match kind {
            "movie" => "movie",
            "series" => "series",
            _ => "open",
        },
        false,
    ));
    if title.known {
        lines.push((if title.in_library { "drop" } else { "keep" }, true));
        lines.push((if title.watched { "unwatched" } else { "watched" }, false));
        lines.push(("list", false));
    }
    if continuing {
        lines.push(("dismiss", true));
    }
    lines
}

fn of_episode(watched: bool, season_watched: bool) -> Vec<(&'static str, bool)> {
    vec![
        (if watched { "unwatched" } else { "watched" }, false),
        (if season_watched { "season-not" } else { "season" }, false),
    ]
}

/// The menu goes on with the playlists there are.
fn choose_list(menus: &Menus) {
    let mut entries = vec![MenuEntry { id: "list-new".into(), label: Default::default(), line: false }];
    entries.extend(crate::playlists::names().into_iter().take(12).enumerate().map(|(place, (id, name))| MenuEntry {
        id: id.into(),
        label: name.into(),
        line: place == 0,
    }));
    menus.set_entries(ModelRc::new(VecModel::from(entries)));
    menus.set_open(true);
}

fn pick(ui: &MainWindow, runtime: &Arc<Runtime<DesktopEnv, AppModel>>, line: &str) {
    let menus = ui.global::<Menus>();
    let id = menus.get_id();
    if line == "list" {
        return choose_list(&menus);
    }
    if let Some(list) = line.strip_prefix("list:").or((line == "list-new").then_some("")) {
        let item = runtime.model().ok().and_then(|model| {
            if menus.get_place() == "episode" { crate::playlists::episode(ui, &model, &id) } else { crate::playlists::title(&model, &id) }
        });
        let name = item.and_then(|item| crate::playlists::add((!list.is_empty()).then_some(list), item));
        if let Some(name) = name {
            crate::playlists::show(ui);
            let words: SharedString = format!("Added to “{name}”").into();
            ui.set_good_news(words.clone());
            ui.set_notice(words);
        }
        return;
    }
    if menus.get_place() == "player-episode" {
        match line {
            "watched" | "unwatched" => ui.invoke_player_toggle_episode_watched(id),
            _ => ui.invoke_player_mark_season_watched(ui.get_player_active_season()),
        }
        return;
    }
    if menus.get_place() == "episode" {
        match line {
            "watched" | "unwatched" => ui.invoke_details_toggle_episode_watched(id),
            _ => ui.invoke_details_toggle_season_watched(ui.get_detail_active_season()),
        }
        return;
    }
    let action = match line {
        "play" | "resume" => return ui.invoke_board_play_clicked(id),
        "movie" | "series" | "open" => {
            return ui.invoke_board_item_selected(id, menus.get_kind(), SharedString::new());
        }
        "drop" => ActionCtx::RemoveFromLibrary(id.to_string()),
        "dismiss" => return ui.invoke_remove_continue_watching(id),
        "keep" | "watched" | "unwatched" => {
            let Ok(model) = runtime.model() else { return };
            match (line, find_meta_preview(&model, &id)) {
                ("keep", Some(preview)) => ActionCtx::AddToLibrary(preview.clone()),
                (_, Some(preview)) if line != "keep" => ActionCtx::MetaItemMarkAsWatched {
                    meta_item: preview.clone(),
                    is_watched: line == "watched",
                },
                ("keep", None) => return,
                _ => ActionCtx::LibraryItemMarkAsWatched {
                    id: id.to_string(),
                    is_watched: line == "watched",
                },
            }
        }
        _ => return,
    };
    let runtime = runtime.clone();
    tokio::spawn(async move {
        runtime.dispatch(RuntimeAction {
            field: None,
            action: Action::Ctx(action),
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(lines: Vec<(&'static str, bool)>) -> Vec<&'static str> {
        lines.into_iter().map(|(id, _)| id).collect()
    }

    #[test]
    fn a_begun_movie_can_be_resumed_and_put_away() {
        let begun = Title { in_library: true, begun: true, known: true, ..Title::default() };
        assert_eq!(
            ids(of_title("continue", "movie", begun)),
            ["resume", "movie", "drop", "watched", "list", "dismiss"]
        );
    }

    #[test]
    fn a_new_title_can_be_kept() {
        let new = Title { known: true, ..Title::default() };
        assert_eq!(ids(of_title("row", "series", new)), ["series", "keep", "watched", "list"]);
        assert_eq!(ids(of_title("row", "tv", Title::default())), ["open"]);
    }

    #[test]
    fn an_episode_knows_its_season() {
        assert_eq!(ids(of_episode(false, true)), ["watched", "season-not"]);
    }
}
