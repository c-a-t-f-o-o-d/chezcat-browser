// Modules of the scripting hub: window.

#[cfg(test)]
#[path = "script_site_startup_tests.rs"]
mod site_startup_tests;
#[cfg(test)]
#[path = "script_location_ancestor_tests.rs"]
mod location_ancestor_tests;
#[path = "script_promises.rs"]
mod script_promises;
#[path = "script_timezone.rs"]
pub(crate) mod script_timezone;
#[path="script_iframe_sandbox.rs"]
mod script_iframe_sandbox;
#[cfg(test)]
#[path = "script_sibling_order_storage_tests.rs"]
mod script_sibling_order_storage_tests;
#[cfg(test)]
#[path = "script_character_storage_tests.rs"]
mod script_character_storage_tests;
#[cfg(test)]
#[path = "script_main_child_storage_tests.rs"]
mod script_main_child_storage_tests;
#[path = "script_session_broadcast.rs"]
pub(crate) mod session_broadcast;
#[path = "script_navigation.rs"]
mod page_navigation;
#[path = "script_blank_frames.rs"]
mod script_blank_frames;
#[path = "script_history.rs"]
mod script_history;
#[path = "script_performance.rs"]
mod script_performance;
#[path = "script_retained_storage.rs"]
mod retained_storage;
#[path = "script_timer_queue.rs"]
mod timer_queue;
#[cfg(test)]
#[path = "script_timer_global_tests.rs"]
mod timer_global_tests;
#[cfg(test)]
#[path="script_element_attribute_storage_tests.rs"]
mod element_attribute_storage_tests;
