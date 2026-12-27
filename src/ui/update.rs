//! A non-modal update notice; network work stays off the GTK thread.
use super::{app::App, lifecycle::WindowLifecycle, task::background};
use crate::update::{self, Release};
use adw::prelude::*;
use std::{
    rc::Rc,
    sync::mpsc::{Receiver, TryRecvError},
};

pub(super) type UpdateHandoff = Box<dyn FnOnce() -> anyhow::Result<()>>;
type CheckResult = anyhow::Result<Option<Release>>;

struct Check {
    events: Receiver<CheckResult>,
    report_in_settings: bool,
}

#[cfg(test)]
pub(super) fn test_release_notice() {
    let app = super::tests::support::test_app();
    assert!(app.preferences.update_on_startup.is_active());
    assert!(!app.update_banner.is_revealed());
    app.preferences.window.set_visible_page_name("general");
    assert_eq!(
        app.preferences.window.visible_page_name().as_deref(),
        Some("general")
    );
    app.preferences.update_on_startup.set_active(false);
    app.persist_controls();
    assert!(!app.settings.borrow().check_updates_on_startup);
    app.request_check(false, || {
        panic!("disabled startup check must not start a worker")
    });

    let (events, check) = std::sync::mpsc::sync_channel(1);
    app.request_check(true, || check);
    assert!(!app.preferences.update_check.is_sensitive());
    events.send(Ok(None)).unwrap();
    app.poll_update();
    assert!(!app.update_banner.is_revealed());
    assert!(app.preferences.update_check.is_sensitive());
    assert_eq!(
        app.preferences.update_status.subtitle().as_deref(),
        Some("Speech2Text is up to date.")
    );

    let (events, check) = std::sync::mpsc::sync_channel(1);
    app.request_check(true, || check);
    events.send(Err(anyhow::anyhow!("offline"))).unwrap();
    app.poll_update();
    assert!(!app.update_banner.is_revealed());
    assert_eq!(
        app.preferences.update_status.subtitle().as_deref(),
        Some("Could not check for updates. Try again later.")
    );

    app.preferences.update_on_startup.set_active(true);
    let (events, check) = std::sync::mpsc::sync_channel(1);
    app.request_check(false, || check);
    app.request_check(true, || {
        panic!("manual check should join the pending startup check")
    });
    events
        .send(Ok(Some(Release {
            version: semver::Version::new(9, 0, 0),
            page:
                "https://github.com/DavideCamino/Speech_to_text_multiplatform/releases/tag/v9.0.0"
                    .into(),
            #[cfg(windows)]
            installer: None,
        })))
        .unwrap();
    app.poll_update();
    assert!(app.update_banner.is_revealed());
    assert_eq!(app.update_banner.title(), "Speech2Text 9.0.0 is available");
    assert!(
        app.preferences
            .update_status
            .subtitle()
            .unwrap()
            .starts_with("Version 9.0.0 is available")
    );
    assert_eq!(
        app.update_banner.button_label().as_deref(),
        Some("Open Release Page")
    );
    app.window.destroy();
}

#[derive(Default)]
pub(super) struct State {
    check: Option<Check>,
    release: Option<Release>,
    pub(super) handoff: Option<UpdateHandoff>,
    #[cfg(windows)]
    download: Option<Receiver<anyhow::Result<update::Prepared>>>,
    #[cfg(windows)]
    ready: Option<update::Prepared>,
}

impl App {
    pub(super) fn connect_update_actions(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.update_banner.connect_button_clicked(move |_| {
            if let Some(app) = weak.upgrade() {
                app.activate_update();
            }
        });
        let weak = Rc::downgrade(self);
        self.preferences.update_check.connect_clicked(move |_| {
            if let Some(app) = weak.upgrade() {
                app.check_for_updates(true);
            }
        });
    }

    pub(super) fn check_for_updates(&self, manual: bool) {
        self.request_check(manual, || background(update::check));
    }

    fn request_check(&self, manual: bool, start: impl FnOnce() -> Receiver<CheckResult>) {
        if (manual && self.lifecycle.get() != WindowLifecycle::Open)
            || (!manual && !self.preferences.update_on_startup.is_active())
        {
            return;
        }
        let mut state = self.update.borrow_mut();
        #[cfg(windows)]
        if state.download.is_some() {
            if manual {
                self.preferences
                    .update_status
                    .set_subtitle("An update is already downloading");
            }
            return;
        }
        // If a manual request arrives during the startup check, report the
        // result of that request in Settings rather than creating another one.
        let check = state.check.get_or_insert_with(|| Check {
            events: start(),
            report_in_settings: false,
        });
        if manual {
            check.report_in_settings = true;
            self.preferences.update_check.set_sensitive(false);
            self.preferences
                .update_status
                .set_subtitle("Checking for updates…");
        }
    }

    fn activate_update(self: &Rc<Self>) {
        if self.lifecycle.get() != WindowLifecycle::Open || self.close_confirmation.get() {
            return;
        }
        #[cfg(windows)]
        {
            let mut state = self.update.borrow_mut();
            if state.check.is_some() || state.download.is_some() || state.handoff.is_some() {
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
            let result = match check.events.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Disconnected) => {
                    Some(Err(anyhow::anyhow!("Update checker stopped unexpectedly")))
                }
                Err(TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                if check.report_in_settings {
                    self.preferences.update_check.set_sensitive(true);
                    let status = match &result {
                        Ok(Some(release)) => format!(
                            "Version {} is available. See the notice in the main window.",
                            release.version
                        ),
                        Ok(None) => "Speech2Text is up to date.".into(),
                        Err(_) => "Could not check for updates. Try again later.".into(),
                    };
                    self.preferences.update_status.set_subtitle(&status);
                }
                state.check = None;
                if let Ok(release) = result {
                    #[cfg(windows)]
                    if state.release.as_ref().map(|r| &r.version)
                        != release.as_ref().map(|r| &r.version)
                    {
                        state.ready = None;
                    }
                    if let Some(release) = &release {
                        self.update_banner
                            .set_title(&format!("Speech2Text {} is available", release.version));
                        self.update_banner
                            .set_button_label(Some("Open Release Page"));
                    }
                    self.update_banner.set_revealed(release.is_some());
                    state.release = release;
                }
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
