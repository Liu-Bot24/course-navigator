"""Recollect selected 0.1.9 tests verbatim with the two client factories."""
import functools
import json
import sys
import runner_fixture
import generation_fixture
import test_track_languages
import test_identity_races
import test_interaction_regressions
import test_source_and_queue_regressions
import test_source_provenance

import pytest

import test_app
import test_data_integrity
import test_library_summary
import test_malformed_urls
import test_source_invalidation
import test_web_assets
from course_navigator.app import _write_model_env


@pytest.fixture(params=["python", "rust"])
def backend(request, monkeypatch):
    if request.param == "python":
        return
    start = request.getfixturevalue("rust_client")
    directory = request.getfixturevalue("tmp_path") / ".runner"
    directory.mkdir()
    name = request.node.originalname
    modules = (test_app, test_source_invalidation, test_data_integrity, test_malformed_urls,
               test_identity_races, test_interaction_regressions, test_source_and_queue_regressions,
               test_source_provenance, test_track_languages)
    generation = name in GENERATION or name in {"test_caching_text_work", "test_running_download_allows_generation"}
    for module in modules:
        if not generation and hasattr(module, "Event"):
            monkeypatch.setattr(module, "Event", lambda: runner_fixture.Barrier(directory))

    def make_client(tmp_path, runner=None, env_path=None, settings=None, workspace_dir=None,
                    web_dist_dir=None):
        # The old tests keep callback observations in local lists and dicts.
        spies = sys._getframe(1).f_locals.copy()
        values = runner_fixture.scenario(name, request.node.callspec.params, runner, spies)
        if generation:
            generation_fixture.setup(request, name, values)
        (directory / "scenario.json").write_text(json.dumps(values), encoding="utf8")
        tmp_path.mkdir(parents=True, exist_ok=True)
        workspace = workspace_dir or (settings and settings.workspace_dir) or tmp_path
        if settings is not None:
            env_path = env_path or tmp_path / ".fixture.env"
            _write_model_env(env_path, settings)
        client = start(workspace, fake=directory, data=tmp_path, env_path=env_path, dist=web_dist_dir,
                       host=settings.web_host if settings else "127.0.0.1",
                       port=settings.web_port if settings else 15173)
        if "partial_generation_writes" in name:
            # The test allocates its write spy after creating the client.
            frame = sys._getframe(1)
            spies["write_log"] = lambda: frame.f_locals["writes"]
        runner_fixture.attach(client, directory, runner, spies, name)
        return client

    def from_options(options, **_):
        data = options.pop("data_dir", None) or options["settings"].data_dir
        return make_client(data, **options)

    for module in modules:
        monkeypatch.setattr(module, "make_client", make_client)
    for module in (test_web_assets, test_library_summary):
        monkeypatch.setattr(module, "create_app", lambda **kwargs: kwargs)
        monkeypatch.setattr(module, "TestClient", from_options)


GENERATION = set()


def collect(module, names, *, generation=False):
    for suffix in names.split():
        name = "test_" + suffix
        if generation:
            GENERATION.add(name)
        original = getattr(module, name)

        @pytest.mark.usefixtures("backend")
        @functools.wraps(original)
        def run(*args, _test=original, **kwargs):
            return _test(*args, **kwargs)

        globals()[name] = run


