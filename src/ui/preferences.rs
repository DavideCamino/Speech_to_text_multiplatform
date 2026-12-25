//! Persistent preferences widgets, independent of the transcription view.
use crate::settings::Settings;
use adw::prelude::*;
use gtk::Align;
use std::{
    cell::{Cell, RefCell},
    path::Path,
    rc::Rc,
};

const LANGUAGES: &[(&str, Option<&str>)] = &[
    ("English", Some("en")),
    ("Italian", Some("it")),
    ("French", Some("fr")),
    ("Spanish", Some("es")),
    ("German", Some("de")),
    ("Auto", None),
];
const CUSTOM_LANGUAGE: u32 = LANGUAGES.len() as u32;

#[derive(Default)]
struct LanguageSelection {
    value: RefCell<Option<String>>,
    custom: RefCell<String>,
    dialog_open: Cell<bool>,
}

impl LanguageSelection {
    fn index(&self) -> u32 {
        LANGUAGES
            .iter()
            .position(|(_, code)| *code == self.value.borrow().as_deref())
            .map_or(CUSTOM_LANGUAGE, |index| index as u32)
    }
}

pub struct LanguageSelector {
    pub dropdown: gtk::DropDown,
    row: adw::ActionRow,
    state: Rc<LanguageSelection>,
}

