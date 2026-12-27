// Modules of the scripting hub: styles.

#[path = "script_computed_style.rs"]
mod script_computed_style;
#[path = "script_inline_style.rs"]
mod script_inline_style;
#[path = "script_stylesheets.rs"]
mod script_stylesheets;
#[path = "script_charset.rs"]
mod script_charset;
#[cfg(test)]
#[path = "script_computed_style_tests.rs"]
mod script_computed_style_tests;
#[cfg(test)]
#[path = "script_computed_style_protocol_tests.rs"]
mod script_computed_style_protocol_tests;
#[cfg(test)]
#[path = "script_computed_overflow_tests.rs"]
mod script_computed_overflow_tests;
#[cfg(test)]
#[path = "script_computed_position_tests.rs"]
mod script_computed_position_tests;
#[cfg(test)]
#[path = "script_computed_opacity_tests.rs"]
mod script_computed_opacity_tests;
#[cfg(test)]
#[path = "script_background_style_tests.rs"]
mod background_style_tests;
#[cfg(test)]
#[path="script_style_slot_notification_tests.rs"]
mod style_slot_notification_tests;
#[cfg(test)]
#[path="script_computed_presentation_tests.rs"]
mod computed_presentation_tests;
#[cfg(test)]
#[path="script_css_text_tests.rs"]
mod css_text_tests;
#[path="script_css_supports.rs"]
mod css_supports;
#[path="script_style_values.rs"]
mod style_values;
#[path="script_css_text.rs"]
mod css_text;
#[cfg(test)]
#[path="script_css_id_exact_tests.rs"]
mod css_id_exact_tests;
#[cfg(test)]
#[path="script_font_face_tests.rs"]
mod font_face_tests;
#[path="script_font_face.rs"]
mod script_font_face;
#[cfg(test)]
#[path="script_form_accept_charset_tests.rs"]
mod form_accept_charset_tests;
#[path="script_form_accept_charset.rs"]
mod script_form_accept_charset;
#[cfg(test)]
#[path = "script_css_raw_custom_tests.rs"]
mod css_raw_custom_tests;
#[cfg(test)]
#[path = "script_css_raw_value_comments_tests.rs"]
mod css_raw_value_comments_tests;
#[cfg(test)]
#[path = "script_css_raw_name_case_tests.rs"]
mod css_raw_name_case_tests;
#[cfg(test)]
#[path = "script_css_raw_name_trivia_tests.rs"]
mod css_raw_name_trivia_tests;
#[cfg(test)]
#[path = "script_css_raw_priority_tests.rs"]
mod css_raw_priority_tests;