collect(test_app, """
health_route
save_cookie_text_accepts_cookie_header
save_cookie_text_accepts_browser_extension_json
save_cookie_text_keeps_http_only_netscape_rows
save_cookie_text_rejects_unusable_cookie_text
local_request_guard_rejects_foreign_hosts_and_cross_site_writes
local_request_guard_allows_the_web_page_and_local_clients
local_request_guard_accepts_any_host_when_bound_to_all_addresses
local_request_guard_ignores_the_unused_api_host
import_course_package_rejects_a_source_that_reads_as_a_downloader_option
import_course_package_writes_course_record_to_workspace_only
workspace_copies_legacy_course_records_and_downloads_once
library_state_is_persisted_and_normalized
model_settings_can_be_read_and_updated
create_app_allows_configured_web_origin
asr_search_settings_can_be_read_and_updated_without_exposing_keys
online_asr_settings_can_be_read_and_updated_without_exposing_keys
online_asr_settings_can_disable_provider
asr_cache_status_reports_audio_cache_and_default_auto_cleanup
asr_cache_cleanup_removes_audio_files_but_keeps_subtitle_files
asr_cache_auto_cleanup_setting_persists_to_env
existing_empty_workspace_receives_legacy_items_and_downloads
startup_backfills_missing_study_guidance_fields
external_video_path_is_not_rewritten_to_workspace_file_with_same_name
""")
collect(test_library_summary, """summary_is_small_sorted_and_tracks_file_and_instance_changes
summary_does_not_cache_availability_of_downloads""")
collect(test_web_assets, "built_pages_are_served_next_to_the_api without_a_build_only_the_api_is_served")
collect(test_source_invalidation, "saved_service_key_follows_actual_endpoint")

for module, cases in [
    (test_data_integrity, "corrupt_record_is_reported_without_hiding_healthy_courses"),
    (test_malformed_urls, "unparseable_legacy_url_keeps_course_readable"),
    (test_app, """
import_course_package_saves_finished_course_without_local_artifacts
course_title_can_be_renamed_and_is_preserved_on_refresh
course_title_and_translated_title_can_be_saved_together
course_collection_and_index_can_be_edited_and_cleared
incomplete_cached_translation_is_hidden_from_response
saving_an_unchanged_transcript_keeps_the_translation
an_unchanged_save_keeps_stored_times_so_verified_material_stays_valid
delete_local_video_keeps_local_import_course_and_removes_video_file
delete_local_import_course_removes_imported_video_file
external_video_route_serves_linked_file
delete_external_video_course_keeps_original_file
video_route_serves_downloaded_file
delete_item_removes_record_and_artifacts
delete_item_removes_stale_download_files_even_without_local_video_path
delete_local_video_keeps_course_item
"""),
]:
    collect(module, cases)


collect(test_app, """
extract_route_saves_course_item
deeplearning_lesson_url_uses_lesson_slug_as_display_title
new_lessons_receive_next_course_index_in_collection
imported_course_can_cache_video_after_reusing_deleted_id
imported_course_can_bind_external_video_source_without_losing_artifacts
external_video_course_can_change_to_another_external_video_source
external_video_course_can_change_to_remote_video_source
workspace_video_course_cannot_change_video_source_directly
missing_workspace_video_file_can_bind_replacement_source
video_source_picker_binds_single_external_file_to_existing_course
workspace_video_picker_imports_single_file_to_existing_course
workspace_video_picker_rejects_existing_workspace_video
workspace_video_picker_cancel_returns_current_item
workspace_keeps_course_records_and_downloads_separate_from_process_files
youtube_url_keeps_extractor_title_instead_of_guessing_from_url
extract_route_uses_transcript_duration_when_metadata_has_none
preview_route_saves_metadata_without_extracting_subtitles
preview_route_preserves_existing_transcript_and_cache
extract_route_fails_when_subtitles_and_asr_are_unavailable
extract_job_fails_when_source_first_fallback_returns_no_transcript
extract_route_falls_back_to_asr_when_subtitles_are_unavailable
extract_route_source_first_falls_back_to_online_asr_when_configured
extract_route_does_not_fall_back_to_asr_when_source_subtitles_are_advertised
extract_route_can_force_asr_source
extract_route_auto_cleans_asr_audio_when_cache_exceeds_threshold
extract_route_keeps_asr_audio_when_auto_cleanup_is_disabled
extract_job_can_force_asr_source_with_progress
running_extract_job_can_be_cancelled_before_saving_transcript
running_extract_job_passes_cancel_signal_to_local_asr_runner
running_extract_job_passes_cancel_signal_to_online_asr
extract_route_can_force_online_asr_source
extract_uses_safe_id_for_subtitle_directory
download_route_updates_local_video_path
download_job_reports_progress_and_updates_local_video_path
running_download_job_can_be_cancelled_before_binding_cached_video
running_download_job_passes_cancel_signal_to_runner
sync_download_failure_cleans_partial_video_files
download_job_failure_cleans_partial_video_files
import_local_video_copies_file_to_workspace_downloads_and_creates_course_item
import_external_video_paths_links_files_without_copying
import_workspace_video_paths_copies_multiple_files
import_external_video_path_rejects_missing_file
import_external_video_path_rejects_unsupported_file_type
local_video_file_picker_imports_selected_paths
local_video_file_picker_returns_empty_list_when_cancelled
local_video_file_picker_reports_picker_failures
import_local_video_assigns_next_index_in_unfiled_collection
existing_local_video_backfills_duration_and_course_index
import_local_video_keeps_title_and_uses_safe_id_for_non_ascii_filename
local_video_extract_job_runs_asr_from_workspace_file
local_video_extract_job_source_first_falls_back_to_local_asr_when_online_is_disabled
local_video_extract_job_source_first_fails_when_asr_fallback_fails
external_video_extract_job_runs_asr_from_linked_file
local_video_extract_job_supports_online_asr_from_workspace_file
local_video_extract_job_source_first_falls_back_to_online_asr_when_configured
local_video_download_route_rejects_recaching
playback_source_resolves_missing_remote_stream_url
playback_source_does_not_refresh_local_workspace_video
extract_route_preserves_local_cache_when_refreshing_subtitles
download_job_cleans_file_when_course_is_deleted_during_download
""")