impl LanguageSelector {
    fn new(window: &adw::PreferencesWindow, saved: Option<&str>) -> Self {
        let value = saved
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty() && s != "auto");
        let state = Rc::new(LanguageSelection {
            value: RefCell::new(value),
            ..Default::default()
        });
        if state.index() == CUSTOM_LANGUAGE {
            *state.custom.borrow_mut() = state.value.borrow().clone().unwrap();
        }
        let mut names: Vec<_> = LANGUAGES.iter().map(|(name, _)| *name).collect();
        names.push("Custom…");
        let dropdown = gtk::DropDown::from_strings(&names);
        dropdown.set_valign(Align::Center);
        dropdown.set_selected(state.index());
        let row = adw::ActionRow::builder()
            .title("Spoken language")
            .use_markup(false)
            .build();
        let edit = gtk::Button::with_label("Edit…");
        edit.set_valign(Align::Center);
        edit.set_tooltip_text(Some("Edit custom Whisper language code"));
        row.add_suffix(&dropdown);
        row.add_suffix(&edit);
        Self::update_row(&row, &edit, &state);
        let weak_window = window.downgrade();
        let weak_row = row.downgrade();
        let weak_edit = edit.downgrade();
        let choice = state.clone();
        dropdown.connect_selected_notify(move |dropdown| {
            if choice.dialog_open.get() {
                return;
            }
            let (Some(window), Some(row), Some(edit)) = (
                weak_window.upgrade(),
                weak_row.upgrade(),
                weak_edit.upgrade(),
            ) else {
                return;
            };
            if dropdown.selected() == CUSTOM_LANGUAGE {
                Self::custom_dialog(&window, dropdown, &row, &edit, &choice);
            } else if let Some((_, code)) = LANGUAGES.get(dropdown.selected() as usize) {
                *choice.value.borrow_mut() = code.map(str::to_owned);
                Self::update_row(&row, &edit, &choice);
            }
        });
        let weak_window = window.downgrade();
        let weak_row = row.downgrade();
        let weak_dropdown = dropdown.downgrade();
        let choice = state.clone();
        edit.connect_clicked(move |edit| {
            if let (Some(window), Some(dropdown), Some(row)) = (
                weak_window.upgrade(),
                weak_dropdown.upgrade(),
                weak_row.upgrade(),
            ) {
                Self::custom_dialog(&window, &dropdown, &row, edit, &choice);
            }
        });
        Self {
            dropdown,
            row,
            state,
        }
    }

    fn update_row(row: &adw::ActionRow, edit: &gtk::Button, state: &LanguageSelection) {
        let custom = state.index() == CUSTOM_LANGUAGE;
        edit.set_visible(custom);
        if custom {
            row.set_subtitle(&format!(
                "Custom Whisper language code: {}",
                state.value.borrow().as_deref().unwrap_or_default()
            ));
        } else {
            row.set_subtitle("Choose the spoken language, or Auto for automatic detection");
        }
    }

    fn custom_dialog(
        window: &adw::PreferencesWindow,
        dropdown: &gtk::DropDown,
        row: &adw::ActionRow,
        edit: &gtk::Button,
        state: &Rc<LanguageSelection>,
    ) {
        if !dropdown.is_sensitive() || state.dialog_open.replace(true) {
            return;
        }
        let dialog = adw::MessageDialog::new(
            Some(window),
            Some("Custom language"),
            Some(
                "Enter a Whisper language code, for example pt, ja, or zh. Use auto for automatic detection.",
            ),
        );
        dialog.set_destroy_with_parent(true);
        dialog.add_responses(&[("cancel", "Cancel"), ("apply", "Apply")]);
        dialog.set_close_response("cancel");
        dialog.set_default_response(Some("apply"));
        dialog.set_response_appearance("apply", adw::ResponseAppearance::Suggested);
        let entry = gtk::Entry::builder()
            .placeholder_text("Whisper language code")
            .text(state.custom.borrow().as_str())
            .activates_default(true)
            .build();
        let error = gtk::Label::builder()
            .label("Enter a supported Whisper language code.")
            .wrap(true)
            .build();
        error.add_css_class("error");
        let content = gtk::Box::new(gtk::Orientation::Vertical, 8);
        content.append(&entry);
        content.append(&error);
        dialog.set_extra_child(Some(&content));
        let validate = |text: &str| {
            let code = text.trim().to_lowercase();
            // Enumerate the built-in code table rather than calling get_lang_id
            // on each keystroke: that API logs errors for incomplete input.
            code == "auto"
                || (0..=whisper_rs::get_lang_max_id())
                    .any(|id| whisper_rs::get_lang_str(id) == Some(code.as_str()))
        };
        dialog.set_response_enabled("apply", validate(&entry.text()));
        error.set_visible(!entry.text().is_empty() && !validate(&entry.text()));
        let weak_dialog = dialog.downgrade();
        entry.connect_changed(move |entry| {
            let valid = validate(&entry.text());
            error.set_visible(!entry.text().is_empty() && !valid);
            if let Some(dialog) = weak_dialog.upgrade() {
                dialog.set_response_enabled("apply", valid);
            }
        });
        let weak_dropdown = dropdown.downgrade();
        let weak_row = row.downgrade();
        let weak_edit = edit.downgrade();
        let choice = state.clone();
        let response_entry = entry.clone();
        dialog.connect_response(None, move |_, response| {
            if let Some(dropdown) = weak_dropdown.upgrade() {
                let code = response_entry.text().trim().to_lowercase();
                if response == "apply" && dropdown.is_sensitive() && validate(&code) {
                    *choice.value.borrow_mut() = (code != "auto").then(|| code.clone());
                    if choice.index() == CUSTOM_LANGUAGE {
                        *choice.custom.borrow_mut() = code;
                    }
                }
                // Restore the previous accepted value on Cancel/invalid input.
                dropdown.set_selected(choice.index());
                if let (Some(row), Some(edit)) = (weak_row.upgrade(), weak_edit.upgrade()) {
                    Self::update_row(&row, &edit, &choice);
                }
            }
            choice.dialog_open.set(false);
        });
        dialog.present();
        entry.grab_focus();
    }

    pub fn selected_language(&self) -> Option<String> {
        self.state.value.borrow().clone()
    }

    pub fn set_sensitive(&self, sensitive: bool) {
        self.dropdown.set_sensitive(sensitive);
        self.row.set_sensitive(sensitive);
    }
}

