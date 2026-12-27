//! GTK-dependent checks run through one entry point on one test thread. Keep
//! feature helpers as ordinary functions; pure tests may still run in parallel.
mod audio_queue;
mod construction;
mod devices;
mod lifecycle;
mod models;
mod preferences;
mod rewrite;
pub(super) mod support;
mod surfaces;
mod transcription;
mod unsaved;
mod zoom;

use super::{markdown_buffer, markdown_scroll, model_controller, text_zoom};
use adw::prelude::*;

#[test]
#[ignore = "requires a graphical display; see BUILD_FROM_SOURCE.md"]
fn settings_pages_and_menu_surfaces_build() {
    gtk::init().expect("Could not initialize GTK; run this suite with a graphical display or Xvfb");
    adw::init().expect("libadwaita initialization");

    macro_rules! run_scenarios {
        ($($scenario:expr),+ $(,)?) => {
            $(
                eprintln!("GTK scenario: {}", stringify!($scenario));
                $scenario;
            )+
        };
    }

    // Check settings controls before frame-timing-sensitive rendering checks.
    run_scenarios!(
        transcription::queued_audio_controls(),
        audio_queue::queue_interactions(),
        audio_queue::sequential_batch(),
        audio_queue::batch_failures_and_cancel(),
        audio_queue::incomplete_batch_warns_only_after_final_file(),
        audio_queue::batch_model_failure_ends_the_queue_once(),
        audio_queue::file_boundary_rendering(),
        audio_queue::large_transcript_edit_and_file_boundary(),
        audio_queue::single_file_time_remaining(),
        lifecycle::closing_discards_entire_audio_batch(),
        unsaved::header_unsaved_indicator(),
        unsaved::transcript_text_presence_tracks_unicode_and_undo(),
        lifecycle::empty_edits_close_without_autosave(),
        lifecycle::autosave_and_recovery(),
        lifecycle::update_handoff_respects_cancellation_and_autosave(),
        super::update::test_release_notice(),
        lifecycle::close_confirmation_offers_autosave_for_new_worker_output(),
        lifecycle::failed_autosave_keeps_content(),
        lifecycle::discard_after_preferences_failure_removes_snapshot(),
        lifecycle::lifecycle_job_ownership(),
        lifecycle::final_save_ordering(),
        lifecycle::failed_save_retry(),
        lifecycle::exit_without_updating_keeps_saved_recovery(),
        lifecycle::closing_with_defaults_preserves_malformed_preferences_backup(),
        preferences::recognition_apply_closes_and_saves(),
        rewrite::rewrite_generation_states(),
        rewrite::refresh_models_populates_only_current_server_results(),
        rewrite::model_loading_controls_and_readiness_follow_selection(),
        transcription::incremental_transcript_updates(),
        markdown_buffer::test_markdown_buffer(),
        markdown_buffer::test_markdown_scrolling(),
        markdown_scroll::test_scroll_lifecycle(),
        text_zoom::test_markdown_zoom(),
        text_zoom::test_font_zoom(),
        text_zoom::test_shared_recognized_zoom(),
        zoom::font_zoom_panes(),
    );

    let parent = adw::ApplicationWindow::builder().build();
    run_scenarios!(
        devices::device_discovery_states(&parent),
        preferences::language_selection(&parent),
        construction::shared_app_construction(),
        preferences::recognition_context_controls(),
        preferences::prompt_placeholders_and_restore(),
        models::model_library_window(&parent),
        models::replacement_confirmation(),
        transcription::editable_transcript(),
        transcription::blank_transcript_starts_fresh(),
        transcription::transcript_document_states(),
        transcription::transcription_session_controls(),
        model_controller::tests::operation_controls(),
        models::model_availability_states(),
        // Additional deterministic regression cases; no native audio/network work.
        models::replaced_scan_discards_stale_results(),
        devices::discovery_disconnect_and_retry(),
        transcription::failed_session_restores_controls(),
        rewrite::failed_generation_restores_controls(),
        model_controller::tests::operation_failure_controls(),
        surfaces::settings_pages_and_menu_surfaces(&parent),
    );
    parent.destroy();
    support::destroy_windows();
}