collect(test_data_integrity, """
deleted_course_is_not_restored_by_old_extraction
same_platform_id_on_different_origins_does_not_mix_courses
preview_keeps_collection_group
binding_new_remote_source_invalidates_old_playback_metadata
""")

collect(test_identity_races, """
nonempty_unresolved_metadata_upgrades_in_same_instance
different_stable_platform_identity_is_not_upgraded_by_url
unresolved_identity_upgrade_rejects_intervening_source_change
deleted_external_extraction_cleans_directory_created_after_deletion
""")

collect(test_interaction_regressions, """
extraction_keeps_user_edits_across_entire_operation
transcript_edit_does_not_discard_same_source_download
bad_remote_binding_is_rejected_before_persistence
legacy_bad_url_does_not_poison_unrelated_courses
playback_refresh_uses_latest_transcript_duration
url_validation_keeps_existing_extractor_input_forms
playback_refresh_still_rejects_overlapping_changes
metadata_resolution_of_unknown_alias_preserves_starting_inputs
regular_subtitle_files_supply_actual_language
""")

collect(test_malformed_urls, """
invalid_legacy_source_cannot_match_through_metadata_alias
valid_source_still_matches_its_metadata_alias
""")

collect(test_source_and_queue_regressions, """
bound_remote_source_can_be_resolved_again
remote_to_workspace_binding_does_not_steal_the_old_remote_source
distinct_ports_have_distinct_source_identities
youtube_aliases_and_explicit_default_port_still_match
stale_workspace_picker_cannot_overwrite_reimported_video
stale_local_video_delete_cannot_remove_reimported_file
delete_during_workspace_copy_only_cleans_old_owned_files
""")

collect(test_source_invalidation, """
deleted_source_alias_cannot_return_after_metadata
""")

collect(test_source_provenance, """
rebinding_external_video_invalidates_running_asr_input
missing_extractor_identity_falls_back_to_url
""")

@pytest.mark.usefixtures("backend")
def test_caching_same_video_does_not_invalidate_extraction(tmp_path, monkeypatch):
    test_interaction_regressions.test_caching_same_video_does_not_invalidate_text_work(
        tmp_path, monkeypatch, "extract")