fn llm_model_picker(saved_model: Option<&str>) -> (adw::ActionRow, gtk::SingleSelection) {
    let initial_models: Vec<_> = saved_model.into_iter().collect();
    // ComboRow always selects an item on a nonempty list. Let this picker
    // show the offered IDs without selecting one on the user's behalf.
    let selection = gtk::SingleSelection::builder()
        .autoselect(false)
        .model(&gtk::StringList::new(&initial_models))
        .build();
    if saved_model.is_some() {
        selection.set_selected(0);
    }
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().unwrap();
        let label = gtk::Label::builder()
            .xalign(0.0)
            .hexpand(true)
            .single_line_mode(true)
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .build();
        let check = gtk::Image::from_icon_name("object-select-symbolic");
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        row.append(&label);
        row.append(&check);
        item.set_child(Some(&row));
        item.bind_property("selected", &check, "opacity")
            .transform_to(|_, selected: bool| Some(if selected { 1.0 } else { 0.0 }))
            .sync_create()
            .build();
    });
    factory.connect_bind(|_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().unwrap();
        let label = item
            .child()
            .unwrap()
            .first_child()
            .and_downcast::<gtk::Label>()
            .unwrap();
        let id = item
            .item()
            .and_downcast::<gtk::StringObject>()
            .unwrap()
            .string();
        label.set_label(&id);
        label.set_tooltip_text(Some(&id));
    });
    let list = gtk::ListView::new(Some(selection.clone()), Some(factory));
    list.set_single_click_activate(true);
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        // GTK ignores min_content_width when horizontal scrolling is disabled.
        .width_request(320)
        .max_content_height(300)
        .propagate_natural_height(true)
        .child(&list)
        .build();
    // Use the same native menu styling as ComboRow, with no separate list background.
    let popover = gtk::Popover::builder()
        .has_arrow(false)
        .child(&scroll)
        .build();
    popover.add_css_class("menu");
    // Reserve a constant amount of space, regardless of the model ID length.
    let label = gtk::Label::builder()
        .single_line_mode(true)
        .ellipsize(gtk::pango::EllipsizeMode::Middle)
        .width_chars(20)
        .max_width_chars(20)
        .build();
    let button = gtk::MenuButton::builder()
        .valign(Align::Center)
        .popover(&popover)
        .always_show_arrow(true)
        .child(&label)
        .build();
    let weak_button = button.downgrade();
    selection.connect_selected_item_notify(move |selection| {
        if let Some(button) = weak_button.upgrade() {
            let label = button.child().and_downcast::<gtk::Label>().unwrap();
            let id = selection
                .selected_item()
                .and_downcast::<gtk::StringObject>()
                .map(|id| id.string());
            let text = id.as_deref().unwrap_or("Choose a model");
            label.set_label(text);
            button.set_tooltip_text(Some(text));
            button.update_property(&[gtk::accessible::Property::Label(text)]);
        }
    });
    selection.notify("selected-item");
    let weak_popover = popover.downgrade();
    list.connect_activate(move |list, position| {
        if let Some(selection) = list.model().and_downcast::<gtk::SingleSelection>() {
            selection.set_selected(position);
        }
        if let Some(popover) = weak_popover.upgrade() {
            popover.popdown();
        }
    });
    let row = adw::ActionRow::builder()
        .title("Model")
        .subtitle("Refresh to list models. Apply closes Settings and loads your selection; wait for Model ready before rewriting.")
        .sensitive(saved_model.is_some())
        .use_markup(false)
        .build();
    row.add_suffix(&button);
    row.set_activatable_widget(Some(&button));
    (row, selection)
}

pub struct Preferences {
    pub window: adw::PreferencesWindow,
    pub update_on_startup: adw::SwitchRow,
    pub update_check: gtk::Button,
    pub update_status: adw::ActionRow,
    pub llm_host: adw::EntryRow,
    pub llm_port: adw::EntryRow,
    pub llm_https: adw::SwitchRow,
    pub llm_token: adw::PasswordEntryRow,
    pub llm_status: adw::ActionRow,
    pub llm_model: adw::ActionRow,
    pub llm_model_selection: gtk::SingleSelection,
    pub llm_reasoning: adw::ComboRow,
    pub llm_refresh: gtk::Button,
    pub llm_apply: gtk::Button,
    pub stt_apply: gtk::Button,
    pub model_label: gtk::Label,
    pub select_model: gtk::Button,
    pub gpu: gtk::Switch,
    pub gpu_backend: gtk::DropDown,
    pub language: LanguageSelector,
    pub device: gtk::DropDown,
    pub device_refresh: gtk::Button,
    pub device_row: adw::ActionRow,
    devices: RefCell<Vec<String>>,
    device_loading: Cell<bool>,
    device_unavailable: Cell<Option<u32>>,
    device_error: RefCell<Option<String>>,
}

