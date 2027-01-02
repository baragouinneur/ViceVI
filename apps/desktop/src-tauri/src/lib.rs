mod commands;
mod external_mod;
mod state;

use state::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::initialize())
        .invoke_handler(tauri::generate_handler![
            commands::detect_installations,
            commands::get_profiles,
            commands::create_demo_profile,
            commands::launch_dev_sandbox,
            commands::add_profile,
            commands::set_active_profile,
            commands::validate_profile,
            commands::relink_profile,
            commands::start_index,
            commands::pause_index,
            commands::resume_index,
            commands::cancel_index,
            commands::get_index_status,
            commands::list_archives,
            commands::list_archive_entries,
            commands::list_archive_entries_paged,
            commands::search_entries,
            commands::preview_entry,
            commands::set_custom_label,
            commands::import_name_dictionary,
            commands::get_edit_workspace,
            commands::set_edit_mode,
            commands::stage_text_edit,
            commands::stage_texture_replace,
            commands::stage_audio_replace,
            commands::stage_raw_replace,
            commands::revert_staged_change,
            commands::list_mods,
            commands::install_mod_folder,
            commands::set_mod_enabled,
            commands::check_deploy,
            commands::deploy_mods,
            commands::rollback_deploy,
            commands::install_mod_package,
            commands::reorder_mods,
            commands::list_deploy_receipts,
            commands::revert_all_staged_changes,
            commands::export_staged_as_mod,
            commands::extract_entry_to_file,
            commands::batch_extract_entries,
            commands::export_audio_stream,
            commands::export_texture_dds,
            commands::check_for_updates,
            commands::open_release_url,
            commands::download_and_verify_update,
            commands::launch_verified_installer,
            commands::get_pending_update,
            commands::auto_check_and_download_update,
            commands::apply_update_and_restart,
            commands::reveal_in_file_manager,
            commands::verify_archive_integrity,
            commands::get_archive_info,
            commands::remove_profile,
            commands::update_profile_settings,
            commands::get_key_source_status,
            commands::uninstall_mod,
            commands::start_harvest,
            commands::cancel_harvest,
            commands::export_harvested_dictionary,
            commands::list_mod_presets,
            commands::save_mod_preset,
            commands::apply_mod_preset,
            commands::delete_mod_preset,
            commands::export_mod_preset,
            commands::import_mod_preset,
            commands::read_mod_manifest,
            commands::save_mod_manifest,
            commands::preview_mod_patch,
            commands::inspect_entry_research,
            commands::set_bcpack_tables_path,
            commands::diagnose_retail_install,
            commands::load_vehicle_studio,
            commands::export_vehicle_glb,
            external_mod::inspect_external_native_source,
            external_mod::preview_external_native_studio,
            external_mod::apply_native_replace_pack,
            external_mod::create_native_addon_mod,
            commands::get_entry_thumbnail,
            commands::preview_texture_mip,
            commands::export_all_textures,
            commands::stage_ztd_add_texture,
            commands::stage_ztd_remove_texture,
            commands::exit_app,
        ])
        .run(tauri::generate_context!())
        .expect("error while running ViceVI");
}