@pytest.mark.usefixtures("backend")
@pytest.mark.parametrize("kind", ["extract", "download"])
def test_cancelled_tail_physical_limit(tmp_path, kind):
    """HTTP equivalent of the pool-instrumented test, with the real 64-slot limit."""
    import threading
    from test_data_integrity import terminal, URL

    release = threading.Event()
    started = threading.Event()

    class Blocking(test_app.FakeRunner):
        def extract_subtitles(self, *args, **kwargs):
            started.set()
            assert release.wait(10)
            return super().extract_subtitles(*args, **kwargs)

        def download_video(self, *args, **kwargs):
            started.set()
            assert release.wait(10)
            return super().download_video(*args, **kwargs)

    client = test_app.make_client(tmp_path, runner=Blocking())
    item = client.post("/api/preview", json={"url": URL}).json()
    route = "/api/extract-jobs" if kind == "extract" else f"/api/items/{item['id']}/download-jobs"
    head = client.post(route, json={"url": URL}).json()
    rust = tmp_path / ".runner"
    try:
        if rust.exists():
            assert runner_fixture.Barrier(rust).wait(3)
        else:
            assert started.wait(3)
        for _ in range(63):
            result = client.post(route, json={"url": URL})
            assert result.status_code == 200
            key = result.json()["job_id"]
            assert client.post(f"/api/jobs/{key}/cancel").json()["status"] == "cancelled"
        assert client.post(route, json={"url": URL}).status_code == 429
    finally:
        release.set()
        if rust.exists():
            runner_fixture.Barrier(rust).set()
    assert terminal(client, head["job_id"])["status"] == "succeeded"


@pytest.mark.usefixtures("backend")
def test_detach_record_write_failure(tmp_path, monkeypatch):
    """Inject a real filesystem failure at Rust's record replacement boundary."""
    import os
    import stat
    if not (tmp_path / ".runner").exists():
        return test_source_and_queue_regressions.test_failed_detach_record_write_restores_video_file(tmp_path, monkeypatch)
    client = test_app.make_client(tmp_path)
    item = client.post("/api/local-videos", files={"file": ("lesson.mp4", b"recoverable video", "video/mp4")}).json()
    record = tmp_path / "items" / (item["id"] + ".json")
    target = record if os.name == "nt" else record.parent
    original = target.stat().st_mode
    target.chmod(stat.S_IREAD if os.name == "nt" else 0o555)
    try:
        assert client.delete(f"/api/items/{item['id']}/local-video").status_code == 500
    finally:
        target.chmod(original)
    assert client.get(f"/api/items/{item['id']}/video").content == b"recoverable video"
    assert not list((tmp_path / "downloads").rglob("*.retired"))


@pytest.mark.usefixtures("backend")
@pytest.mark.parametrize("request_language", ["en", "auto"])
@pytest.mark.parametrize("track_language", ["en", "zh", None])
def test_hls_language_before_translation(tmp_path, monkeypatch, request_language, track_language):
    """HLS track provenance and translation with a loopback origin."""
    from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
    from threading import Thread
    from types import SimpleNamespace
    from course_navigator import ytdlp
    from test_data_integrity import URL

    class Origin(BaseHTTPRequestHandler):
        def do_GET(self):
            language = f',LANGUAGE="{track_language}"' if track_language else ""
            routes = {
                "/master.m3u8": f'#EXTM3U\n#EXT-X-MEDIA:TYPE=SUBTITLES,NAME="Track"{language},URI="subs/list.m3u8"\n',
                "/subs/list.m3u8": "#EXTM3U\none.vtt\n#EXT-X-ENDLIST\n",
                "/subs/one.vtt": "WEBVTT\n\n00:00.000 --> 00:04.000\nA sentence\n",
            }
            self.send_response(200)
            self.end_headers()
            self.wfile.write(routes[self.path].encode())

    with ThreadingHTTPServer(("127.0.0.1", 0), Origin) as server:
        thread = Thread(target=server.serve_forever, kwargs={"poll_interval": 0.02})
        thread.start()
        manifest = f"http://127.0.0.1:{server.server_port}/master.m3u8"

        class HlsRunner(ytdlp.YtDlpRunner):
            def fetch_metadata(self, request):
                return test_app.FakeRunner().fetch_metadata(request).model_copy(update={"hls_manifest_url": manifest})

        monkeypatch.setattr(ytdlp, "_run_with_browser_cookie_retry",
                            lambda command, request, cache: (SimpleNamespace(returncode=0, stderr=""), request))
        try:
            client = test_app.make_client(tmp_path, runner=HlsRunner(binary="fixture"))
            response = client.post("/api/extract", json={"url": URL, "language": request_language})
            assert response.status_code == 200
            assert response.json()["transcript_language"] == track_language
            assert response.json()["transcript"][0]["text"] == "A sentence"
            from test_data_integrity import terminal
            item = response.json()
            job = client.post(f"/api/items/{item['id']}/translation-jobs", json={"output_language": "en"}).json()
            assert terminal(client, job["job_id"])["status"] == ("succeeded" if track_language == "en" else "failed")
        finally:
            server.shutdown()
            thread.join()


