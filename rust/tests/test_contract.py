"""Recollect selected 0.1.9 tests verbatim with the two client factories."""
import functools

import pytest

import test_app
import test_data_integrity
import test_library_summary
import test_malformed_urls
import test_source_invalidation
import test_web_assets
from course_navigator.app import _write_model_env


# Only these out-of-scope requests use the old offline FakeRunner. No P4 route can fall back.
SETUP = {"/api/extract", "/api/preview", "/api/local-videos", "/api/local-video-paths",
         "/api/items/abc123/download"}


@pytest.fixture(params=["python", "rust"])
def backend(request, monkeypatch):
    if request.param == "python":
        return
    start = request.getfixturevalue("rust_client")
    original = test_app.make_client

    def make_client(tmp_path, runner=None, env_path=None, settings=None, workspace_dir=None,
                    web_dist_dir=None):
        workspace = workspace_dir or (settings and settings.workspace_dir) or tmp_path
        if settings is not None:
            env_path = env_path or tmp_path / ".fixture.env"
            _write_model_env(env_path, settings)
        client = start(workspace, data=tmp_path, env_path=env_path, dist=web_dist_dir,
                       host=settings.web_host if settings else "127.0.0.1",
                       port=settings.web_port if settings else 15173)
        if request.node.originalname in MIXED:
            setup_client = original(tmp_path, runner, None, settings, workspace_dir)
            request.addfinalizer(setup_client.close)
            post = client.post

            def post_with_setup(url, **kwargs):
                if url in SETUP:
                    return setup_client.post(url, **kwargs)
                return post(url, **kwargs)

            client.post = post_with_setup
        return client

    def from_options(options, **_):
        data = options.pop("data_dir", None) or options["settings"].data_dir
        return make_client(data, **options)

    for module in (test_app, test_source_invalidation, test_data_integrity, test_malformed_urls):
        monkeypatch.setattr(module, "make_client", make_client)
    for module in (test_web_assets, test_library_summary):
        monkeypatch.setattr(module, "create_app", lambda **kwargs: kwargs)
        monkeypatch.setattr(module, "TestClient", from_options)


def collect(module, names):
    for suffix in names.split():
        name = "test_" + suffix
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

MIXED = set()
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
    MIXED.update("test_" + s for s in cases.split())
