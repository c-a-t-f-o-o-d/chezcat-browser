// Modules of the scripting hub: element.

#[path = "script_queries.rs"]
mod queries;
#[path = "script_element_attribute_list.rs"]
mod script_element_attribute_list;
#[path = "script_content_editable.rs"]
mod script_content_editable;
#[path = "script_attribute_names.rs"]
mod script_attribute_names;
#[path = "script_class_list.rs"]
mod script_class_list;
#[cfg(test)]
#[path = "script_id_index_tests.rs"]
mod script_id_index_tests;
#[path = "script_element_properties.rs"]
mod script_element_properties;
#[path = "script_element_siblings.rs"]
mod script_element_siblings;
#[path = "script_slottable.rs"]
mod script_slottable;
#[path = "script_element_selectors.rs"]
mod script_element_selectors;
#[path = "script_inner_html.rs"]
mod script_inner_html;
#[cfg(test)]
#[path="script_element_toggle_attribute_tests.rs"]
mod element_toggle_attribute_tests;
#[cfg(test)]
#[path = "script_inner_text_tests.rs"]
mod script_inner_text_tests;
#[cfg(test)]
#[path = "script_selector_negation_tests.rs"]
mod script_selector_negation_tests;
#[cfg(test)]
#[path = "script_selector_negation_protocol_tests.rs"]
mod script_selector_negation_protocol_tests;
#[cfg(test)]
#[path = "script_element_sibling_tests.rs"]
mod script_element_sibling_tests;
#[cfg(test)]
#[path = "script_element_sibling_protocol_tests.rs"]
mod script_element_sibling_protocol_tests;
#[cfg(test)]
#[path = "script_sibling_kinds_tests.rs"]
mod sibling_kinds_tests;
#[cfg(test)]
#[path = "script_computed_geometry_tests.rs"]
mod computed_geometry_tests;
#[cfg(test)]
#[path = "script_element_sibling_security_tests.rs"]
mod script_element_sibling_security_tests;
#[cfg(test)]
#[path = "script_element_selector_prototype_tests.rs"]
mod script_element_selector_prototype_tests;
#[cfg(test)]
#[path = "script_element_selector_protocol_tests.rs"]
mod script_element_selector_protocol_tests;
#[cfg(test)]
#[path = "script_element_selector_security_tests.rs"]
mod script_element_selector_security_tests;
#[cfg(test)]
#[path="script_attribute_payload_tests.rs"]
mod attribute_payload_tests;
#[cfg(test)]
#[path="script_content_observation_tests.rs"]
mod content_observation_tests;
#[path="script_content_observation.rs"]
mod content_observation;
#[cfg(test)]
#[path="script_attribute_notification_tests.rs"]
mod attribute_notification_tests;
#[path="script_attribute_notifications.rs"]
mod attribute_notifications;
#[cfg(test)]
#[path="script_structural_selector_tests.rs"]
mod structural_selector_tests;
#[cfg(test)]
#[path="script_html_reflector_tests.rs"]
mod html_reflector_tests;
#[cfg(test)]
#[path="script_tab_index_reflection_tests.rs"]
mod tab_index_reflection_tests;
#[path="script_aria_reflections.rs"]
mod aria_reflections;
#[cfg(test)]
#[path="script_aria_reflection_tests.rs"]
mod aria_reflection_tests;
#[cfg(test)]
#[path="script_custom_host_content_tests.rs"]
mod custom_host_content_tests;
#[cfg(test)]
#[path="script_attribute_namespace_tests.rs"]
mod attribute_namespace_tests;
#[cfg(test)]
#[path="script_attribute_name_tests.rs"]
mod attribute_name_tests;
#[cfg(test)]
#[path="script_attribute_clone_tests.rs"]
mod attribute_clone_tests;
#[cfg(test)]
#[path="script_element_name_units_tests.rs"]
mod element_name_units_tests;
#[cfg(test)]
#[path="script_attribute_filter_units_tests.rs"]
mod attribute_filter_units_tests;
#[cfg(test)]
#[path="script_foreign_content_tests.rs"]
mod foreign_content_tests;
#[cfg(test)]
#[path="script_html_tokenizer_tests.rs"]
mod html_tokenizer_tests;
#[cfg(test)]
#[path = "script_token_list_exact_reads_tests.rs"]
mod token_list_exact_reads_tests;
#[path = "script_token_list_reads.rs"]
mod token_list_reads;
#[cfg(test)]
#[path = "script_token_list_interface_tests.rs"]
mod token_list_interface_tests;
#[cfg(test)]
#[path="script_html_class_domstring_tests.rs"]
mod html_class_domstring_tests;
#[cfg(test)]
#[path="script_token_list_exact_mutation_tests.rs"]
mod token_list_exact_mutation_tests;
#[path="script_token_list_mutation.rs"]
mod token_list_mutation;
#[cfg(test)]
#[path="script_token_list_toggle_tests.rs"]
mod token_list_toggle_tests;
#[cfg(test)]
#[path="script_token_list_replace_tests.rs"]
mod token_list_replace_tests;
#[cfg(test)]
#[path="script_token_list_for_each_tests.rs"]
mod token_list_for_each_tests;
#[cfg(test)]
#[path="script_html_language_domstring_tests.rs"]
mod html_language_domstring_tests;
#[cfg(test)]
#[path="script_collection_named_exact_tests.rs"]
mod collection_named_exact_tests;
#[cfg(test)]
#[path="script_element_id_accessor_tests.rs"]
mod element_id_accessor_tests;
#[path="script_element_id.rs"]
mod script_element_id;
#[cfg(test)]
#[path="script_html_id_domstring_tests.rs"]
mod html_id_domstring_tests;
#[cfg(test)]
#[path="script_html_id_materialization_tests.rs"]
mod html_id_materialization_tests;
#[cfg(test)]
#[path="script_html_metadata_materialization_tests.rs"]
mod html_metadata_materialization_tests;
#[cfg(test)]
#[path="script_element_class_name_accessor_tests.rs"]
mod element_class_name_accessor_tests;
#[path="script_element_class_name.rs"]
mod script_element_class_name;
#[path="script_element_class_list.rs"]
mod script_element_class_list;
#[cfg(test)]
#[path="script_element_class_list_accessor_tests.rs"]
mod element_class_list_accessor_tests;
#[cfg(test)]
#[path="script_aria_domstring_reflection_tests.rs"]
mod aria_domstring_reflection_tests;
#[cfg(test)]
#[path="script_html_aria_domstring_tests.rs"]
mod html_aria_domstring_tests;
#[path="script_text_content.rs"]
mod script_text_content;
#[cfg(test)]
#[path="script_historical_html_tests.rs"]
mod historical_html_tests;
#[cfg(test)]
#[path="script_semantic_html_tests.rs"]
mod semantic_html_tests;
#[path="script_html_aware_text.rs"]
mod script_html_aware_text;
#[cfg(test)]
#[path="script_dataset_native_writes_tests.rs"]
mod dataset_native_writes_tests;
#[cfg(test)]
#[path="script_dataset_native_interface_tests.rs"]
mod dataset_native_interface_tests;
#[cfg(test)]
#[path="script_dataset_native_accessors_tests.rs"]
mod dataset_native_accessors_tests;
#[cfg(test)]
#[path="script_dataset_raw_named_read_tests.rs"]
mod dataset_raw_named_read_tests;
#[cfg(test)]
#[path="script_dataset_raw_inspection_tests.rs"]
mod dataset_raw_inspection_tests;
#[cfg(test)]
#[path="script_dataset_raw_deletion_tests.rs"]
mod dataset_raw_deletion_tests;
#[cfg(test)]
#[path="script_attribute_namespace_presence_tests.rs"]
mod attribute_namespace_presence_tests;
#[cfg(test)]
#[path="script_attribute_list_presence_tests.rs"]
mod attribute_list_presence_tests;
#[cfg(test)]
#[path="script_dataset_raw_assignment_tests.rs"]
mod dataset_raw_assignment_tests;
#[cfg(test)]
#[path="script_dataset_native_definitions_tests.rs"]
mod dataset_native_definitions_tests;
#[cfg(test)]
#[path="script_dataset_own_key_snapshot_tests.rs"]
mod dataset_own_key_snapshot_tests;
#[cfg(test)]
#[path="script_dataset_inherited_keys_tests.rs"]
mod dataset_inherited_keys_tests;
#[cfg(test)]
#[path="script_dataset_bulk_definitions_tests.rs"]
mod dataset_bulk_definitions_tests;
#[cfg(test)]
#[path="script_dataset_reflect_set_tests.rs"]
mod dataset_reflect_set_tests;
#[cfg(test)]
#[path="script_dataset_integrity_tests.rs"]
mod dataset_integrity_tests;
#[cfg(test)]
#[path="script_dataset_symbol_properties_tests.rs"]
mod dataset_symbol_properties_tests;
#[cfg(test)]
#[path="script_dataset_reflect_get_tests.rs"]
mod dataset_reflect_get_tests;
#[cfg(test)]
#[path="script_noscript_text_content_tests.rs"]
mod noscript_text_content_tests;
#[cfg(test)]
#[path="script_relational_selector_tests.rs"]
mod relational_selector_tests;
#[cfg(test)]
#[path="script_html_tree_tests.rs"]
mod html_tree_tests;
#[path = "script_rendered_text.rs"]
mod rendered_text;
#[cfg(test)]
#[path = "script_rendered_text_tests.rs"]
mod rendered_text_tests;