@pytest.mark.usefixtures("backend")
@pytest.mark.parametrize("track,tag", [("ai-zh", "zh"), ("ai-en", "en"), ("ai-ja", "ja"), ("zh-CN", "zh-CN")])
def test_platform_language_before_translation(tmp_path, track, tag):
    class TrackRunner(test_app.FakeRunner):
        def fetch_metadata(self, request):
            return super().fetch_metadata(request).model_copy(update={"extractor": "bilibili", "subtitles": [track]})

    client = test_app.make_client(tmp_path, runner=TrackRunner())
    result = client.post("/api/extract", json={"url": "https://www.bilibili.com/video/BVfixture"}).json()
    assert result["transcript_language"] == tag
    assert client.get("/api/items/" + result["id"]).json()["transcript_language"] == tag

collect(test_app, """
course_translated_title_can_be_edited_and_cleared_with_title_change
generate_study_route_updates_item
generate_study_without_a_model_says_why_and_keeps_the_material
generate_study_route_passes_saved_metadata_to_ai
generate_study_route_uses_request_detail_level
study_job_passes_saved_metadata_to_ai
study_job_uses_request_detail_level
running_study_job_passes_cancel_signal_to_ai
generate_study_route_accepts_chinese_output_language
study_job_generates_in_background
study_job_saves_partial_study_sections_before_completion
study_job_partial_study_preserves_existing_time_map_until_new_ranges
study_job_section_failure_marks_failed_and_keeps_existing_study
study_job_full_provider_failure_marks_failed_and_keeps_existing_study
study_job_full_failure_restores_existing_study_after_partial_save
running_study_job_can_be_cancelled_and_restores_existing_study
queued_study_job_can_be_cancelled_before_it_runs
study_jobs_for_same_course_run_serially_without_old_failure_overwriting_new_success
translation_job_writes_translated_transcript
running_translation_job_can_be_cancelled_before_saving_translation
running_translation_job_passes_cancel_signal_to_ai
transcript_update_saves_corrected_source_and_clears_cached_translation
study_generation_uses_saved_corrected_transcript
asr_correction_job_uses_selected_profile_and_exposes_suggestions
running_asr_correction_job_can_be_cancelled_before_storing_result
running_asr_correction_job_passes_cancel_signal_to_ai
asr_correction_job_uses_saved_search_credentials
model_list_endpoint_uses_saved_profile_key
model_list_endpoint_adds_v1_for_anthropic_base
model_list_endpoint_adds_v1_for_anthropic_path_prefix
""", generation=True)

collect(test_data_integrity, """
study_does_not_overwrite_edits_made_while_model_runs
model_list_does_not_send_stored_key_to_another_service
completed_jobs_are_bounded_but_running_jobs_are_kept
full_queue_rejects_new_work_without_interrupting_active_job
partial_generation_writes_course_only_at_final_commit
""", generation=True)

collect(test_interaction_regressions, """
generation_and_cache_use_same_metadata_inputs
""", generation=True)

collect(test_identity_races, """
profile_edit_and_generation_share_endpoint_rules
""", generation=True)

