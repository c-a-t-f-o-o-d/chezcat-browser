//! Original number-factor geometry and bounded large-value recovery witnesses.
use super::*;
fn page(value:&str,zoom:f32)->Layout {let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font-size:16px;white-space:pre;line-height:{value}}}</style><body>a\nb</body>"));build_viewport(&d,600,480,zoom,&HashMap::new(),&HashMap::new())}
fn runs(p:&Layout)->Vec<(String,i32,i32,i32)>{p.runs.iter().map(|r|(r.text.clone(),r.x,r.y,r.pixel_width)).collect()}
#[test]
fn line_height_number_range_native_forced_lines_match_explicit_lengths_at_zoom() {
 for factor in[24,40,99]{for zoom in[1.0,2.0]{let p=page(&factor.to_string(),zoom);let control=page(&format!("{}px",factor*16),zoom);assert_eq!(runs(&p),runs(&control));assert_eq!(p.runs.len(),2);assert_eq!(p.runs[1].y-p.runs[0].y,(factor as f32*16.0*zoom)as i32);}}
}
#[test]
fn line_height_number_range_large_values_retain_geometry_guards_and_fresh_layout_recovery() {
 let p=page("1e30",1.0);assert_eq!(p.runs.len(),2);assert!(p.runs[1].y>p.runs[0].y);assert!(p.runs.iter().all(|r|(0..=MAX_HEIGHT).contains(&r.y)));
 let recovered=page("24",1.0);let control=page("384px",1.0);assert_eq!(runs(&recovered),runs(&control));assert_eq!(recovered.runs[1].y-recovered.runs[0].y,384);
}
