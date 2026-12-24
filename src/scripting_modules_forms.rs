// Modules of the scripting hub: forms.

#[cfg(test)]
#[path = "script_form_clone_tests.rs"]
mod script_form_clone_tests;
#[path = "script_hidden_inputs.rs"]
mod script_hidden_inputs;
#[path = "script_control_select.rs"]
mod script_control_select;
#[path = "script_buttons.rs"]
mod script_buttons;
#[path = "script_forms.rs"]
mod script_forms;
#[path="script_form_reset.rs"]
mod script_form_reset;
#[path="script_form_validation.rs"]
mod script_form_validation;
#[path="script_form_request.rs"]
mod script_form_request;
#[path="script_control_eligibility.rs"]
mod script_control_eligibility;
#[path = "script_select_fragments.rs"]
mod script_select_fragments;
#[cfg(test)]
#[path="script_native_control_import_tests.rs"]
mod native_control_import_tests;
#[cfg(test)]
#[path="script_form_named_exact_tests.rs"]
mod form_named_exact_tests;
#[cfg(test)]
#[path="script_form_owner_id_exact_tests.rs"]
mod form_owner_id_exact_tests;
#[path="script_form_id_guards.rs"]
mod form_id_guards;
#[path="script_output_html_for.rs"]
mod script_output_html_for;
#[path="script_output_form.rs"]
mod script_output_form;
#[path="script_output_metadata.rs"]
mod script_output_metadata;
#[cfg(test)]
#[path="script_html_label_for_domstring_tests.rs"]
mod html_label_for_domstring_tests;
#[cfg(test)]
#[path="script_html_label_for_accessor_tests.rs"]
mod html_label_for_accessor_tests;
#[path="script_label_html_for.rs"]
mod script_label_html_for;
#[cfg(test)]
#[path="script_html_label_control_tests.rs"]
mod script_html_label_control_tests;
#[cfg(test)]
#[path="script_html_label_form_tests.rs"]
mod html_label_form_tests;
#[cfg(test)]
#[path="script_button_textarea_labels_tests.rs"]
mod button_textarea_labels_tests;
#[cfg(test)]
#[path="script_output_for_domstring_tests.rs"]
mod output_for_domstring_tests;
#[cfg(test)]
#[path="script_output_html_for_tests.rs"]
mod output_html_for_tests;
#[cfg(test)]
#[path="script_output_form_tests.rs"]
mod output_form_tests;
#[cfg(test)]
#[path="script_output_name_type_tests.rs"]
mod output_name_type_tests;
#[cfg(test)]
#[path="script_output_text_replacement_tests.rs"]
mod output_text_replacement_tests;
#[cfg(test)]
#[path="script_output_value_default_tests.rs"]
mod output_value_default_tests;
#[path="script_output_value.rs"]
mod script_output_value;
#[path="script_output_reset.rs"]
mod script_output_reset;
#[cfg(test)]
#[path="script_output_reset_tests.rs"]
mod output_reset_tests;
#[cfg(test)]
#[path="script_output_form_attribute_tests.rs"]
mod output_form_attribute_tests;
#[cfg(test)]
#[path="script_output_validation_tests.rs"]
mod output_validation_tests;
#[path="script_output_validation.rs"]
mod script_output_validation;
#[cfg(test)]
#[path="script_output_validity_state_tests.rs"]
mod output_validity_state_tests;
#[path="script_output_validity_state.rs"]
mod script_output_validity_state;
#[cfg(test)]
#[path="script_control_form_accessor_tests.rs"]
mod control_form_accessor_tests;
#[path="script_control_form.rs"]
mod script_control_form;
#[cfg(test)]
#[path="script_control_type_tests.rs"]
mod control_type_tests;
#[path="script_control_type.rs"]
mod script_control_type;
#[cfg(test)]
#[path="script_form_length_tests.rs"]
mod form_length_tests;
#[cfg(test)]
#[path="script_fieldset_metadata_tests.rs"]
mod fieldset_metadata_tests;
#[path="script_fieldset.rs"]
mod script_fieldset;
#[cfg(test)]
#[path="script_fieldset_name_tests.rs"]
mod fieldset_name_tests;
#[cfg(test)]
#[path="script_fieldset_disabled_tests.rs"]
mod fieldset_disabled_tests;
#[cfg(test)]
#[path="script_fieldset_validation_tests.rs"]
mod fieldset_validation_tests;
#[path="script_fieldset_validation.rs"]
mod script_fieldset_validation;
#[cfg(test)]
#[path="script_fieldset_validity_tests.rs"]
mod fieldset_validity_tests;
#[cfg(test)]
#[path="script_fieldset_form_attribute_tests.rs"]
mod fieldset_form_attribute_tests;
#[cfg(test)]
#[path="script_legend_form_tests.rs"]
mod legend_form_tests;
#[path="script_legend_form.rs"]
mod script_legend_form;
#[cfg(test)]
#[path="script_progress_numeric_tests.rs"]
mod progress_numeric_tests;
#[path="script_progress_numeric.rs"]
mod script_progress_numeric;
#[cfg(test)]
#[path="script_meter_numeric_tests.rs"]
mod meter_numeric_tests;
#[path="script_meter_numeric.rs"]
mod script_meter_numeric;
#[cfg(test)]
#[path="script_legend_align_tests.rs"]
mod legend_align_tests;
#[path="script_legend_align.rs"]
mod script_legend_align;
#[cfg(test)]
#[path="script_legend_inert_import_tests.rs"]
mod legend_inert_import_tests;
#[cfg(test)]
#[path="script_legend_native_copy_tests.rs"]
mod legend_native_copy_tests;
#[cfg(test)]
#[path="script_datalist_interface_tests.rs"]
mod datalist_interface_tests;
#[cfg(test)]
#[path="script_datalist_options_tests.rs"]
mod datalist_options_tests;
#[path="script_datalist_options.rs"]
mod script_datalist_options;
#[path="script_form_author_properties.rs"]
mod script_form_author_properties;
#[cfg(test)]
#[path="script_form_author_properties_tests.rs"]
mod form_author_properties_tests;
#[cfg(test)]
#[path="script_form_tree_tests.rs"]
mod form_tree_tests;
#[path="script_select_controlled_options.rs"]
mod script_select_controlled_options;
#[cfg(test)]
#[path="script_select_controlled_options_tests.rs"]
mod select_controlled_options_tests;
#[cfg(test)]
#[path="script_datalist_detached_copy_tests.rs"]
mod datalist_detached_copy_tests;
#[cfg(test)]
#[path="script_datalist_connection_tests.rs"]
mod datalist_connection_tests;
#[cfg(test)]
#[path="script_option_interface_tests.rs"]
mod option_interface_tests;
#[cfg(test)]
#[path="script_option_disabled_tests.rs"]
mod option_disabled_tests;
#[path="script_option_disabled.rs"]
mod script_option_disabled;
#[cfg(test)]
#[path="script_option_form_tests.rs"]
mod option_form_tests;
#[path="script_option_form.rs"]
mod script_option_form;
#[cfg(test)]
#[path="script_option_index_tests.rs"]
mod option_index_tests;
#[path="script_option_index.rs"]
mod script_option_index;
#[cfg(test)]
#[path="script_optgroup_interface_tests.rs"]
mod optgroup_interface_tests;
#[cfg(test)]
#[path="script_optgroup_disabled_tests.rs"]
mod optgroup_disabled_tests;
#[path="script_optgroup_disabled.rs"]
mod script_optgroup_disabled;
#[cfg(test)]
#[path="script_optgroup_label_tests.rs"]
mod optgroup_label_tests;
#[path="script_optgroup_label.rs"]
mod script_optgroup_label;
#[cfg(test)]
#[path="script_optgroup_detached_copy_tests.rs"]
mod optgroup_detached_copy_tests;
#[cfg(test)]
#[path="script_optgroup_connection_tests.rs"]
mod optgroup_connection_tests;
#[cfg(test)]
#[path="script_optgroup_fragment_tests.rs"]
mod optgroup_fragment_tests;
#[cfg(test)]
#[path="script_optgroup_adoption_tests.rs"]
mod optgroup_adoption_tests;
#[cfg(test)]
#[path="script_optgroup_content_tests.rs"]
mod optgroup_content_tests;
#[cfg(test)]
#[path="script_option_label_tests.rs"]
mod option_label_tests;
#[path="script_option_label.rs"]
mod script_option_label;
#[cfg(test)]
#[path="script_option_value_tests.rs"]
mod option_value_tests;
#[path="script_option_value.rs"]
mod script_option_value;
#[cfg(test)]
#[path="script_option_text_tests.rs"]
mod option_text_tests;
#[path="script_option_text.rs"]
mod script_option_text;
#[cfg(test)]
#[path="script_option_default_selected_tests.rs"]
mod option_default_selected_tests;
#[path="script_option_default_selected.rs"]
mod script_option_default_selected;
#[cfg(test)]
#[path="script_select_disabled_tests.rs"]
mod select_disabled_tests;
#[path="script_select_disabled.rs"]
mod script_select_disabled;
#[cfg(test)]
#[path="script_select_required_tests.rs"]
mod select_required_tests;
#[path="script_select_required.rs"]
mod script_select_required;
#[cfg(test)]
#[path="script_select_name_tests.rs"]
mod select_name_tests;
#[path="script_select_name.rs"]
mod script_select_name;
#[cfg(test)]
#[path="script_select_autocomplete_tests.rs"]
mod select_autocomplete_tests;
#[path="script_autofill.rs"]
mod script_autofill;
#[path="script_select_autocomplete.rs"]
mod script_select_autocomplete;
#[cfg(test)]
#[path="script_form_autocomplete_tests.rs"]
mod form_autocomplete_tests;
#[path="script_form_autocomplete.rs"]
mod script_form_autocomplete;
#[cfg(test)]
#[path="script_form_name_tests.rs"]
mod form_name_tests;
#[path="script_form_name.rs"]
mod script_form_name;
#[cfg(test)]
#[path="script_form_no_validate_tests.rs"]
mod form_no_validate_tests;
#[path="script_form_no_validate.rs"]
mod script_form_no_validate;
#[cfg(test)]
#[path="script_form_target_tests.rs"]
mod form_target_tests;
#[path="script_form_target.rs"]
mod script_form_target;
#[cfg(test)]
#[path="script_form_rel_tests.rs"]
mod form_rel_tests;
#[path="script_form_rel.rs"]
mod script_form_rel;
#[cfg(test)]
#[path="script_form_rel_list_tests.rs"]
mod form_rel_list_tests;
#[path="script_form_rel_list.rs"]
mod script_form_rel_list;
#[cfg(test)]
#[path="script_form_method_tests.rs"]
mod form_method_tests;
#[path="script_form_method.rs"]
mod script_form_method;
#[cfg(test)]
#[path="script_form_enctype_tests.rs"]
mod form_enctype_tests;
#[path="script_form_enctype.rs"]
mod script_form_enctype;
#[cfg(test)]
#[path="script_form_action_tests.rs"]
mod form_action_tests;
#[path="script_form_action.rs"]
mod script_form_action;
#[cfg(test)]
#[path="script_input_form_action_tests.rs"]
mod input_form_action_tests;
#[path="script_input_form_action.rs"]
mod script_input_form_action;
#[cfg(test)]
#[path="script_button_form_action_tests.rs"]
mod button_form_action_tests;
#[path="script_button_form_action.rs"]
mod script_button_form_action;
#[path="script_input_form_method.rs"]
mod script_input_form_method;
#[path="script_button_form_method.rs"]
mod script_button_form_method;
#[path="script_input_form_enctype.rs"]
mod script_input_form_enctype;
#[path="script_button_form_enctype.rs"]
mod script_button_form_enctype;
#[path="script_input_form_no_validate.rs"]
mod script_input_form_no_validate;
#[path="script_button_form_no_validate.rs"]
mod script_button_form_no_validate;
#[path="script_input_form_target.rs"]
mod script_input_form_target;
#[path="script_button_form_target.rs"]
mod script_button_form_target;
#[cfg(test)]
#[path="script_control_names_input_tests.rs"]
mod control_names_input_tests;
#[cfg(test)]
#[path="script_control_names_button_tests.rs"]
mod control_names_button_tests;
#[path="script_button_name.rs"]
mod script_button_name;
#[cfg(test)]
#[path="script_control_names_raw_form_tests.rs"]
mod control_names_raw_form_tests;
#[cfg(test)]
#[path="script_control_disabled_tests.rs"]
mod control_disabled_tests;
#[path="script_button_disabled.rs"]
mod script_button_disabled;
#[cfg(test)]
#[path="script_button_type_value_tests.rs"]
mod button_type_value_tests;
#[path="script_button_type.rs"]
mod script_button_type;
#[path="script_button_value.rs"]
mod script_button_value;
#[cfg(test)]
#[path="script_form_reset_tests.rs"]
mod form_reset_tests;
#[cfg(test)]
#[path="script_form_reset_output_tests.rs"]
mod form_reset_output_tests;
#[cfg(test)]
#[path="script_form_validation_tests.rs"]
mod form_validation_tests;
#[cfg(test)]
#[path="script_form_request_tests.rs"]
mod form_request_tests;
#[cfg(test)]
#[path="script_control_eligibility_tests.rs"]
mod control_eligibility_tests;
#[cfg(test)]
#[path="script_inert_control_eligibility_tests.rs"]
mod inert_control_eligibility_tests;
#[cfg(test)]
#[path="script_control_validation_tests.rs"]
mod control_validation_tests;
#[path="script_control_validation.rs"]
mod script_control_validation;
#[cfg(test)]
#[path="script_control_custom_validity_tests.rs"]
mod control_custom_validity_tests;
#[path="script_control_custom_validity.rs"]
mod script_control_custom_validity;
#[cfg(test)]
#[path="script_candidate_validity_tests.rs"]
mod candidate_validity_tests;
#[path="script_candidate_validity.rs"]
mod script_candidate_validity;
#[path = "script_form_data.rs"]
mod script_form_data;
