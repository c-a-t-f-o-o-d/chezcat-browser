// Modules of the scripting hub: events.

#[path = "script_created_events.rs"]
mod script_created_events;
#[path = "script_window_size.rs"]
mod script_window_size;
#[path = "script_anchor_mouse.rs"]
mod script_anchor_mouse;
#[path = "script_focus_events.rs"]
mod script_focus_events;
#[path = "script_fragment_moves.rs"]
mod script_fragment_moves;
pub(crate) use script_fragment_moves::FragmentMoved;
#[path = "script_content_handlers.rs"]
mod script_content_handlers;
#[path = "script_dispatch.rs"]
mod script_dispatch;
#[path = "script_message_channel.rs"]
mod script_message_channel;
#[cfg(test)]
#[path = "script_listener_object_tests.rs"]
mod script_listener_object_tests;
#[cfg(test)]
#[path = "script_listener_object_realm_tests.rs"]
mod script_listener_object_realm_tests;
#[path = "script_listeners.rs"]
mod listener_store;
#[cfg(test)]
#[path = "script_listener_storage_tests.rs"]
mod listener_storage_tests;
#[cfg(test)]
#[path = "script_event_target_storage_tests.rs"]
mod event_target_storage_tests;
#[cfg(test)]
#[path = "script_document_dispatch_tests.rs"]
mod script_document_dispatch_tests;
#[cfg(test)]
#[path="script_passive_classname_attributes_tests.rs"]
mod script_passive_classname_attributes_tests;
#[cfg(test)]
#[path="script_passive_focus_attributes_tests.rs"]
mod script_passive_focus_attributes_tests;
#[cfg(test)]
#[path="script_focus_event_tests.rs"]
mod script_focus_event_tests;
#[cfg(test)]
#[path="script_keyboard_event_tests.rs"]
mod script_keyboard_event_tests;
#[cfg(test)]
#[path="script_animation_event_tests.rs"]
mod animation_event_tests;
#[cfg(test)]
#[path="script_wheel_event_tests.rs"]
mod wheel_event_tests;
#[cfg(test)]
#[path="script_error_event_tests.rs"]
mod error_event_tests;
#[cfg(test)]
#[path="script_passive_html_import_tests.rs"]
mod passive_html_import_tests;
#[cfg(test)]
#[path="script_native_focus_selector_tests.rs"]
mod native_focus_selector_tests;
#[cfg(test)]
#[path="script_event_author_prototype_tests.rs"]
mod event_author_prototype_tests;
#[cfg(test)]
#[path="script_passive_name_domstring_tests.rs"]
mod passive_name_domstring_tests;
#[cfg(test)]
#[path="script_passive_name_materialization_tests.rs"]
mod passive_name_materialization_tests;
#[cfg(test)]
#[path="script_submitter_form_method_tests.rs"]
mod submitter_form_method_tests;
#[cfg(test)]
#[path="script_submitter_form_enctype_tests.rs"]
mod submitter_form_enctype_tests;
#[cfg(test)]
#[path="script_submitter_form_no_validate_tests.rs"]
mod submitter_form_no_validate_tests;
#[cfg(test)]
#[path="script_submitter_form_target_input_tests.rs"]
mod submitter_form_target_input_tests;
#[cfg(test)]
#[path="script_submitter_form_target_button_tests.rs"]
mod submitter_form_target_button_tests;
#[cfg(test)]
#[path="script_submit_event_tests.rs"]
mod submit_event_tests;
#[cfg(test)]
#[path = "script_form_data_event_tests.rs"]
mod form_data_event_tests;
#[cfg(test)]
#[path="script_invalid_event_tests.rs"]
mod invalid_event_tests;
#[cfg(test)]
#[path="script_event_inert_paths_tests.rs"]
mod event_inert_paths_tests;
#[cfg(test)]
#[path="script_event_listener_signal_tests.rs"]
mod event_listener_signal_tests;
#[cfg(test)]
#[path="script_event_default_passive_tests.rs"]
mod event_default_passive_tests;
#[cfg(test)]
#[path="script_event_child_paths_tests.rs"]
mod event_child_paths_tests;
#[cfg(test)]
#[path="script_event_type_units_tests.rs"]
mod event_type_units_tests;
#[cfg(test)]
#[path="script_event_child_methods_tests.rs"]
mod event_child_methods_tests;
