//! A non-modal update notice; network work stays off the GTK thread.
use super::{app::App, lifecycle::WindowLifecycle, task::background};
use crate::update::{self, Release};
use std::{
    rc::Rc,
    sync::mpsc::{Receiver, TryRecvError},
};

pub(super) type UpdateHandoff = Box<dyn FnOnce() -> anyhow::Result<()>>;

#[cfg(test)]
pub(super) fn test_release_notice() {
    use gtk::prelude::GtkWindowExt;

    let app = super::tests::support::test_app();
    assert!(!app.update_banner.is_revealed());
    let (events, check) = std::sync::mpsc::sync_channel(1);
    app.update.borrow_mut().check = Some(check);
    events.send(None).unwrap();
    app.poll_update();
    assert!(!app.update_banner.is_revealed());

    let (events, check) = std::sync::mpsc::sync_channel(1);
    app.update.borrow_mut().check = Some(check);
    events
        .send(Some(Release {
            version: semver::Version::new(9, 0, 0),
            page:
                "https://github.com/DavideCamino/Speech_to_text_multiplatform/releases/tag/v9.0.0"
                    .into(),
            #[cfg(windows)]
            installer: None,
        }))
        .unwrap();
    app.poll_update();
    assert!(app.update_banner.is_revealed());
    assert_eq!(app.update_banner.title(), "Speech2Text 9.0.0 is available");
    assert_eq!(
        app.update_banner.button_label().as_deref(),
        Some("Open Release Page")
    );
    app.window.destroy();
}

#[derive(Default)]
pub(super) struct State {
    check: Option<Receiver<Option<Release>>>,
    release: Option<Release>,
    pub(super) handoff: Option<UpdateHandoff>,
    #[cfg(windows)]
    download: Option<Receiver<anyhow::Result<update::Prepared>>>,
    #[cfg(windows)]
    ready: Option<update::Prepared>,
}

impl App {
    pub(super) fn start_update_check(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.update_banner.connect_button_clicked(move |_| {
            if let Some(app) = weak.upgrade() {
                app.activate_update();
            }
        });
        self.update.borrow_mut().check = Some(background(|| update::check().ok().flatten()));
    }

    fn activate_update(self: &Rc<Self>) {
        if self.lifecycle.get() != WindowLifecycle::Open || self.close_confirmation.get() {
            return;
        }
        #[cfg(windows)]
        {
            let mut state = self.update.borrow_mut();
            if state.download.is_some() || state.handoff.is_some() {
                return;
            }
            if let Some(installer) = state
                .release
                .as_ref()
                .and_then(|release| release.installer.clone())
            {
                if self.busy() {
                    return;
                }
                if let Some(prepared) = state.ready.take() {
                    drop(state);
                    self.request_update_close(Box::new(move || prepared.launch_after_exit()));
                } else {
                    state.download = Some(background(move || installer.prepare()));
                    self.update_banner
                        .set_title("Downloading and verifying the Windows update…");
                    self.update_banner.set_button_label(None);
                }
                return;
            }
        }
        if let Some(release) = self.update.borrow().release.as_ref() {
            let parent = self.window.clone();
            gtk::UriLauncher::new(&release.page).launch(
                Some(&self.window),
                gtk::gio::Cancellable::NONE,
                move |result| {
                    if let Err(error) = result {
                        super::dialogs::message(
                            &parent,
                            "Could not open the release page",
                            &error.to_string(),
                        );
                    }
                },
            );
        }
    }

    pub(super) fn poll_update(self: &Rc<Self>) {
        if self.lifecycle.get() != WindowLifecycle::Open || self.close_confirmation.get() {
            return;
        }
        let mut state = self.update.borrow_mut();
        if let Some(check) = &state.check {
            match check.try_recv() {
                Ok(release) => {
                    state.check = None;
                    if let Some(release) = release {
                        self.update_banner
                            .set_title(&format!("Speech2Text {} is available", release.version));
                        self.update_banner
                            .set_button_label(Some("Open Release Page"));
                        self.update_banner.set_revealed(true);
                        state.release = Some(release);
                    }
                }
                Err(TryRecvError::Disconnected) => state.check = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        #[cfg(windows)]
        {
            if let Some(download) = &state.download {
                let result = match download.try_recv() {
                    Ok(result) => result,
                    Err(TryRecvError::Disconnected) => {
                        Err(anyhow::anyhow!("Update download stopped unexpectedly"))
                    }
                    Err(TryRecvError::Empty) => return,
                };
                state.download = None;
                match result {
                    Ok(prepared) if !self.busy() => {
                        drop(state);
                        self.reset_update_banner();
                        self.request_update_close(Box::new(move || prepared.launch_after_exit()));
                        return;
                    }
                    Ok(prepared) => state.ready = Some(prepared),
                    Err(error) => {
                        if let Some(release) = &mut state.release {
                            release.installer = None;
                        }
                        self.update_banner
                            .set_title("Could not download or verify the update");
                        self.update_banner
                            .set_button_label(Some("Open Release Page"));
                        drop(state);
                        super::dialogs::message(
                            &self.dialog_parent(),
                            "Windows update unavailable",
                            &format!("{error:#}"),
                        );
                        return;
                    }
                }
            }
            if let Some(release) = state
                .release
                .as_ref()
                .filter(|release| release.installer.is_some())
            {
                let busy = self.busy();
                let title = if busy {
                    format!(
                        "Speech2Text {} is available. Finish current work to update.",
                        release.version
                    )
                } else {
                    format!(
                        "Speech2Text {} is available (unsigned installer)",
                        release.version
                    )
                };
                let label = (!busy).then_some("Update");
                if self.update_banner.title() != title {
                    self.update_banner.set_title(&title);
                    self.update_banner.set_button_label(label);
                }
            }
        }
    }

    #[cfg(windows)]
    fn reset_update_banner(&self) {
        if let Some(release) = &self.update.borrow().release {
            self.update_banner.set_title(&format!(
                "Speech2Text {} is available (unsigned installer)",
                release.version
            ));
            self.update_banner.set_button_label(Some("Update"));
        }
    }
}
