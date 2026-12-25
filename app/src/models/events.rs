use std::{sync::Arc, time::Duration};

use core_env::DesktopEnv;
use slint::ComponentHandle;
use stremio_core::runtime::{
    Runtime, RuntimeAction,
    msg::{Action, ActionCtx},
};

use crate::{AppModel, AppModelField, MainWindow, image_cache};

/// How long the sheet waits for its picture.
const FOR_THE_PICTURE: Duration = Duration::from_secs(5);

/// Opens the sheet, when its picture is there: it would grow under one's eyes otherwise.
pub fn show(ui: &MainWindow, id: String, picture: &str) {
    if ui.get_event_modal_id() == id.as_str() {
        return;
    }
    ui.set_event_modal_id(id.as_str().into());
    ui.set_event_modal_artwork_url(picture.into());
    let image = image_cache::wanted(image_cache::Size::Full, picture);
    if image.size().width > 0 || picture.is_empty() {
        ui.set_event_modal_artwork(image);
        ui.set_event_modal_open(true);
        return;
    }
    let ui_weak = ui.as_weak();
    slint::Timer::single_shot(FOR_THE_PICTURE, move || {
        if let Some(ui) = ui_weak.upgrade()
            && ui.get_event_modal_id() == id.as_str()
        {
            ui.set_event_modal_open(true);
        }
    });
}

pub fn picture_came(ui: &MainWindow, picture: slint::Image) {
    ui.set_event_modal_artwork(picture);
    if !ui.get_event_modal_id().is_empty() {
        ui.set_event_modal_open(true);
    }
}

fn dismiss(runtime: &Runtime<DesktopEnv, AppModel>, event_id: &str) {
    if event_id.is_empty() {
        return;
    }
    runtime.dispatch(RuntimeAction {
        field: Some(AppModelField::Ctx),
        action: Action::Ctx(ActionCtx::DismissEvent(event_id.to_owned())),
    });
}

pub fn setup(ui: &MainWindow, runtime: &Arc<Runtime<DesktopEnv, AppModel>>) {
    ui.on_event_dismiss({
        let runtime = runtime.clone();
        move |event_id| dismiss(&runtime, event_id.as_str())
    });

    ui.on_event_action({
        let runtime = runtime.clone();
        let ui_weak = ui.as_weak();
        move |event_id, url| {
            dismiss(&runtime, event_id.as_str());
            let Some(ui) = ui_weak.upgrade() else {
                return;
            };
            if url == ui.get_event_modal_addon_manifest_url() {
                ui.invoke_tab_changed(3);
                ui.invoke_open_addon_details(url);
            } else if !url.is_empty()
                && let Err(error) = open::that(url.as_str())
            {
                tracing::warn!(%error, "failed to open event URL");
            }
        }
    });

    runtime.dispatch(RuntimeAction {
        field: Some(AppModelField::Ctx),
        action: Action::Ctx(ActionCtx::GetEvents),
    });
}
