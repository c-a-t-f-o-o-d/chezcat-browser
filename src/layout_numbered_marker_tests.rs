//! Original predefined integer-to-marker and native content witnesses.
use super::*;
fn marker(name:&str,value:i32,zoom:f32)->String {
 let d=crate::html::parse(&format!("<style>body{{margin:0;padding:80px}}li{{color:#123456}}</style><ol><li id=item value='{value}' style='list-style-type:{name}'><a href='#article'>Article</a></li></ol>"));
 let p=build_viewport(&d,640,360,zoom,&HashMap::new(),&HashMap::new());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("item")).unwrap();
 let runs:Vec<_>=p.runs.iter().filter(|r|r.node==n&&r.link.is_none()).collect();assert_eq!(runs.len(),1);let r=runs[0];assert_eq!(r.color,0x123456);assert!(r.width()>0);assert_eq!(p.link_node_at(r.x+1,r.y+1),None);
 let link=p.runs.iter().find(|r|r.text=="Article").unwrap();assert_eq!(p.link_at(link.x+1,link.y+1),Some("#article"));r.text.clone()
}
#[test]
fn numbered_marker_alphabetic_rollovers_aliases_and_nonpositive_fallback() {
 for name in ["lower-alpha","lower-latin","upper-alpha","upper-latin"] {
  for(value,lower)in[(-1,"-1."),(0,"0."),(1,"a."),(26,"z."),(27,"aa."),(52,"az."),(53,"ba."),(702,"zz."),(703,"aaa."),(1_000_000,"bdwgn.")] {
   let expected=if name.starts_with("upper"){lower.to_ascii_uppercase()}else{lower.to_owned()};
   for zoom in [0.5,1.0,2.0]{assert_eq!(marker(name,value,zoom),expected,"{name}/{value}/{zoom}");}
  }
 }
}
#[test]
fn numbered_marker_roman_subtractive_boundaries_and_decimal_fallback() {
 for name in ["lower-roman","upper-roman"] {
  for(value,lower)in[(-1,"-1."),(0,"0."),(1,"i."),(4,"iv."),(9,"ix."),(49,"xlix."),(90,"xc."),(400,"cd."),(900,"cm."),(3999,"mmmcmxcix."),(4000,"4000."),(1_000_000,"1000000.")] {
   let expected=if name.starts_with("upper"){lower.to_ascii_uppercase()}else{lower.to_owned()};
   assert_eq!(marker(name,value,1.0),expected,"{name}/{value}");
  }
 }
}
#[test]
fn numbered_marker_decimal_padding_counts_negative_sign_and_preserves_long_values() {
 for(value,expected)in[(-10,"-10."),(-9,"-9."),(-1,"-1."),(0,"00."),(1,"01."),(9,"09."),(10,"10."),(100,"100."),(1_000_000,"1000000.")] {
  assert_eq!(marker("decimal-leading-zero",value,1.0),expected,"{value}");
 }
}
