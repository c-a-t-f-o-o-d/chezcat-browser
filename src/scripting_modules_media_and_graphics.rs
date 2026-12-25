// Modules of the scripting hub: media and graphics.

#[path = "script_canvas.rs"]
mod script_canvas;
#[path = "script_canvas_context.rs"]
mod script_canvas_context;
#[path = "script_media_query_list.rs"]
mod script_media_query_list;
#[path = "script_images.rs"]
mod script_images;
#[path = "script_media.rs"]
mod script_media;
#[path = "script_media_play.rs"]
mod script_media_play;
#[path = "script_transform.rs"]
mod script_transform;
#[path = "script_font_set.rs"]
mod script_font_set;
#[path = "script_svg_time.rs"]
mod script_svg_time;
#[path = "script_client_rects.rs"]
mod script_client_rects;
#[path = "script_svg_shape.rs"]
mod script_svg_shape;
#[path = "script_svg_text.rs"]
mod script_svg_text;
#[cfg(test)]
#[path = "script_svg_element_interface_tests.rs"]
mod script_svg_element_interface_tests;
#[cfg(test)]
#[path = "script_canvas_dimension_tests.rs"]
mod canvas_dimension_tests;
#[cfg(test)]
#[path = "script_canvas_protocol_tests.rs"]
mod canvas_protocol_tests;
#[path="script_svg_dom.rs"]
mod svg_dom;
#[cfg(test)]
#[path="script_dynamic_svg_tests.rs"]
mod dynamic_svg_tests;
#[cfg(test)]
#[path="script_svg_style_geometry_tests.rs"]
mod svg_style_geometry_tests;
#[cfg(test)]
#[path="script_svg_author_properties_tests.rs"]
mod svg_author_properties_tests;
