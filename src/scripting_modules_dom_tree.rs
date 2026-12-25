// Modules of the scripting hub: dom tree.

#[cfg(test)]
#[path="script_native_dom_string_tests.rs"]
mod native_dom_string_tests;
#[path = "script_foreign_element.rs"]
mod script_foreign_element;
#[path = "script_dom_compat.rs"]
mod dom_compat;
#[cfg(test)]
#[path = "script_parent_children_tests.rs"]
mod parent_children_tests;
#[path = "script_parent_children.rs"]
mod parent_children;
#[path = "script_collections.rs"]
mod dom_collections;
#[path = "script_tree_order.rs"]
mod tree_order;
#[path = "script_node_sets.rs"]
mod node_sets;
#[path = "script_node_state.rs"]
mod node_state;
#[path = "script_dom_tree.rs"]
mod dom_tree;
#[path = "script_position.rs"]
mod script_position;
#[path = "script_node_root.rs"]
mod script_node_root;
#[path = "script_clone_node.rs"]
mod script_clone_node;
#[cfg(test)]
#[path = "script_clone_node_tests.rs"]
mod script_clone_node_tests;
#[path = "script_node_contains.rs"]
mod script_node_contains;
#[cfg(test)]
#[path = "script_node_contains_tests.rs"]
mod node_contains_tests;
#[cfg(test)]
#[path = "script_inline_easing_tests.rs"]
mod script_inline_easing_tests;
#[path = "script_attr.rs"]
mod script_attr;
#[path = "script_normalize.rs"]
mod script_normalize;
#[cfg(test)]
#[path = "script_node_sets_tests.rs"]
mod script_node_sets_tests;
#[cfg(test)]
#[path = "script_tree_order_tests.rs"]
mod script_tree_order_tests;
#[cfg(test)]
#[path = "script_node_state_tests.rs"]
mod script_node_state_tests;
#[cfg(test)]
#[path = "script_node_handle_tests.rs"]
mod script_node_handle_tests;
#[path = "script_resources.rs"]
mod script_resources;
#[path = "script_mutation_child_list.rs"]
mod script_mutation_child_list;
#[cfg(test)]
#[path = "script_created_radio_tests.rs"]
mod script_created_radio_tests;
#[path = "script_offset_parent.rs"]
mod script_offset_parent;
#[path = "script_scroll_offsets.rs"]
mod script_scroll_offsets;
#[cfg(test)]
#[path = "script_translate_tests.rs"]
mod translate_tests;
#[cfg(test)]
#[path = "script_compat_tests.rs"]
mod compatibility_tests;
#[cfg(test)]
#[path = "script_child_nodes_tests.rs"]
mod script_child_nodes_tests;
#[cfg(test)]
#[path = "script_text_construction_tests.rs"]
mod script_text_construction_tests;
#[cfg(test)]
#[path = "script_offset_parent_tests.rs"]
mod script_offset_parent_tests;
#[cfg(test)]
#[path = "script_offset_coordinate_tests.rs"]
mod script_offset_coordinate_tests;
#[cfg(test)]
#[path = "script_scroll_offset_tests.rs"]
mod script_scroll_offset_tests;
#[cfg(test)]
#[path = "script_node_list_iteration_tests.rs"]
mod script_node_list_iteration_tests;
#[cfg(test)]
#[path = "script_node_list_iteration_protocol_tests.rs"]
mod script_node_list_iteration_protocol_tests;
#[cfg(test)]
#[path = "script_comment_tests.rs"]
mod script_comment_tests;
#[cfg(test)]
#[path="script_transient_observation_tests.rs"]
mod transient_observation_tests;
#[cfg(test)]
#[path="script_placeholder_tests.rs"]
mod placeholder_tests;
#[path="script_placeholder.rs"]
mod placeholder;
#[cfg(test)]
#[path="script_visibility_hit_tests.rs"]
mod visibility_hit_tests;
#[cfg(test)]
#[path="script_stacking_tests.rs"]
mod stacking_tests;
#[cfg(test)]
#[path="script_replace_self_tests.rs"]
mod replacement_self_tests;
#[cfg(test)]
#[path="script_console_diagnostics_tests.rs"]
mod console_diagnostics_tests;
#[cfg(test)]
#[path="script_fragment_author_prototype_tests.rs"]
mod fragment_author_prototype_tests;
#[cfg(test)]
#[path="script_native_wrapper_prototype_tests.rs"]
mod native_wrapper_prototype_tests;
#[cfg(test)]
#[path="script_node_base_uri_tests.rs"]
mod node_base_uri_tests;
#[path="script_node_base_uri.rs"]
mod node_base_uri;
#[cfg(test)]
#[path="script_native_expanded_names_tests.rs"]
mod native_expanded_names_tests;
#[cfg(test)]
#[path="script_native_cdata_tests.rs"]
mod native_cdata_tests;
#[cfg(test)]
#[path="script_node_adoption_tests.rs"]
mod node_adoption_tests;
#[cfg(test)]
#[path="script_node_namespace_lookup_tests.rs"]
mod node_namespace_lookup_tests;
#[cfg(test)]
#[path="script_character_substring_tests.rs"]
mod character_substring_tests;
#[cfg(test)]
#[path="script_character_splice_tests.rs"]
mod character_splice_tests;
#[cfg(test)]
#[path="script_text_whole_tests.rs"]
mod text_whole_tests;
#[cfg(test)]
#[path="script_text_split_tests.rs"]
mod text_split_tests;
#[cfg(test)]
#[path="script_shared_normalize_tests.rs"]
mod shared_normalize_tests;
#[cfg(test)]
#[path="script_node_equality_tests.rs"]
mod node_equality_tests;
#[cfg(test)]
#[path="script_identifier_lookup_tests.rs"]
mod identifier_lookup_tests;
#[cfg(test)]
#[path="script_node_list_for_each_tests.rs"]
mod node_list_for_each_tests;
#[cfg(test)]
#[path="script_node_list_item_tests.rs"]
mod node_list_item_tests;
#[cfg(test)]
#[path="script_collection_reflect_definition_tests.rs"]
mod collection_reflect_definition_tests;
#[cfg(test)]
#[path="script_native_ordinary_reflect_definition_tests.rs"]
mod native_ordinary_reflect_definition_tests;
#[cfg(test)]
#[path="script_native_ordinary_reflect_get_tests.rs"]
mod native_ordinary_reflect_get_tests;
#[cfg(test)]
#[path="script_native_ordinary_reflect_set_tests.rs"]
mod native_ordinary_reflect_set_tests;
#[cfg(test)]
#[path="script_live_name_domstring_tests.rs"]
mod live_name_domstring_tests;
#[cfg(test)]
#[path="script_owned_name_list_tests.rs"]
mod owned_name_list_tests;
#[cfg(test)]
#[path="script_remaining_builtin_labels_tests.rs"]
mod remaining_builtin_labels_tests;
#[path="script_text_replacement.rs"]
mod script_text_replacement;
#[cfg(test)]
#[path="script_descendant_text_tests.rs"]
mod descendant_text_tests;
#[cfg(test)]
#[path="script_gauge_lifecycle_tests.rs"]
mod gauge_lifecycle_tests;
#[cfg(test)]
#[path="script_quote_interface_tests.rs"]
mod quote_interface_tests;
#[cfg(test)]
#[path="script_span_interface_tests.rs"]
mod span_interface_tests;
#[cfg(test)]
#[path="script_unknown_interface_tests.rs"]
mod unknown_interface_tests;
#[cfg(test)]
#[path="script_unknown_fallback_tests.rs"]
mod unknown_fallback_tests;
#[cfg(test)]
#[path="script_text_length_validation_tests.rs"]
mod text_length_validation_tests;
#[cfg(test)]
#[path="script_pattern_validation_tests.rs"]
mod pattern_validation_tests;
#[cfg(test)]
#[path="script_text_type_transition_tests.rs"]
mod text_type_transition_tests;
#[cfg(test)]
#[path="script_text_family_admission_tests.rs"]
mod text_family_admission_tests;
#[cfg(test)]
#[path="script_tree_walker_filter_tests.rs"]
mod tree_walker_filter_tests;
#[cfg(test)]
#[path="script_node_iterator_state_tests.rs"]
mod node_iterator_state_tests;
#[cfg(test)]
#[path="script_node_iterator_live_tests.rs"]
mod node_iterator_live_tests;
#[cfg(test)]
#[path="script_child_traversal_tests.rs"]
mod child_traversal_tests;
#[cfg(test)]
#[path="script_parent_node_variadic_tests.rs"]
mod parent_node_variadic_tests;
#[cfg(test)]
#[path="script_child_node_variadic_tests.rs"]
mod child_node_variadic_tests;
#[cfg(test)]
#[path="script_state_preserving_move_tests.rs"]
mod state_preserving_move_tests;
#[cfg(test)]
#[path="script_import_node_binding_order_tests.rs"]
mod import_node_binding_order_tests;
#[cfg(test)]
#[path="script_grid_track_tests.rs"]
mod grid_track_tests;
#[cfg(test)]
#[path = "script_custom_embedded_priority_tests.rs"]
mod custom_embedded_priority_tests;
#[cfg(test)]
#[path = "script_tree_fact_tests.rs"]
mod tree_fact_tests;