impl Preferences {
    pub fn new(parent: &adw::ApplicationWindow, settings: &Settings) -> Self {
        let window = adw::PreferencesWindow::builder()
            .title("Settings")
            .transient_for(parent)
            .modal(true)
            .hide_on_close(true)
            .destroy_with_parent(true)
            .default_width(760)
            .default_height(650)
            .search_enabled(false)
            .build();
        let general = adw::PreferencesPage::builder()
            .title("General")
            .name("general")
            .icon_name("preferences-system-symbolic")
            .build();
        let updates = adw::PreferencesGroup::builder().title("Updates").build();
        let update_on_startup = adw::SwitchRow::builder()
            .title("Check for updates automatically")
            .subtitle("Check GitHub for a newer stable release at startup")
            .active(settings.check_updates_on_startup)
            .build();
        let update_check = gtk::Button::with_label("Check Now");
        update_check.set_valign(Align::Center);
        let update_status = adw::ActionRow::builder()
            .title("Check for updates")
            .subtitle(concat!("Installed version: ", env!("CARGO_PKG_VERSION")))
            .use_markup(false)
            .build();
        update_status.add_suffix(&update_check);
        updates.add(&update_on_startup);
        updates.add(&update_status);
        general.add(&updates);
        window.add(&general);
        let stt = adw::PreferencesPage::builder()
            .title("Speech to Text")
            .name("stt")
            .icon_name("audio-input-microphone-symbolic")
            .build();
        let config = adw::PreferencesGroup::builder()
            .title("Recognition")
            .build();
        let model_label = gtk::Label::builder()
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .max_width_chars(24)
            .build();
        let select_model = gtk::Button::builder().child(&model_label).build();
        select_model.set_valign(Align::Center);
        let model_row = adw::ActionRow::builder()
            .title("Local Whisper model")
            .build();
        model_row.add_suffix(&select_model);
        config.add(&model_row);
        let gpu = gtk::Switch::builder()
            .active(settings.use_gpu && crate::transcription::gpu_available_in_build())
            .sensitive(crate::transcription::gpu_available_in_build())
            .valign(Align::Center)
            .build();
        let backends = crate::transcription::gpu_backends_in_build();
        let gpu_subtitle = if backends.is_empty() {
            "CPU build — rebuild with vulkan, cuda, metal, or rocm to enable".to_owned()
        } else {
            format!("Compiled GPU backends: {}", backends.join(", "))
        };
        let gpu_row = adw::ActionRow::builder()
            .title("Hardware acceleration")
            .subtitle(&gpu_subtitle)
            .build();
        gpu_row.add_suffix(&gpu);
        config.add(&gpu_row);
        let compiled = crate::transcription::compiled_gpu_backends();
        let mut backend_names = vec!["Automatic (Whisper default)"];
        backend_names.extend(compiled.iter().map(|backend| backend.label()));
        let gpu_backend = gtk::DropDown::from_strings(&backend_names);
        gpu_backend.set_valign(Align::Center);
        let selected = settings
            .gpu_backend
            .and_then(|saved| compiled.iter().position(|backend| *backend == saved));
        gpu_backend.set_selected(selected.map_or(0, |index| index as u32 + 1));
        let backend_row = adw::ActionRow::builder()
            .title("GPU backend")
            .subtitle(if settings.gpu_backend.is_some() && selected.is_none() {
                "Saved backend is not in this build; Automatic is selected"
            } else {
                "Compiled backends; device availability is checked when transcription starts"
            })
            .sensitive(gpu.is_active() && gpu.is_sensitive())
            .build();
        backend_row.add_suffix(&gpu_backend);
        config.add(&backend_row);
        let row = backend_row.downgrade();
        gpu_backend.connect_selected_notify(move |_| {
            if let Some(row) = row.upgrade() {
                row.set_subtitle(
                    "Compiled backends; device availability is checked when transcription starts",
                );
            }
        });
        // Follow both the toggle and its busy/CPU-build sensitivity. Weak widget
        // references avoid cycles; changing this control never loads a GPU driver.
        for property in ["active", "sensitive"] {
            let row = backend_row.downgrade();
            gpu.connect_notify_local(Some(property), move |gpu, _| {
                if let Some(row) = row.upgrade() {
                    row.set_sensitive(gpu.is_active() && gpu.is_sensitive());
                }
            });
        }
        let language = LanguageSelector::new(&window, settings.language.as_deref());
        config.add(&language.row);
        // Preserve the saved name before discovery completes. Constructing
        // widgets must never open/enumerate native audio devices on GTK's thread.
        let devices: Vec<String> = settings.device.iter().cloned().collect();
        let mut names = vec!["Default microphone".to_owned()];
        names.extend(
            devices
                .iter()
                .map(|name| format!("{name} (not yet discovered)")),
        );
        let device =
            gtk::DropDown::from_strings(&names.iter().map(String::as_str).collect::<Vec<_>>());
        device.set_valign(Align::Center);
        device.set_selected(if devices.is_empty() { 0 } else { 1 });
        let device_refresh = gtk::Button::with_label("Refresh");
        device_refresh.set_valign(Align::Center);
        let device_row = adw::ActionRow::builder()
            .title("Audio input")
            .use_markup(false)
            .subtitle("Microphones have not been discovered yet")
            .build();
        device_row.add_suffix(&device);
        device_row.add_suffix(&device_refresh);
        config.add(&device_row);
        let stt_apply = gtk::Button::with_label("Apply");
        stt_apply.add_css_class("suggested-action");
        stt_apply.set_halign(Align::End);
        stt_apply.set_valign(Align::End);
        let stt_footer = adw::PreferencesGroup::builder()
            .valign(Align::End)
            .vexpand(true)
            .build();
        stt_footer.add(&stt_apply);
        stt.add(&config);
        stt.add(&stt_footer);
        window.add(&stt);
        let llm = adw::PreferencesPage::builder()
            .title("LLM")
            .name("llm")
            .icon_name("text-editor-symbolic")
            .build();
        let connection = adw::PreferencesGroup::builder()
            .title("llama.cpp server")
            .description("Text and instructions are sent to this server. HTTP is unencrypted; use HTTPS for untrusted networks. Tokens are kept only until the app closes.")
            .build();
        let llm_host = adw::EntryRow::builder()
            .title("Host / IP address")
            .text(&settings.llm.host)
            .build();
        let llm_port = adw::EntryRow::builder()
            .title("Port")
            .text(settings.llm.port.to_string())
            .build();
        let llm_https = adw::SwitchRow::builder()
            .title("Use HTTPS")
            .active(settings.llm.https)
            .build();
        let llm_token = adw::PasswordEntryRow::builder()
            .title("Auth token (optional, session only)")
            .build();
        let llm_refresh = gtk::Button::with_label("Refresh Models");
        llm_refresh.set_valign(Align::Center);
        let llm_status = adw::ActionRow::builder()
            .title("Connection")
            .subtitle("Click Refresh Models to check the server.")
            .use_markup(false)
            .build();
        llm_status.add_suffix(&llm_refresh);
        let (llm_model, llm_model_selection) =
            llm_model_picker(settings.llm_options.model.as_deref());
        let llm_reasoning = adw::ComboRow::builder()
            .title("Reasoning level")
            .subtitle("Support depends on the model and server; default leaves it unchanged.")
            .model(&gtk::StringList::new(&[
                "Server default",
                "Off",
                "Low",
                "Medium",
                "High",
            ]))
            .selected(
                crate::llm::Reasoning::ALL
                    .iter()
                    .position(|r| *r == settings.llm_options.reasoning)
                    .unwrap_or(0) as u32,
            )
            .build();
        connection.add(&llm_host);
        connection.add(&llm_port);
        connection.add(&llm_https);
        connection.add(&llm_token);
        connection.add(&llm_status);
        connection.add(&llm_model);
        connection.add(&llm_reasoning);
        let llm_apply = gtk::Button::with_label("Apply");
        llm_apply.set_sensitive(settings.llm_options.model.is_some());
        llm_apply.add_css_class("suggested-action");
        llm_apply.set_halign(Align::End);
        llm_apply.set_valign(Align::End);
        let llm_footer = adw::PreferencesGroup::builder()
            .valign(Align::End)
            .vexpand(true)
            .build();
        llm_footer.add(&llm_apply);
        llm.add(&connection);
        llm.add(&llm_footer);
        window.add(&llm);
        let preferences = Self {
            llm_host,
            llm_port,
            llm_https,
            llm_token,
            llm_status,
            llm_model,
            llm_model_selection,
            llm_reasoning,
            llm_refresh,
            llm_apply,
            stt_apply,
            window,
            update_on_startup,
            update_check,
            update_status,
            model_label,
            select_model,
            gpu,
            gpu_backend,
            language,
            device,
            device_refresh,
            device_row,
            devices: RefCell::new(devices),
            device_loading: Cell::new(false),
            device_unavailable: Cell::new(settings.device.as_ref().map(|_| 1)),
            device_error: RefCell::new(None),
        };
        preferences.set_model(settings.model.as_deref());
        preferences
    }

