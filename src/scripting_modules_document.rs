// Modules of the scripting hub: document.

#[path = "script_document_fragments.rs"]
mod script_document_fragments;
#[path = "script_ranges.rs"]
mod script_ranges;
#[path = "script_pi_attributes.rs"]
mod script_pi_attributes;
#[path = "script_inert_documents.rs"]
mod script_inert_documents;
#[path = "script_document_properties.rs"]
mod script_document_properties;
#[cfg(test)]
#[path = "script_expanded_name_tests.rs"]
mod expanded_name_tests;
#[cfg(test)]
#[path = "script_dom_implementation_feature_tests.rs"]
mod dom_implementation_feature_tests;
#[cfg(test)]
#[path="script_dom_implementation_own_properties_tests.rs"]
mod dom_implementation_own_properties_tests;
#[cfg(test)]
#[path="script_domparser_own_properties_tests.rs"]
mod domparser_own_properties_tests;
#[cfg(test)]
#[path = "script_document_node_tests.rs"]
mod script_document_node_tests;
#[cfg(test)]
#[path = "script_document_own_properties_tests.rs"]
mod script_document_own_properties_tests;
#[cfg(test)]
#[path = "script_document_own_descriptor_tests.rs"]
mod script_document_own_descriptor_tests;
#[cfg(test)]
#[path = "script_document_prebound_methods_tests.rs"]
mod script_document_prebound_methods_tests;
#[cfg(test)]
#[path = "script_range_tests.rs"]
mod range_tests;
#[cfg(test)]
#[path="script_inert_selector_tests.rs"]
mod inert_selector_tests;
#[cfg(test)]
#[path="script_inert_observation_tests.rs"]
mod inert_observation_tests;
#[path="script_document_active_element.rs"]
mod document_active_element;
#[cfg(test)]
#[path="script_document_active_element_tests.rs"]
mod document_active_element_tests;
#[cfg(test)]
#[path="script_native_document_records_tests.rs"]
mod native_document_records_tests;
#[cfg(test)]
#[path="script_native_xml_document_tests.rs"]
mod native_xml_document_tests;
#[cfg(test)]
#[path="script_made_document_tests.rs"]
mod made_document_tests;
#[cfg(test)]
#[path="script_document_records_tests.rs"]
mod document_records_tests;
#[cfg(test)]
#[path="script_xml_doctype_adoption_tests.rs"]
mod xml_doctype_adoption_tests;
#[path="script_page_document_children.rs"]
mod page_document_children;
#[cfg(test)]
#[path="script_document_children_tests.rs"]
mod document_children_tests;
#[cfg(test)]
#[path="script_document_clone_tests.rs"]
mod document_clone_tests;
#[cfg(test)]
#[path="script_inert_direct_insertion_tests.rs"]
mod inert_direct_insertion_tests;
#[cfg(test)]
#[path="script_xml_factory_root_identity_tests.rs"]
mod xml_factory_root_identity_tests;
#[cfg(test)]
#[path="script_domparser_node_identity_tests.rs"]
mod domparser_node_identity_tests;
#[cfg(test)]
#[path="script_inert_attribute_factory_tests.rs"]
mod inert_attribute_factory_tests;
#[cfg(test)]
#[path="script_inert_attribute_attachment_tests.rs"]
mod inert_attribute_attachment_tests;
#[cfg(test)]
#[path="script_inert_foreign_attribute_tests.rs"]
mod inert_foreign_attribute_tests;
#[cfg(test)]
#[path="script_inert_document_import_tests.rs"]
mod inert_document_import_tests;
#[cfg(test)]
#[path="script_generic_document_tests.rs"]
mod generic_document_tests;
#[cfg(test)]
#[path="script_loaded_document_clone_tests.rs"]
mod loaded_document_clone_tests;
#[cfg(test)]
#[path="script_deep_tree_tests.rs"]
mod deep_tree_tests;
#[cfg(test)]
#[path="script_pi_domstring_validation_tests.rs"]
mod pi_domstring_validation_tests;
#[cfg(test)]
#[path="script_inert_position_tests.rs"]
mod inert_position_tests;
#[cfg(test)]
#[path="script_inert_attribute_units_tests.rs"]
mod inert_attribute_units_tests;
#[cfg(test)]
#[path="script_document_name_method_tests.rs"]
mod document_name_method_tests;
#[cfg(test)]
#[path="script_inert_html_class_list_tests.rs"]
mod inert_html_class_list_tests;
#[cfg(test)]
#[path="script_inert_element_properties_tests.rs"]
mod inert_element_properties_tests;
#[cfg(test)]
#[path="script_inert_foreign_class_list_tests.rs"]
mod inert_foreign_class_list_tests;
#[cfg(test)]
#[path="script_inert_reflection_namespace_tests.rs"]
mod inert_reflection_namespace_tests;
#[cfg(test)]
#[path="script_range_clone_contents_tests.rs"]
mod range_clone_contents_tests;
#[cfg(test)]
#[path="script_range_comparison_tests.rs"]
mod range_comparison_tests;
#[cfg(test)]
#[path="script_static_range_tests.rs"]
mod static_range_tests;
#[cfg(test)]
#[path="script_static_range_inert_tests.rs"]
mod static_range_inert_tests;
#[cfg(test)]
#[path="script_inert_traversal_factory_tests.rs"]
mod inert_traversal_factory_tests;
#[cfg(test)]
#[path="script_static_range_child_tests.rs"]
mod static_range_child_tests;
#[cfg(test)]
#[path="script_range_delete_tests.rs"]
mod range_delete_tests;
#[cfg(test)]
#[path="script_range_extract_tests.rs"]
mod range_extract_tests;
#[cfg(test)]
#[path="script_range_insert_tests.rs"]
mod range_insert_tests;
#[cfg(test)]
#[path="script_range_surround_tests.rs"]
mod range_surround_tests;
#[cfg(test)]
#[path="script_range_attr_tests.rs"]
mod range_attr_tests;
#[cfg(test)]
#[path="script_range_child_tests.rs"]
mod range_child_tests;
#[cfg(test)]
#[path="script_range_inert_tests.rs"]
mod range_inert_tests;
#[cfg(test)]
#[path="script_range_native_cloning_tests.rs"]
mod range_native_cloning_tests;
#[cfg(test)]
#[path="script_range_inert_deletion_tests.rs"]
mod range_inert_deletion_tests;
#[cfg(test)]
#[path="script_range_inert_extraction_tests.rs"]
mod range_inert_extraction_tests;
#[cfg(test)]
#[path="script_range_inert_wrapping_tests.rs"]
mod range_inert_wrapping_tests;
#[cfg(test)]
#[path="script_range_clone_realm_tests.rs"]
mod range_clone_realm_tests;
#[cfg(test)]
#[path="script_pi_pseudo_attributes_tests.rs"]
mod pi_pseudo_attributes_tests;