collect(test_source_and_queue_regressions, """
invalid_asr_does_not_consume_queue_capacity
asr_cancel_before_final_publication_prevents_result
unknown_language_model_confirmed_echo_is_kept_by_api
known_matching_source_is_not_hidden_from_api
failed_translation_cannot_be_filled_with_source_as_success
""", generation=True)

collect(test_source_provenance, """
manual_subtitle_replacement_does_not_inherit_video_language
subtitle_edit_keeps_known_track_language
selected_subtitle_track_language_takes_precedence_over_video_language
explicit_language_on_manual_subtitles_allows_same_language_reuse
""", generation=True)

collect(test_track_languages, """
platform_ai_track_language_survives_extraction
echo_completion_respects_language_evidence
previously_saved_ai_track_language_is_compatible
""", generation=True)

@pytest.mark.usefixtures("backend")
@pytest.mark.parametrize("task", ["study", "translation"])
def test_caching_text_work(tmp_path, monkeypatch, task):
    test_interaction_regressions.test_caching_same_video_does_not_invalidate_text_work(
        tmp_path, monkeypatch, task)


@pytest.mark.usefixtures("backend")
def test_model_settings_default_env_path_does_not_follow_process_cwd(tmp_path, monkeypatch):
    """Both hosts point at a fixed, synthetic configuration outside the changed cwd."""
    import course_navigator.app as app

    config = tmp_path / "host" / ".env"
    config.parent.mkdir()
    monkeypatch.setattr(app, "default_env_path", lambda: config)
    if (tmp_path / ".runner").exists():
        monkeypatch.setattr(test_app, "create_app", lambda **options: options)
        monkeypatch.setattr(test_app, "TestClient", lambda options, **_: test_app.make_client(
            options["data_dir"], settings=options["settings"], workspace_dir=options["workspace_dir"],
            env_path=config))
    test_app.test_model_settings_default_env_path_does_not_follow_process_cwd(tmp_path, monkeypatch)


@pytest.mark.usefixtures("backend")
def test_failed_settings_write_keeps_memory_and_disk_unchanged(tmp_path, monkeypatch):
    import os
    import stat

    if not (tmp_path / ".runner").exists():
        return test_data_integrity.test_failed_settings_write_keeps_memory_and_disk_unchanged(tmp_path, monkeypatch)
    config = tmp_path / "settings.env"
    config.write_text("UNCHANGED=yes\n", encoding="utf8")
    client = test_app.make_client(tmp_path, env_path=config)
    before = client.get("/api/settings/asr-cache").json()
    target = config if os.name == "nt" else config.parent
    mode = target.stat().st_mode
    target.chmod(stat.S_IREAD if os.name == "nt" else 0o555)
    try:
        result = client.put("/api/settings/asr-cache", json={"auto_cleanup_enabled": False})
        assert result.status_code >= 400
    finally:
        target.chmod(mode)
    assert client.get("/api/settings/asr-cache").json() == before
    assert config.read_text(encoding="utf8") == "UNCHANGED=yes\n"


@pytest.mark.usefixtures("backend")
@pytest.mark.parametrize("task", ["study", "translation"])
def test_running_download_allows_generation(tmp_path, monkeypatch, task):
    from threading import Event

    import course_navigator.app as app
    from test_data_integrity import URL, material, terminal

    barrier = runner_fixture.Barrier(tmp_path / ".runner") if (tmp_path / ".runner").exists() else None
    started, release = (barrier, barrier) if barrier else (Event(), Event())
    generated = Event()

    class PausedDownload(test_app.FakeRunner):
        def download_video(self, *args, **kwargs):
            started.set()
            assert release.wait(8)
            return super().download_video(*args, **kwargs)

    def generate(**kwargs):
        generated.set()
        if task == "study":
            return material()
        return [s.model_copy(update={"text": "课程译文"}) for s in kwargs["transcript"]]

    monkeypatch.setattr(app, "generate_study_material", generate)
    monkeypatch.setattr(app, "translate_transcript_material", generate)
    client = test_app.make_client(tmp_path, runner=PausedDownload())
    item = client.post("/api/extract", json={"url": URL}).json()
    download = client.post(f"/api/items/{item['id']}/download-jobs", json={"url": URL}).json()
    try:
        assert started.wait(3)
        job = client.post(f"/api/items/{item['id']}/{task}-jobs").json()
        assert generated.wait(3), "generation did not start while the download was running"
        assert terminal(client, job["job_id"])["status"] == "succeeded"
    finally:
        release.set()
    assert terminal(client, download["job_id"])["status"] == "succeeded"
    saved = json.loads((tmp_path / "items" / f"{item['id']}.json").read_bytes())
    assert saved["local_video_path"]
    assert saved["video_source_type"] == "workspace"
    assert saved["study"]