    pub fn set_model(&self, path: Option<&Path>) {
        let name = path
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy())
            .unwrap_or_else(|| "No model selected".into());
        self.model_label.set_text(&name);
        self.select_model
            .set_tooltip_text(path.map(Path::to_string_lossy).as_deref());
    }

    pub fn selected_device(&self) -> Option<String> {
        self.device
            .selected()
            .checked_sub(1)
            .and_then(|index| self.devices.borrow().get(index as usize).cloned())
    }

    pub fn devices_loading(&self) -> bool {
        self.device_loading.get()
    }

    pub fn refresh_device_controls(&self, busy: bool) {
        let enabled = !busy && !self.devices_loading();
        self.device.set_sensitive(enabled);
        self.device_refresh.set_sensitive(enabled);
    }

    pub fn begin_device_refresh(&self) {
        self.device_loading.set(true);
        self.refresh_device_controls(false);
        self.update_device_status();
    }

    pub fn finish_device_refresh(&self, result: Result<Vec<String>, String>) {
        let selected = self.selected_device();
        match result {
            Ok(mut devices) => {
                // Multiple devices may expose the same name; name-based capture
                // cannot distinguish them, so do not offer duplicate choices.
                let mut seen = std::collections::HashSet::new();
                devices.retain(|name| seen.insert(name.clone()));
                let missing = selected.as_ref().filter(|name| !devices.contains(name));
                let unavailable = missing.map(|name| {
                    devices.push(name.clone());
                    devices.len() as u32
                });
                let mut labels = vec!["Default microphone".to_owned()];
                labels.extend(devices.iter().enumerate().map(|(index, name)| {
                    if unavailable == Some(index as u32 + 1) {
                        format!("{name} (unavailable)")
                    } else {
                        name.clone()
                    }
                }));
                let index = selected
                    .as_ref()
                    .and_then(|name| devices.iter().position(|d| d == name))
                    .map_or(0, |index| index as u32 + 1);
                *self.devices.borrow_mut() = devices;
                self.device_unavailable.set(unavailable);
                self.device_error.borrow_mut().take();
                self.device.set_model(Some(&gtk::StringList::new(
                    &labels.iter().map(String::as_str).collect::<Vec<_>>(),
                )));
                self.device.set_selected(index);
            }
            Err(error) => {
                // Keep the existing choices and selection on failure. An error
                // is not evidence that a previously selected device vanished.
                *self.device_error.borrow_mut() = Some(error);
            }
        }
        self.device_loading.set(false);
        self.update_device_status();
    }

    pub fn update_device_status(&self) {
        if self.device_loading.get() {
            self.device_row.set_subtitle("Loading microphones…");
        } else if let Some(error) = self.device_error.borrow().as_ref() {
            self.device_row.set_subtitle(&format!(
                "Could not discover microphones: {error}. Use Refresh to retry."
            ));
        } else if self.device_unavailable.get() == Some(self.device.selected()) {
            self.device_row.set_subtitle("Selected microphone is unavailable. Reconnect it and refresh, or choose another input.");
        } else if self.devices.borrow().len()
            == usize::from(self.device_unavailable.get().is_some())
        {
            self.device_row
                .set_subtitle("No microphones found. Connect a microphone and refresh.");
        } else {
            self.device_row
                .set_subtitle("Use Refresh to update connected microphones.");
        }
    }
}
