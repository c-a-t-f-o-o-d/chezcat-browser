// Modules of the scripting hub: html elements.

#[path = "script_named_map.rs"]
mod script_named_map;
#[path = "script_anchor_url.rs"]
mod script_anchor_url;
#[path = "script_meta_element.rs"]
mod script_meta_element;
#[path = "script_base_element.rs"]
mod script_base_element;
#[path="script_title_element.rs"]
mod script_title_element;
#[path = "script_identity_map.rs"]
mod identity_map;
#[cfg(test)]
#[path="script_named_map_setter_tests.rs"]
mod named_map_setter_tests;
#[cfg(test)]
#[path="script_named_map_remover_tests.rs"]
mod named_map_remover_tests;
#[cfg(test)]
#[path = "script_assigned_slot_tests.rs"]
mod script_assigned_slot_tests;
#[cfg(test)]
#[path = "script_assigned_slot_realm_tests.rs"]
mod script_assigned_slot_realm_tests;
#[cfg(test)]
#[path = "script_dom_object_string_tests.rs"]
mod script_dom_object_string_tests;
#[cfg(test)]
#[path = "script_dom_object_string_protocol_tests.rs"]
mod script_dom_object_string_protocol_tests;
#[cfg(test)]
#[path = "script_container_object_string_tests.rs"]
mod script_container_object_string_tests;
#[cfg(test)]
#[path = "script_container_object_realm_tests.rs"]
mod script_container_object_realm_tests;
#[cfg(test)]
#[path="script_named_map_reflection_tests.rs"]
mod script_named_map_reflection_tests;
#[cfg(test)]
#[path="script_nested_template_tests.rs"]
mod nested_template_tests;
#[path="script_html_reflections.rs"]
mod html_reflections;
#[cfg(test)]
#[path="script_character_data_properties_tests.rs"]
mod character_data_properties_tests;
#[cfg(test)]
#[path="script_template_document_owner_tests.rs"]
mod template_document_owner_tests;
#[cfg(test)]
#[path="script_inert_template_import_tests.rs"]
mod inert_template_import_tests;
#[cfg(test)]
#[path="script_document_template_clone_tests.rs"]
mod document_template_clone_tests;
#[cfg(test)]
#[path="script_template_document_children_tests.rs"]
mod template_document_children_tests;
#[cfg(test)]
#[path="script_template_host_children_tests.rs"]
mod template_host_children_tests;
#[cfg(test)]
#[path="script_html_title_domstring_tests.rs"]
mod html_title_domstring_tests;
#[cfg(test)]
#[path="script_time_datetime_tests.rs"]
mod time_datetime_tests;
#[path="script_time_datetime.rs"]
mod script_time_datetime;
#[cfg(test)]
#[path="script_data_value_tests.rs"]
mod data_value_tests;
#[path="script_data_value.rs"]
mod script_data_value;
#[cfg(test)]
#[path="script_heading_interface_tests.rs"]
mod heading_interface_tests;
#[cfg(test)]
#[path="script_heading_align_tests.rs"]
mod heading_align_tests;
#[path="script_heading_align.rs"]
mod script_heading_align;
#[cfg(test)]
#[path="script_div_align_tests.rs"]
mod div_align_tests;
#[path="script_div_align.rs"]
mod script_div_align;
#[cfg(test)]
#[path="script_paragraph_align_tests.rs"]
mod paragraph_align_tests;
#[path="script_paragraph_align.rs"]
mod script_paragraph_align;
#[cfg(test)]
#[path="script_ul_type_tests.rs"]
mod ul_type_tests;
#[path="script_ul_type.rs"]
mod script_ul_type;
#[cfg(test)]
#[path="script_ul_compact_tests.rs"]
mod ul_compact_tests;
#[path="script_ul_compact.rs"]
mod script_ul_compact;
#[cfg(test)]
#[path="script_dl_compact_tests.rs"]
mod dl_compact_tests;
#[path="script_dl_compact.rs"]
mod script_dl_compact;
#[cfg(test)]
#[path="script_li_type_tests.rs"]
mod li_type_tests;
#[path="script_li_type.rs"]
mod script_li_type;
#[cfg(test)]
#[path="script_li_value_tests.rs"]
mod li_value_tests;
#[path="script_li_value.rs"]
mod script_li_value;
#[cfg(test)]
#[path="script_ol_type_tests.rs"]
mod ol_type_tests;
#[path="script_ol_type.rs"]
mod script_ol_type;
#[cfg(test)]
#[path="script_details_open_tests.rs"]
mod details_open_tests;
#[cfg(test)]
#[path="script_ol_reversed_tests.rs"]
mod ol_reversed_tests;
#[path="script_ol_reversed.rs"]
mod script_ol_reversed;
#[path = "script_details_open.rs"]
mod script_details_open;
#[path = "script_details_name.rs"]
mod script_details_name;
#[path = "script_details_group.rs"]
mod script_details_group;
#[path = "script_details_insert.rs"]
mod script_details_insert;
#[path = "script_details_toggle.rs"]
mod script_details_toggle;
#[path = "script_style_events.rs"]
mod script_style_events;
#[cfg(test)]
#[path="script_ol_start_tests.rs"]
mod ol_start_tests;
#[path="script_ol_start.rs"]
mod script_ol_start;
#[cfg(test)]
#[path="script_ol_compact_tests.rs"]
mod ol_compact_tests;
#[path="script_ol_compact.rs"]
mod script_ol_compact;
#[cfg(test)]
#[path="script_pre_width_tests.rs"]
mod pre_width_tests;
#[path="script_pre_width.rs"]
mod script_pre_width;
#[cfg(test)]
#[path="script_hr_align_tests.rs"]
mod hr_align_tests;
#[path="script_hr_align.rs"]
mod script_hr_align;
#[cfg(test)]
#[path="script_hr_color_tests.rs"]
mod hr_color_tests;
#[path="script_hr_color.rs"]
mod script_hr_color;
#[cfg(test)]
#[path="script_hr_no_shade_tests.rs"]
mod hr_no_shade_tests;
#[path="script_hr_no_shade.rs"]
mod script_hr_no_shade;
#[cfg(test)]
#[path="script_hr_size_tests.rs"]
mod hr_size_tests;
#[path="script_hr_size.rs"]
mod script_hr_size;
#[cfg(test)]
#[path="script_hr_width_tests.rs"]
mod hr_width_tests;
#[path="script_hr_width.rs"]
mod script_hr_width;
#[cfg(test)]
#[path="script_br_clear_tests.rs"]
mod br_clear_tests;
#[path="script_br_clear.rs"]
mod script_br_clear;
#[cfg(test)]
#[path="script_menu_compact_tests.rs"]
mod menu_compact_tests;
#[path="script_menu_compact.rs"]
mod script_menu_compact;
#[cfg(test)]
#[path="script_dir_compact_tests.rs"]
mod dir_compact_tests;
#[path="script_dir_compact.rs"]
mod script_dir_compact;
#[cfg(test)]
#[path="script_font_color_tests.rs"]
mod font_color_tests;
#[path="script_font_color.rs"]
mod script_font_color;
#[cfg(test)]
#[path="script_font_size_tests.rs"]
mod font_size_tests;
#[path="script_font_size.rs"]
mod script_font_size;
#[cfg(test)]
#[path="script_pre_alias_tests.rs"]
mod pre_alias_tests;
#[cfg(test)]
#[path="script_mod_datetime_tests.rs"]
mod mod_datetime_tests;
#[path="script_mod_datetime.rs"]
mod script_mod_datetime;
#[cfg(test)]
#[path="script_map_name_tests.rs"]
mod map_name_tests;
#[path="script_map_name.rs"]
mod script_map_name;
#[cfg(test)]
#[path="script_map_areas_tests.rs"]
mod map_areas_tests;
#[path="script_map_areas.rs"]
mod script_map_areas;
#[cfg(test)]
#[path="script_area_alt_tests.rs"]
mod area_alt_tests;
#[path="script_area_alt.rs"]
mod script_area_alt;
#[cfg(test)]
#[path="script_area_coords_tests.rs"]
mod area_coords_tests;
#[path="script_area_coords.rs"]
mod script_area_coords;
#[cfg(test)]
#[path="script_area_shape_tests.rs"]
mod area_shape_tests;
#[path="script_area_shape.rs"]
mod script_area_shape;
#[cfg(test)]
#[path="script_area_download_tests.rs"]
mod area_download_tests;
#[path="script_area_download.rs"]
mod script_area_download;
#[cfg(test)]
#[path="script_area_rel_tests.rs"]
mod area_rel_tests;
#[path="script_area_rel.rs"]
mod script_area_rel;
#[cfg(test)]
#[path="script_area_ping_tests.rs"]
mod area_ping_tests;
#[path="script_area_ping.rs"]
mod script_area_ping;
#[cfg(test)]
#[path="script_area_rel_list_tests.rs"]
mod area_rel_list_tests;
#[path="script_area_rel_list.rs"]
mod script_area_rel_list;
#[cfg(test)]
#[path="script_area_target_tests.rs"]
mod area_target_tests;
#[path="script_area_target.rs"]
mod script_area_target;
#[cfg(test)]
#[path="script_area_hreflang_tests.rs"]
mod area_hreflang_tests;
#[path="script_area_hreflang.rs"]
mod script_area_hreflang;
#[cfg(test)]
#[path="script_area_type_tests.rs"]
mod area_type_tests;
#[path="script_area_type.rs"]
mod script_area_type;
#[cfg(test)]
#[path="script_area_referrer_policy_tests.rs"]
mod area_referrer_policy_tests;
#[path="script_area_referrer_policy.rs"]
mod script_area_referrer_policy;
#[cfg(test)]
#[path="script_area_href_tests.rs"]
mod area_href_tests;
#[path="script_area_href.rs"]
mod script_area_href;
#[cfg(test)]
#[path="script_area_url_tests.rs"]
mod area_url_tests;
#[path="script_area_url.rs"]
mod script_area_url;
#[cfg(test)]
#[path="script_hyperlink_stringifier_tests.rs"]
mod hyperlink_stringifier_tests;
#[path="script_hyperlink_stringifier.rs"]
mod script_hyperlink_stringifier;
#[cfg(test)]
#[path="script_area_no_href_tests.rs"]
mod area_no_href_tests;
#[path="script_area_no_href.rs"]
mod script_area_no_href;
#[cfg(test)]
#[path="script_area_detached_copy_tests.rs"]
mod area_detached_copy_tests;
#[cfg(test)]
#[path="script_area_connection_tests.rs"]
mod area_connection_tests;
#[cfg(test)]
#[path="script_param_name_tests.rs"]
mod param_name_tests;
#[path="script_param_name.rs"]
mod script_param_name;
#[cfg(test)]
#[path="script_param_metadata_tests.rs"]
mod param_metadata_tests;
#[path="script_param_metadata.rs"]
mod script_param_metadata;
#[cfg(test)]
#[path="script_param_detached_copy_tests.rs"]
mod param_detached_copy_tests;
#[cfg(test)]
#[path="script_param_connection_tests.rs"]
mod param_connection_tests;
#[path="script_link_rel_list.rs"]
mod script_link_rel_list;
#[cfg(test)]
#[path="script_script_data_block_tree_tests.rs"]
mod script_data_block_tree_tests;