@pytest.mark.usefixtures("backend")
def test_deleting_course_cancels_unbound_extraction(tmp_path):
    from test_data_integrity import terminal

    from threading import Event

    directory = tmp_path / ".runner"
    started, release = ((runner_fixture.Barrier(directory), runner_fixture.Barrier(directory))
                        if directory.exists() else (Event(), Event()))
    first = "https://www.youtube.com/watch?v=first"
    second = "https://www.youtube.com/watch?v=second"

    class BlockingRunner(test_app.FakeRunner):
        def fetch_metadata(self, request):
            return super().fetch_metadata(request).model_copy(update={"id": request.url.split("v=")[-1]})

        def extract_subtitles(self, *args, **kwargs):
            started.set()
            assert release.wait(8)
            return super().extract_subtitles(*args, **kwargs)

    client = test_app.make_client(tmp_path, runner=BlockingRunner())
    client.post("/api/extract-jobs", json={"url": first}).raise_for_status()
    try:
        assert started.wait(3)
        job = client.post("/api/extract-jobs", json={"url": second}).json()
        item = client.post("/api/preview", json={"url": second}).json()
        client.delete(f"/api/items/{item['id']}").raise_for_status()
        result = terminal(client, job["job_id"])
        assert (result["status"], result["message"]) == ("cancelled", "字幕提取已取消")
    finally:
        release.set()


@pytest.mark.usefixtures("backend")
def test_downloads_link_reuses_cache_and_contains_writes(tmp_path):
    import os
    import subprocess
    from pathlib import Path

    from test_data_integrity import URL

    def link(path, target):
        if os.name == "nt":
            subprocess.run(["cmd.exe", "/d", "/c", "mklink", "/J", str(path), str(target)],
                           check=True, capture_output=True)
        else:
            path.symlink_to(target, target_is_directory=True)

    workspace = tmp_path / "workspace"
    records = workspace / "items"
    cache = tmp_path / "sibling-cache"
    outside = tmp_path / "outside"
    for directory in (records, cache, outside):
        directory.mkdir(parents=True)
    link(workspace / "downloads", cache)
    link(cache / "escape", outside)
    (cache / "cached.mp4").write_bytes(b"cached")
    (outside / "private.mp4").write_bytes(b"outside")
    for key, path in [("cached", "downloads/cached.mp4"), ("escape", "downloads/escape/private.mp4")]:
        (records / f"{key}.json").write_text(json.dumps({
            "id": key, "source_url": URL, "title": key, "created_at": "2026-01-01T00:00:00Z",
            "local_video_path": path, "video_source_type": "workspace",
        }), encoding="utf8")
    client = test_app.make_client(tmp_path, workspace_dir=workspace)
    item = client.get("/api/items/cached").json()
    assert item["local_video_path"] and item["video_source_type"] == "workspace"
    assert client.get("/api/items/cached/video").content == b"cached"
    assert client.get("/api/items/escape/video").status_code == 404
    result = client.post("/api/items/cached/download", json={"url": URL})
    assert result.status_code == 200, result.text
    path = workspace / Path(result.json()["path"])
    assert path.resolve().is_relative_to(cache.resolve())
    assert path.read_bytes() == b"video"
