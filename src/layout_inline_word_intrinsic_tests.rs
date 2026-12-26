//! Original whole ASCII word intrinsic minimum and boundary fixtures.
use super::*;
fn page(text:&str,parent:&str,extra:&str,mode:&str)->(Document,Layout){
 let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font-size:16px;line-height:20px;white-space:{mode}}}#row{{{parent}}}#box{{{extra}}}</style><body><div id=row><div id=box>{text}</div></div></body>"));
 let p=build_viewport(&d,400,480,1.0,&HashMap::new(),&HashMap::new());(d,p)
}
fn width(d:&Document,p:&Layout)->i32{let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("box")).unwrap();p.border_rects[n].unwrap().width}
#[test]
fn inline_word_intrinsic_flex_minimum_joins_nested_fragments_and_empty_wrappers(){
 for mode in ["normal","pre-line","pre-wrap","break-spaces"] {for text in ["ab<span>cd</span>ef","ab<span><em>cd</em></span>ef","ab<span></span>cd<!--empty-->ef"] {
 let (d,p)=page(text,"display:flex;width:16px","",mode);assert_eq!(width(&d,&p),72,"{mode}/{text}");assert!(p.runs.iter().all(|r|r.y==1));assert_eq!(p.runs.iter().map(|r|r.width()).sum::<i32>(),72);
 }}
}
#[test]
fn inline_word_intrinsic_grid_minimum_keeps_word_and_explicit_zero_override(){
 for parent in ["display:flex;width:16px","display:grid;grid-template-columns:1fr;width:16px"] {for (rule,expected) in [("",72),("min-width:0",16),("max-width:32px",32)] {
 let (d,p)=page("ab<span>cd</span>ef",parent,rule,"normal");assert_eq!(width(&d,&p),expected,"{parent}/{rule}");assert!(p.runs.iter().all(|r|r.y==1));
 }}
}
#[test]
fn inline_word_intrinsic_real_spaces_breaks_atomic_and_decorated_empty_boundaries(){
 for text in ["ab<span> </span>cd","ab<br>cd","ab<span style='display:inline-block'>cd</span>","ab<span style='padding:0 2px'></span>cd"] {
 let (d,p)=page(text,"display:flex;width:16px","","normal");assert_eq!(width(&d,&p),24,"{text}");
 }
 let (d,p)=page("ab<span style='display:block'>cd</span>","display:flex;width:16px","","normal");assert_eq!(width(&d,&p),24);
}
#[test]
fn inline_word_intrinsic_independent_flex_children_do_not_join(){
 let (d,p)=page("<span>ab</span><span>cd</span>","display:flex;width:16px","display:flex;flex-wrap:wrap","normal");assert_eq!(width(&d,&p),24);
 let (d,p)=page("ab<span>cd</span>","width:16px","","normal");assert_eq!(width(&d,&p),16);assert!(p.runs.iter().all(|r|r.y==1));
}
#[test]
fn inline_word_intrinsic_native_font_and_link_use_combined_fragment_geometry(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 let d=crate::html::parse("<style>html,body{margin:0;padding:0}body{font:16px Geometry}#row{display:flex;width:1px}</style><body><div id=row><div id=box>Ao<a href='word-intrinsic-destination' style='font-size:24px'>Ao</a>Ao</div></div></body>");
 let p=build_viewport_with_fonts(&d,400,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);assert_eq!(width(&d,&p),p.runs.iter().map(|r|r.width()).sum::<i32>());let r=&p.runs[1];assert_eq!(p.link_at(r.x+1,r.y+1),Some("word-intrinsic-destination"));assert_eq!(p.runs.last().unwrap().x+p.runs.last().unwrap().width(),width(&d,&p));
}

#[test]
fn mixed_word_intrinsic_collapsed_prefix_suffix_and_nested_wrappers_join(){
 for text in ["a bc<span>de</span>","ab<span>cd e</span>","a b<span>c d</span>e", "a <span>b<span>cd</span></span>e", "a bc<span></span><!--empty-->de"] {
 let (d,p)=page(text,"display:flex;width:1px","","normal");assert_eq!(width(&d,&p),if text=="a b<span>c d</span>e" {24}else{48},"{text}");
 }
}
#[test]
fn mixed_word_intrinsic_real_whitespace_forced_and_atomic_boundaries_trim_tails(){
 for text in ["a bc <span>de</span>","a bc<span> de</span>","a bc<br>de","a bc<span style='display:inline-block'>de</span>","a bc<span style='display:block'>de</span>"] {
 let (d,p)=page(text,"display:flex;width:1px","","normal");assert_eq!(width(&d,&p),24,"{text}");
 }
 let (d,p)=page("a bc\n<span>de</span>","display:flex;width:1px","","pre-line");assert_eq!(width(&d,&p),24);
}
#[test]
fn mixed_word_intrinsic_grid_and_explicit_minimum_override(){
 for (rule,expected) in [("",48),("min-width:0",16),("max-width:32px",32)] {let (d,p)=page("a bc<span>de</span>","display:grid;grid-template-columns:1fr;width:16px",rule,"normal");assert_eq!(width(&d,&p),expected,"{rule}");}
}
#[test]
fn mixed_word_intrinsic_transparent_prefix_and_suffix_export_through_nested_wrappers(){
 for text in ["<span>a bc</span><span>de</span>","ab<span><em>cd e</em></span>","a <span>b<span>c d</span>e</span>"] {
 let (d,p)=page(text,"display:flex;width:1px","","normal");assert_eq!(width(&d,&p),if text.contains("c d") {24}else{48},"{text}");
 }
}
#[test]
fn mixed_word_intrinsic_native_font_link_and_flex_minimum_match_word_fragments(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 let d=crate::html::parse("<style>html,body{margin:0;padding:0}body{font:16px Geometry}#row{display:flex;width:1px}</style><body><div id=row><div id=box>A Ao<a href='mixed-word-destination' style='font-size:24px'>Ao</a></div></div></body>");
 let p=build_viewport_with_fonts(&d,400,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);let a=p.runs.iter().find(|r|r.text=="Ao"&&r.link.is_none()).unwrap();let b=p.runs.iter().find(|r|r.link.is_some()).unwrap();assert_eq!(width(&d,&p),a.width()+b.width());assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(b.x,a.x+a.width());assert_eq!(p.link_at(b.x+1,b.y+1),Some("mixed-word-destination"));
}

#[test]
fn pre_wrap_word_intrinsic_mixed_prefix_suffix_and_nested_transparent_wrappers(){
 for text in ["a bc<span>de</span>","ab<span>cd e</span>","<span>a bc</span><span>de</span>","a <span>b<span>cd</span></span>e", "a bc<span></span><!--empty-->de"] {
 let (d,p)=page(text,"display:flex;width:1px","","pre-wrap");assert_eq!(width(&d,&p),48,"{text}");
 }
}
#[test]
fn pre_wrap_word_intrinsic_space_tab_forced_and_atomic_boundaries_reset_tail(){
 for text in ["a bc <span>de</span>","a bc<span> de</span>","a bc\n<span>de</span>","a bc<br>de","a bc<span style='display:inline-block'>de</span>"] {
 let (d,p)=page(text,"display:flex;width:1px","","pre-wrap");assert_eq!(width(&d,&p),24,"{text}");
 }
 // Zero tab interval isolates the word boundary from tab geometry.
 let (d,p)=page("a bc\t<span>de</span>","display:flex;width:1px","tab-size:0","pre-wrap");assert_eq!(width(&d,&p),24);
}
#[test]
fn pre_wrap_word_intrinsic_grid_minimum_and_explicit_overrides(){
 for (rule,expected) in [("",48),("min-width:0",16),("max-width:32px",32)] {
 let (d,p)=page("a bc<span>de</span>","display:grid;grid-template-columns:1fr;width:16px",rule,"pre-wrap");assert_eq!(width(&d,&p),expected,"{rule}");
 }
}
#[test]
fn pre_wrap_word_intrinsic_other_modes_keep_declared_minima(){
 for (mode,expected) in [("pre",72),("nowrap",72),("break-spaces",48)] {
 let (d,p)=page("a bc<span>de</span>","display:flex;width:1px","",mode);assert_eq!(width(&d,&p),expected,"{mode}");
 }
}
#[test]
fn pre_wrap_word_intrinsic_native_metrics_and_link_keep_mixed_font_baselines(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();let f=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0).unwrap();
 let d=crate::html::parse("<style>html,body{margin:0;padding:0}body{font:16px Geometry;white-space:pre-wrap}#row{display:flex;width:1px}</style><body><div id=row><div id=box>A Ao<a href='pre-wrap-word-destination' style='font-size:24px'>Ao</a></div></div></body>");
 let p=build_viewport_with_fonts(&d,400,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);let b=p.runs.iter().find(|r|r.link.is_some()).unwrap();let a=p.runs.iter().rev().find(|r|r.link.is_none()).unwrap();assert_eq!(width(&d,&p),f.measure("A Ao")-f.measure("A ")+b.width());assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(b.x,a.x+a.width());assert_eq!(p.link_at(b.x+1,b.y+1),Some("pre-wrap-word-destination"));
}

#[test]
fn break_spaces_word_intrinsic_mixed_words_include_first_attached_space(){
 for (text,expected) in [("a bc<span>de</span>",48),("ab<span>cd e</span>",60),("a bc<span> de</span>",36),("a bc <span>de</span>",36),("ab<span>  cd</span>",36)] {
 let (d,p)=page(text,"display:flex;width:1px","","break-spaces");assert_eq!(width(&d,&p),expected,"{text}");
 }
}
#[test]
fn break_spaces_word_intrinsic_nested_and_empty_wrappers_keep_boundary_fragments(){
 for (text,expected) in [("<span>a bc</span><span>de</span>",48),("ab<span><em>cd e</em></span>",60),("a bc<span></span><!--empty-->de",48),("a b<span>c d</span>e",36)] {
 let (d,p)=page(text,"display:flex;width:1px","","break-spaces");assert_eq!(width(&d,&p),expected,"{text}");
 }
}
#[test]
fn break_spaces_word_intrinsic_forced_atomic_and_excluded_controls(){
 for (text,extra,expected) in [("a bc\n<span>de</span>","",24),("a bc<br>de","",24),("a bc<span style='display:inline-block'>de</span>","",24),("a bc\t<span>de</span>","tab-size:0",24)] {
 let (d,p)=page(text,"display:flex;width:1px",extra,"break-spaces");assert_eq!(width(&d,&p),expected,"{text}");
 }
 // A formfeed preserves the old mixed-fragment path even with zero tab size.
 let (d,p)=page("a bc&#12;<span>de</span>","display:flex;width:1px","tab-size:0","break-spaces");assert_eq!(width(&d,&p),36);
}
#[test]
fn break_spaces_word_intrinsic_grid_minimum_and_authored_overrides(){
 for (rule,expected) in [("",60),("min-width:0",16),("max-width:32px",32)] {
 let (d,p)=page("ab<span>cd e</span>","display:grid;grid-template-columns:1fr;width:16px",rule,"break-spaces");assert_eq!(width(&d,&p),expected,"{rule}");
 }
}
#[test]
fn break_spaces_word_intrinsic_native_font_first_space_and_link_geometry(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();let small=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0).unwrap();let large=FontSpec::new(&fonts,&["Geometry".into()],400,false,24.0).unwrap();
 let d=crate::html::parse("<style>html,body{margin:0;padding:0}body{font:16px Geometry;white-space:break-spaces}#row{display:flex;width:1px}</style><body><div id=row><div id=box>Ao<a href='break-spaces-word-destination' style='font-size:24px'>Ao A</a></div></div></body>");
 let p=build_viewport_with_fonts(&d,400,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);assert_eq!(width(&d,&p),small.measure("Ao")+large.measure("Ao "));let a=p.runs.iter().find(|r|r.link.is_none()).unwrap();let b=p.runs.iter().find(|r|r.link.is_some()).unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(b.x,a.x+a.width());assert_eq!(p.link_at(b.x+1,b.y+1),Some("break-spaces-word-destination"));
}

#[test]
fn break_spaces_tab_intrinsic_combined_origin_stop_threshold_and_zero_interval(){
 for (tab,expected) in [("40px",80),("24px",72),("26px",78),("0",48),("2",72)] {
 let (d,p)=page("ab<span>cd\t e</span>","display:flex;width:1px",&format!("tab-size:{tab}"),"break-spaces");assert_eq!(width(&d,&p),expected,"{tab}");
 }
}
#[test]
fn break_spaces_tab_intrinsic_leading_tab_nested_wrappers_and_suffix_join(){
 for (text,tab,expected) in [("ab<span>\tcd</span>","24px",48),("ab<span>\tcd</span>","26px",52),("ab<span><em>cd\t e</em></span>","40px",80),("a\tbc<span>de</span>","0",48)] {
 let (d,p)=page(text,"display:flex;width:1px",&format!("tab-size:{tab}"),"break-spaces");assert_eq!(width(&d,&p),expected,"{text}/{tab}");
 }
}
#[test]
fn break_spaces_tab_intrinsic_forced_atomic_and_formfeed_boundaries(){
 for (text,expected) in [("ab<br><span>cd\t e</span>",40),("ab<i style='display:inline-block;width:8px'></i><span>cd\t e</span>",40),("ab<span>cd&#12;\t e</span>",60)] {
 let (d,p)=page(text,"display:flex;width:1px","tab-size:40px","break-spaces");assert_eq!(width(&d,&p),expected,"{text}");
 }
}
#[test]
fn break_spaces_tab_intrinsic_grid_automatic_minimum_and_authored_constraints(){
 for (rule,expected) in [("",80),("min-width:0",16),("max-width:32px",32)] {
 let (d,p)=page("ab<span>cd\t e</span>","display:grid;grid-template-columns:1fr;width:16px",&format!("tab-size:40px;{rule}"),"break-spaces");assert_eq!(width(&d,&p),expected,"{rule}");
 }
}
#[test]
fn break_spaces_tab_intrinsic_native_minimum_matches_wide_placement_and_link(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 let build=|wide:bool|{let rules=if wide {"#box{width:1000px}"}else{"#row{display:flex;width:1px}"};let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;white-space:break-spaces}}{rules}</style><body><div id=row><div id=box>Ao<a href='tab-word-destination' style='font-size:24px;tab-size:26px'>Ao\t A</a></div></div></body>"));let p=build_viewport_with_fonts(&d,1200,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);(d,p)};
 let (_,wide)=build(true);let expected=wide.runs.iter().find(|r|r.text=="\t").map(|r|r.x+r.width()).unwrap();let(d,p)=build(false);assert_eq!(width(&d,&p),expected);let a=p.runs.iter().find(|r|r.link.is_none()).unwrap();let b=p.runs.iter().find(|r|r.link.is_some()&&r.text!="\t").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(b.x,a.x+a.width());let tab=p.runs.iter().find(|r|r.text=="\t").unwrap();assert_eq!(tab.x+tab.width(),expected);assert_eq!(p.link_at(b.x+1,b.y+1),Some("tab-word-destination"));
}

#[test]
fn single_tab_preferred_inline_origin_threshold_and_zero_interval(){
 for (tab,expected) in [("40px",104),("24px",96),("26px",102),("0",72),("2",96)] {
 let(d,p)=page("ab<span>cd\t e</span>","display:flex;width:400px",&format!("tab-size:{tab}"),"break-spaces");assert_eq!(width(&d,&p),expected,"{tab}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);
 }
}
#[test]
fn single_tab_preferred_nested_leading_and_following_inline_content(){
 for (text,tab,expected) in [("ab<span><em>cd\t e</em></span>","40px",104),("ab<span>\tcd</span>","24px",72),("ab<span>\tcd</span>","26px",76),("ab<span>cd\t e</span>fg","40px",128)] {
 let(d,p)=page(text,"display:flex;width:400px",&format!("tab-size:{tab}"),"break-spaces");assert_eq!(width(&d,&p),expected,"{text}/{tab}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);
 }
}
#[test]
fn single_tab_preferred_common_interval_and_forced_scope(){
 for (text,expected) in [("ab<span>cd\t e\tf</span>",132),("ab<span>cd\t\ne</span>",80)] {
 let(d,p)=page(text,"display:flex;width:400px","tab-size:40px","break-spaces");assert_eq!(width(&d,&p),expected,"{text}");
 }
}
#[test]
fn single_tab_preferred_authored_constraints(){
 for (rule,expected) in [("",104),("max-width:90px",90),("width:120px",120)] {
 let(d,p)=page("ab<span>cd\t e</span>","display:flex;width:400px",&format!("tab-size:40px;{rule}"),"break-spaces");assert_eq!(width(&d,&p),expected,"{rule}");
 }
}
#[test]
fn single_tab_preferred_native_font_matches_wide_endpoint_and_link(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 let build=|wide:bool|{let rules=if wide {"#box{width:1000px}"}else{"#row{display:flex;width:1000px}"};let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;white-space:break-spaces}}{rules}</style><body><div id=row><div id=box>Ao<a href='single-tab-destination' style='font-size:24px;tab-size:26px'>Ao\t A</a></div></div></body>"));let p=build_viewport_with_fonts(&d,1200,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);(d,p)};
 let(_,wide)=build(true);let expected=wide.runs.iter().map(|r|r.x+r.width()).max().unwrap();let(d,p)=build(false);assert_eq!(width(&d,&p),expected);assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);let a=p.runs.iter().find(|r|r.link.is_none()).unwrap();let b=p.runs.iter().find(|r|r.link.is_some()&&r.text!="\t").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(b.x,a.x+a.width());assert_eq!(p.link_at(b.x+1,b.y+1),Some("single-tab-destination"));
}

#[test]
fn preserved_single_tab_preferred_whitespace_prefix_and_thresholds(){
 for mode in ["pre-wrap","break-spaces"] {for(tab,expected) in [("40px",92),("24px",84),("26px",90),("0",72),("2",84)] {
 let(d,p)=page("ab<span>c d\te</span>","display:flex;width:400px",&format!("tab-size:{tab}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{tab}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);
 }}
}
#[test]
fn preserved_single_tab_preferred_nested_and_punctuation_prefixes(){
 for mode in ["pre-wrap","break-spaces"] {for(text,expected) in [("ab<span><em>c d\te</em></span>",92),("ab<span>c.d\t e</span>",104),("a <span>b\t c</span>",104),("ab<span>cd\t e</span>",104)] {
 let(d,p)=page(text,"display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),expected,"{mode}/{text}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);
 }}
}
#[test]
fn preserved_single_tab_preferred_common_interval_and_forced_scope(){
 for mode in ["pre-wrap","break-spaces"] {
 let(d,p)=page("ab<span>cd\t e\tf</span>","display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),132,"{mode}");
 let(d,p)=page("ab<span>cd\t\ne</span>","display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),80,"{mode}");
 }
}
#[test]
fn preserved_single_tab_preferred_constraints_keep_authored_sizes(){
 for mode in ["pre-wrap","break-spaces"] {for(rule,expected) in [("",92),("max-width:80px",80),("width:120px",120)] {
 let(d,p)=page("ab<span>c d\te</span>","display:flex;width:400px",&format!("tab-size:40px;{rule}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{rule}");
 }}
}
#[test]
fn preserved_single_tab_preferred_native_prefix_endpoint_and_link(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for mode in ["pre-wrap","break-spaces"] {
 let build=|wide:bool|{let rules=if wide {"#box{width:1000px}"}else{"#row{display:flex;width:1000px}"};let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;white-space:{mode}}}{rules}</style><body><div id=row><div id=box>Ao<a href='preserved-tab-destination' style='font-size:24px;tab-size:26px'>A o\tA</a></div></div></body>"));let p=build_viewport_with_fonts(&d,1200,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);(d,p)};
 let(_,wide)=build(true);let expected=wide.runs.iter().map(|r|r.x+r.width()).max().unwrap();let(d,p)=build(false);assert_eq!(width(&d,&p),expected,"{mode}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);let a=p.runs.iter().find(|r|r.link.is_none()).unwrap();let b=p.runs.iter().find(|r|r.link.is_some()&&r.text!="\t").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(b.x,a.x+a.width());assert_eq!(p.link_at(b.x+1,b.y+1),Some("preserved-tab-destination"));
 }
}

#[test]
fn common_tab_preferred_multiple_stops_threshold_zero_and_numeric(){
 for mode in ["pre-wrap","break-spaces"] {for(tab,expected) in [("40px",132),("24px",132),("26px",142),("0",84),("2",132)] {
 let(d,p)=page("ab<span>cd\t e\tf</span>","display:flex;width:400px",&format!("tab-size:{tab}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{tab}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);
 }}
}
#[test]
fn common_tab_preferred_transparent_nested_and_separate_tab_fragments(){
 for mode in ["pre-wrap","break-spaces"] {for text in ["ab<span><em>cd\t e\tf</em></span>","ab<span>cd\t e<i>\tf</i></span>","ab<span>cd\t e</span><i>\tf</i>"] {
 let(d,p)=page(text,"display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),132,"{mode}/{text}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),132);
 }}
}
#[test]
fn common_tab_preferred_mixed_intervals_partial_and_admitted_edges_match_placement(){
 for mode in ["pre-wrap","break-spaces"] {for(text,expected) in [("ab<span>cd\t e<i style='tab-size:26px'>\tf</i></span>",114),("ab<span style='padding:0 2px'>cd\t e\tf</span>",134)] {
 let(d,p)=page(text,"display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),expected,"{mode}/{text}");
 if text.contains("padding") {
  let(_,wide)=page(&format!("{text}g"),"width:400px","tab-size:40px;width:400px",mode);
  let last=wide.runs.last().unwrap();assert_eq!(last.x,expected);assert_eq!(last.text,"g");
  assert_eq!(p.runs.last().unwrap().x+p.runs.last().unwrap().width()+2,expected);
 }
 }}
}
#[test]
fn common_tab_preferred_authored_constraints(){
 for mode in ["pre-wrap","break-spaces"] {for(rule,expected) in [("",132),("max-width:110px",110),("width:160px",160)] {
 let(d,p)=page("ab<span>cd\t e\tf</span>","display:flex;width:400px",&format!("tab-size:40px;{rule}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{rule}");
 }}
}
#[test]
fn common_tab_preferred_native_equal_interval_different_fonts_and_link(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for mode in ["pre-wrap","break-spaces"] {
 let build=|wide:bool|{let rules=if wide {"#box{width:1000px}"}else{"#row{display:flex;width:1000px}"};let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;white-space:{mode}}}{rules}</style><body><div id=row><div id=box>Ao<a href='common-tab-destination' style='font-size:24px;tab-size:26px'>A o\tA<span style='font-size:16px;tab-size:26px'>\to</span></a></div></div></body>"));let p=build_viewport_with_fonts(&d,1200,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);(d,p)};
 let(_,wide)=build(true);let expected=wide.runs.iter().map(|r|r.x+r.width()).max().unwrap();let(d,p)=build(false);assert_eq!(width(&d,&p),expected,"{mode}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);let a=p.runs.iter().find(|r|r.link.is_none()).unwrap();let b=p.runs.iter().find(|r|r.link.is_some()&&r.text!="\t").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(b.x,a.x+a.width());assert_eq!(p.link_at(b.x+1,b.y+1),Some("common-tab-destination"));
 }
}

#[test]
fn compatible_tab_preferred_divisor_zero_threshold_and_numeric_periods(){
 for mode in ["pre-wrap","break-spaces"] {for(first,later,expected) in [("40px","20px",132),("40px","10px",122),("40px","0",116),("26px","13px",129),("48px","2",156)] {
 let text=format!("ab<span>cd\t e<i style='tab-size:{later}'>\tf</i></span>");let(d,p)=page(&text,"display:flex;width:400px",&format!("tab-size:{first}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{first}/{later}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);
 }}
}
#[test]
fn compatible_tab_preferred_nested_transitive_periods(){
 for mode in ["pre-wrap","break-spaces"] {
 let text="ab<span><em>cd\t e<i style='tab-size:20px'>\tf<b style='tab-size:10px'>\tg</b></i></em></span>";let(d,p)=page(text,"display:flex;width:400px","tab-size:40px",mode);let expected=152;assert_eq!(width(&d,&p),expected,"{mode}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);
 }
}
#[test]
fn compatible_tab_preferred_incompatible_and_zero_first_scope(){
 for mode in ["pre-wrap","break-spaces"] {for(first,later,expected) in [("40px","26px",114),("20px","40px",116),("0","40px",92)] {
 let text=format!("ab<span>cd\t e<i style='tab-size:{later}'>\tf</i></span>");let(d,p)=page(&text,"display:flex;width:400px",&format!("tab-size:{first}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{first}/{later}");
 }}
}
#[test]
fn compatible_tab_preferred_authored_constraints(){
 for mode in ["pre-wrap","break-spaces"] {for(rule,expected) in [("",132),("max-width:110px",110),("width:160px",160)] {
 let(d,p)=page("ab<span>cd\t e<i style='tab-size:20px'>\tf</i></span>","display:flex;width:400px",&format!("tab-size:40px;{rule}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{rule}");
 }}
}
#[test]
fn compatible_tab_preferred_native_divisor_fonts_endpoint_and_link(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for mode in ["pre-wrap","break-spaces"] {
 let build=|wide:bool|{let rules=if wide {"#box{width:1000px}"}else{"#row{display:flex;width:1000px}"};let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;white-space:{mode}}}{rules}</style><body><div id=row><div id=box>Ao<a href='compatible-tab-destination' style='font-size:24px;tab-size:26px'>A o\tA<span style='font-size:16px;tab-size:13px'>\to</span></a></div></div></body>"));let p=build_viewport_with_fonts(&d,1200,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);(d,p)};
 let(_,wide)=build(true);let expected=wide.runs.iter().map(|r|r.x+r.width()).max().unwrap();let(d,p)=build(false);assert_eq!(width(&d,&p),expected,"{mode}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);let a=p.runs.iter().find(|r|r.link.is_none()).unwrap();let b=p.runs.iter().find(|r|r.link.is_some()&&r.text!="\t").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(b.x,a.x+a.width());assert_eq!(p.link_at(b.x+1,b.y+1),Some("compatible-tab-destination"));
 }
}

#[test]
fn zero_tab_preferred_promotes_first_effective_interval_and_all_zero(){
 for mode in ["pre-wrap","break-spaces"] {for(later,expected) in [("40px",92),("24px",108),("26px",90),("0",84)] {
 let text=format!("ab<span>cd\t e<i style='tab-size:{later}'>\tf</i></span>");let(d,p)=page(&text,"display:flex;width:400px","tab-size:0",mode);assert_eq!(width(&d,&p),expected,"{mode}/{later}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);
 }}
}
#[test]
fn zero_tab_preferred_nested_leading_zeros_and_later_divisor(){
 for mode in ["pre-wrap","break-spaces"] {for(text,expected) in [("ab<span><em>cd\t e\t<i style='tab-size:40px'>\tf</i></em></span>",92),("ab<span>cd\t e<i style='tab-size:40px'>\tf<b style='tab-size:20px'>\tg</b></i></span>",112)] {
 let(d,p)=page(text,"display:flex;width:400px","tab-size:0",mode);assert_eq!(width(&d,&p),expected,"{mode}/{text}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);
 }}
}
#[test]
fn zero_tab_preferred_nonzero_incompatibility_remains_partial(){
 for mode in ["pre-wrap","break-spaces"] {for(first,later,expected) in [("40px","26px",114),("20px","40px",116)] {
 let text=format!("ab<span>cd\t e<i style='tab-size:{later}'>\tf</i></span>");let(d,p)=page(&text,"display:flex;width:400px",&format!("tab-size:{first}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{first}/{later}");
 }}
}
#[test]
fn zero_tab_preferred_authored_constraints(){
 for mode in ["pre-wrap","break-spaces"] {for(rule,expected) in [("",92),("max-width:80px",80),("width:120px",120)] {
 let(d,p)=page("ab<span>cd\t e<i style='tab-size:40px'>\tf</i></span>","display:flex;width:400px",&format!("tab-size:0;{rule}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{rule}");
 }}
}
#[test]
fn zero_tab_preferred_native_effective_stop_font_endpoint_and_link(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for mode in ["pre-wrap","break-spaces"] {
 let build=|wide:bool|{let rules=if wide {"#box{width:1000px}"}else{"#row{display:flex;width:1000px}"};let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;white-space:{mode}}}{rules}</style><body><div id=row><div id=box>Ao<a href='zero-tab-destination' style='font-size:24px;tab-size:0'>A o\tA<span style='font-size:16px;tab-size:26px'>\to</span></a></div></div></body>"));let p=build_viewport_with_fonts(&d,1200,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);(d,p)};
 let(_,wide)=build(true);let expected=wide.runs.iter().map(|r|r.x+r.width()).max().unwrap();let(d,p)=build(false);assert_eq!(width(&d,&p),expected,"{mode}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);let a=p.runs.iter().find(|r|r.link.is_none()).unwrap();let b=p.runs.iter().find(|r|r.link.is_some()&&r.text!="\t").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(b.x,a.x+a.width());assert_eq!(p.link_at(b.x+1,b.y+1),Some("zero-tab-destination"));
 }
}

#[test]
fn first_forced_tab_preferred_prefix_origin_threshold_zero_and_numeric(){
 for mode in ["pre-wrap","break-spaces"] {for(tab,expected) in [("40px",104),("24px",96),("26px",102),("0",72),("2",96)] {
 let(d,p)=page("ab<span>cd\t e\nf</span>","display:flex;width:400px",&format!("tab-size:{tab}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{tab}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);
 }}
}
#[test]
fn first_forced_tab_preferred_nested_raw_and_explicit_break(){
 for mode in ["pre-wrap","break-spaces"] {for text in ["ab<span><em>cd\t e\nf</em></span>","ab<span>cd\t e<br>f</span>","ab<span></span><!--empty--><em>cd\t e\nf</em>"] {
 let(d,p)=page(text,"display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),104,"{mode}/{text}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),104);
 }}
}
#[test]
fn first_forced_tab_preferred_keeps_middle_and_last_line_maxima(){
 for mode in ["pre-wrap","break-spaces"] {for(text,expected) in [("ab<span>cd\t e\nabcdefghijkl</span>",144),("ab<span>cd\t e\ngh\t i\nj</span>",104)] {
 let(d,p)=page(text,"display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),expected,"{mode}/{text}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);
 }}
}
#[test]
fn first_forced_tab_preferred_authored_constraints(){
 for mode in ["pre-wrap","break-spaces"] {for(rule,expected) in [("",104),("max-width:90px",90),("width:120px",120)] {
 let(d,p)=page("ab<span>cd\t e\nf</span>","display:flex;width:400px",&format!("tab-size:40px;{rule}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{rule}");
 }}
}
#[test]
fn first_forced_tab_preferred_native_first_line_font_endpoint_and_link(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for mode in ["pre-wrap","break-spaces"] {
 let build=|wide:bool|{let rules=if wide {"#box{width:1000px}"}else{"#row{display:flex;width:1000px}"};let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;white-space:{mode}}}{rules}</style><body><div id=row><div id=box>Ao<a href='first-forced-tab-destination' style='font-size:24px;tab-size:26px'>Ao\t A\no</a></div></div></body>"));let p=build_viewport_with_fonts(&d,1200,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);(d,p)};
 let(_,wide)=build(true);let expected=wide.runs.iter().map(|r|r.x+r.width()).max().unwrap();let(d,p)=build(false);assert_eq!(width(&d,&p),expected,"{mode}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);let a=p.runs.iter().find(|r|r.link.is_none()).unwrap();let b=p.runs.iter().find(|r|r.link.is_some()&&r.text!="\t").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(b.x,a.x+a.width());assert_eq!(p.link_at(b.x+1,b.y+1),Some("first-forced-tab-destination"));
 }
}

#[test]
fn forced_phase_tab_preferred_equal_divisor_zero_and_threshold_periods(){
 for mode in ["pre-wrap","break-spaces"] {for(first,later,expected) in [("40px","40px",184),("40px","20px",164),("26px","13px",128),("0","40px",104),("0","0",96)] {
 let text=format!("ab<span>c\t d<i style='tab-size:{later}'>e\t f\ng</i></span>");let(d,p)=page(&text,"display:flex;width:400px",&format!("tab-size:{first}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{first}/{later}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);
 }}
}
#[test]
fn forced_phase_tab_preferred_nested_tab_free_fragment_and_explicit_break(){
 for mode in ["pre-wrap","break-spaces"] {for(text,expected) in [("ab<span><em>c\t d<i>e\t f\ng</i></em></span>",184),("ab<span>c\t d<i>e f\ng</i></span>",140),("ab<span>c\t de f<br>g</span>",140)] {
 let(d,p)=page(text,"display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),expected,"{mode}/{text}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);
 }}
}
#[test]
fn forced_phase_tab_preferred_incompatible_prefix_remains_partial(){
 for mode in ["pre-wrap","break-spaces"] {
 let(d,p)=page("ab<span>c\t d<i style='tab-size:26px'>e\t f\ng</i></span>","display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),152,"{mode}");
 }
}
#[test]
fn forced_phase_tab_preferred_authored_constraints(){
 for mode in ["pre-wrap","break-spaces"] {for(rule,expected) in [("",184),("max-width:160px",160),("width:200px",200)] {
 let(d,p)=page("ab<span>c\t d<i>e\t f\ng</i></span>","display:flex;width:400px",&format!("tab-size:40px;{rule}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{rule}");
 }}
}
#[test]
fn forced_phase_tab_preferred_native_divisor_prefix_endpoint_and_link(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for mode in ["pre-wrap","break-spaces"] {
 let build=|wide:bool|{let rules=if wide {"#box{width:1000px}"}else{"#row{display:flex;width:1000px}"};let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;white-space:{mode}}}{rules}</style><body><div id=row><div id=box>Ao<span style='font-size:24px;tab-size:26px'>A\t o<a href='forced-phase-tab-destination' style='font-size:16px;tab-size:13px'>A\t o\nA</a></span></div></div></body>"));let p=build_viewport_with_fonts(&d,1200,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);(d,p)};
 let(_,wide)=build(true);let expected=wide.runs.iter().map(|r|r.x+r.width()).max().unwrap();let(d,p)=build(false);assert_eq!(width(&d,&p),expected,"{mode}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);let a=p.runs.iter().filter(|r|r.link.is_none()).last().unwrap();let b=p.runs.iter().find(|r|r.link.is_some()&&r.text!="\t").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(b.x,a.x+a.width());assert_eq!(p.link_at(b.x+1,b.y+1),Some("forced-phase-tab-destination"));
 }
}

#[test]
fn tab_free_first_preferred_later_tabs_keep_earlier_phase(){
 for mode in ["pre-wrap","break-spaces"] {for later in ["40px","26px","0"] {
 let text=format!("ab<span>c\t d<i style='tab-size:{later}'>e f\ng\t h</i></span>");let(d,p)=page(&text,"display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),140,"{mode}/{later}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),140);
 }}
}
#[test]
fn tab_free_first_preferred_nested_raw_explicit_and_empty_first_lines(){
 for mode in ["pre-wrap","break-spaces"] {for(text,expected) in [("ab<span><em>c\t d<i>e f\ng\t h</i></em></span>",140),("ab<span>c\t d<i>e f<br>g\t h</i></span>",140),("ab<span>c\t d<i>\ng\t h</i></span>",104)] {
 let(d,p)=page(text,"display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),expected,"{mode}/{text}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);
 }}
}
#[test]
fn tab_free_first_preferred_unknown_first_phase_stays_partial(){
 for mode in ["pre-wrap","break-spaces"] {
 let(d,p)=page("ab<span>c\t d<i style='tab-size:26px'>e\t f\ng\t h</i></span>","display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),152,"{mode}");
 }
}
#[test]
fn tab_free_first_preferred_authored_constraints(){
 for mode in ["pre-wrap","break-spaces"] {for(rule,expected) in [("",140),("max-width:120px",120),("width:180px",180)] {
 let(d,p)=page("ab<span>c\t d<i>e f\ng\t h</i></span>","display:flex;width:400px",&format!("tab-size:40px;{rule}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{rule}");
 }}
}
#[test]
fn tab_free_first_preferred_native_mixed_fonts_endpoint_and_link(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for mode in ["pre-wrap","break-spaces"] {
 let build=|wide:bool|{let rules=if wide {"#box{width:1000px}"}else{"#row{display:flex;width:1000px}"};let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;white-space:{mode}}}{rules}</style><body><div id=row><div id=box>Ao<span style='font-size:24px;tab-size:26px'>A\t o<a href='tab-free-first-destination' style='font-size:16px;tab-size:13px'>A o\nA\t o</a></span></div></div></body>"));let p=build_viewport_with_fonts(&d,1200,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);(d,p)};
 let(_,wide)=build(true);let expected=wide.runs.iter().map(|r|r.x+r.width()).max().unwrap();let(d,p)=build(false);assert_eq!(width(&d,&p),expected,"{mode}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);let a=p.runs.iter().filter(|r|r.link.is_none()).last().unwrap();let b=p.runs.iter().find(|r|r.link.is_some()&&r.text!="\t").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(b.x,a.x+a.width());assert_eq!(p.link_at(b.x+1,b.y+1),Some("tab-free-first-destination"));
 }
}

#[test]
fn tab_free_first_preferred_preserves_collapsed_pre_line_fragment(){
 for mode in ["pre-wrap","break-spaces"] {for inner in ["pre-line","preserve-breaks nowrap"] {
 let text=format!("ab<span>c\t d<i style='white-space:{inner}'>e f\ng</i></span>");let(d,p)=page(&text,"display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),140,"{mode}/{inner}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),140);
 }}
}

#[test]
fn nowrap_tab_preferred_threshold_zero_and_numeric(){
 for mode in ["pre","break-spaces nowrap"] {for(tab,expected) in [("40px",104),("24px",96),("26px",102),("0",72),("2",96)] {
 let(d,p)=page("ab<span>cd\t e</span>","display:flex;width:400px",&format!("tab-size:{tab}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{tab}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);
 }}
}
#[test]
fn nowrap_tab_preferred_nested_compatible_and_forced_lines(){
 for mode in ["pre","break-spaces nowrap"] {for(text,expected) in [("ab<span><em>cd\t e<i style='tab-size:20px'>\tf</i></em></span>",132),("ab<span>cd\t e\nf</span>",104),("ab<span>c\t d<i>e f\ng\t h</i></span>",140),("ab<span>cd\t e<i style='tab-size:26px'>\tf</i></span>",114)] {
 let(d,p)=page(text,"display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),expected,"{mode}/{text}");if expected!=114 {assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);}
 }}
}
#[test]
fn nowrap_tab_preferred_minimum_and_explicit_overrides(){
 for mode in ["pre","break-spaces nowrap"] {for parent in ["display:flex;width:16px","display:grid;grid-template-columns:1fr;width:16px"] {for(rule,expected) in [("",104),("min-width:0",16),("max-width:90px",90)] {
 let(d,p)=page("ab<span>cd\t e</span>",parent,&format!("tab-size:40px;{rule}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{parent}/{rule}");assert!(p.runs.iter().all(|r|r.y==1));
 }}}
}
#[test]
fn nowrap_tab_preferred_authored_constraints(){
 for mode in ["pre","break-spaces nowrap"] {for(rule,expected) in [("",104),("max-width:90px",90),("width:140px",140)] {
 let(d,p)=page("ab<span>cd\t e</span>","display:flex;width:400px",&format!("tab-size:40px;{rule}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{rule}");
 }}
}
#[test]
fn nowrap_tab_preferred_native_divisor_fonts_endpoint_and_link(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for mode in ["pre","break-spaces nowrap"] {
 let build=|wide:bool|{let rules=if wide {"#box{width:1000px}"}else{"#row{display:flex;width:1000px}"};let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;white-space:{mode}}}{rules}</style><body><div id=row><div id=box>Ao<a href='nowrap-tab-destination' style='font-size:24px;tab-size:26px'>A o\tA<span style='font-size:16px;tab-size:13px'>\to</span></a></div></div></body>"));let p=build_viewport_with_fonts(&d,1200,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);(d,p)};
 let(_,wide)=build(true);let expected=wide.runs.iter().map(|r|r.x+r.width()).max().unwrap();let(d,p)=build(false);assert_eq!(width(&d,&p),expected,"{mode}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);let a=p.runs.iter().find(|r|r.link.is_none()).unwrap();let b=p.runs.iter().find(|r|r.link.is_some()&&r.text!="\t").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(b.x,a.x+a.width());assert_eq!(p.link_at(b.x+1,b.y+1),Some("nowrap-tab-destination"));
 }
}

#[test]
fn isolated_first_tab_preferred_later_formfeed_threshold_zero_numeric(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for(tab,expected) in [("40px",104),("24px",96),("26px",102),("0",72),("2",96)] {
 let(d,p)=page("ab<span>cd\t e\nf&#12; g</span>","display:flex;width:400px",&format!("tab-size:{tab}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{tab}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);
 }}
}
#[test]
fn isolated_first_tab_preferred_nested_free_first_line_and_explicit_break(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for(text,expected) in [("ab<span><em>cd\t e\nf&#12; g</em></span>",104),("ab<span>c\t d<i>e f\ng&#12;\t h</i></span>",140),("ab<span>cd\t e<br>f&#12; g</span>",104)] {
 let(d,p)=page(text,"display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),expected,"{mode}/{text}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);
 }}
}
#[test]
fn isolated_first_tab_preferred_bitmap_first_line_formfeed(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {
 let(d,p)=page("ab<span>cd&#12;\t e\nf</span>","display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),64,"{mode}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),64);
 }
}
#[test]
fn isolated_first_tab_preferred_authored_constraints(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for(rule,expected) in [("",104),("max-width:90px",90),("width:140px",140)] {
 let(d,p)=page("ab<span>cd\t e\nf&#12; g</span>","display:flex;width:400px",&format!("tab-size:40px;{rule}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{rule}");
 }}
}
#[test]
fn isolated_first_tab_preferred_native_later_formfeed_endpoint_and_link(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {
 let build=|wide:bool|{let rules=if wide {"#box{width:1000px}"}else{"#row{display:flex;width:1000px}"};let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;white-space:{mode}}}{rules}</style><body><div id=row><div id=box>Ao<a href='isolated-first-tab-destination' style='font-size:24px;tab-size:26px'>Ao\t A\no&#12; A</a></div></div></body>"));let p=build_viewport_with_fonts(&d,1200,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);(d,p)};
 let(_,wide)=build(true);let expected=wide.runs.iter().map(|r|r.x+r.width()).max().unwrap();let(d,p)=build(false);assert_eq!(width(&d,&p),expected,"{mode}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);let a=p.runs.iter().find(|r|r.link.is_none()).unwrap();let b=p.runs.iter().find(|r|r.link.is_some()&&r.text!="\t").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(b.x,a.x+a.width());assert_eq!(p.link_at(b.x+1,b.y+1),Some("isolated-first-tab-destination"));
 }
}

#[test]
fn fallback_first_tab_preferred_later_unicode_threshold_zero_numeric(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for(tab,expected) in [("40px",104),("24px",96),("26px",102),("0",72),("2",96)] {
 let(d,p)=page("ab<span>cd\t e\nfé g</span>","display:flex;width:400px",&format!("tab-size:{tab}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{tab}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);
 }}
}
#[test]
fn fallback_first_tab_preferred_nested_known_free_first_line(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for(text,expected) in [("ab<span><em>cd\t e\nfé g</em></span>",104),("ab<span>c\t d<i>e f\ngé\t h</i></span>",140),("ab<span>cd\t e<br>fé g</span>",104)] {
 let(d,p)=page(text,"display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),expected,"{mode}/{text}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);
 }}
}
#[test]
fn fallback_first_tab_preferred_first_line_unicode_letters(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {
 let(d,p)=page("ab<span>cdé\t e\nf</span>","display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),104,"{mode}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),104);
 }
}
#[test]
fn fallback_first_tab_preferred_authored_constraints(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for(rule,expected) in [("",104),("max-width:90px",90),("width:140px",140)] {
 let(d,p)=page("ab<span>cd\t e\nfé g</span>","display:flex;width:400px",&format!("tab-size:40px;{rule}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{rule}");
 }}
}
#[test]
fn fallback_first_tab_preferred_bitmap_endpoint_baseline_and_link(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {
 let build=|wide:bool|{let rules=if wide {"#box{width:1000px}"}else{"#row{display:flex;width:1000px}"};let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font-size:16px;white-space:{mode}}}{rules}</style><body><div id=row><div id=box>ab<a href='fallback-first-tab-destination' style='tab-size:40px'>cd\t e\nfé g</a></div></div></body>"));let p=build_viewport(&d,1200,480,1.0,&HashMap::new(),&HashMap::new());(d,p)};
 let(_,wide)=build(true);let expected=wide.runs.iter().map(|r|r.x+r.width()).max().unwrap();let(d,p)=build(false);assert_eq!(width(&d,&p),expected,"{mode}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);let a=p.runs.iter().find(|r|r.link.is_none()).unwrap();let b=p.runs.iter().find(|r|r.link.is_some()&&r.text!="\t").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(b.x,a.x+a.width());assert_eq!(p.link_at(b.x+1,b.y+1),Some("fallback-first-tab-destination"));
 }
}

#[test]
fn bitmap_unicode_tab_preferred_thresholds_and_scalar_classes(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for scalar in ["é","中","٣","\u{0301}","\u{00a0}","☺"] {for(tab,expected) in [("40px",104),("24px",96),("26px",102),("0",84),("2",96)] {
 let text=format!("ab<span>cd{scalar}\t e</span>");let(d,p)=page(&text,"display:flex;width:400px",&format!("tab-size:{tab}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{scalar:?}/{tab}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);
 }}}
}
#[test]
fn bitmap_unicode_tab_preferred_nested_compatible_and_forced_lines(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for(text,expected) in [("ab<span><em>cdé\t e<i style='tab-size:20px'>\tf</i></em></span>",132),("ab<span>cd中\t e\nf</span>",104),("ab<span>c\t d<i>é f\ngé\t h</i></span>",140)] {
 let(d,p)=page(text,"display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),expected,"{mode}/{text}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);
 }}
}
#[test]
fn bitmap_unicode_tab_preferred_formfeed_first_line(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {
 let(d,p)=page("ab<span>cd&#12;\t e\nf</span>","display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),64,"{mode}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),64);
 }
}
#[test]
fn bitmap_unicode_tab_preferred_constraints_and_nowrap_minimum(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for(rule,expected) in [("",104),("max-width:90px",90),("width:140px",140)] {
 let(d,p)=page("ab<span>cdé\t e</span>","display:flex;width:400px",&format!("tab-size:40px;{rule}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{rule}");
 }}
 for mode in ["pre","break-spaces nowrap"] {let(d,p)=page("ab<span>cdé\t e</span>","display:flex;width:16px","tab-size:40px",mode);assert_eq!(width(&d,&p),104,"{mode}");}
}
#[test]
fn bitmap_unicode_tab_preferred_endpoint_baseline_and_link(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {
 let build=|wide:bool|{let rules=if wide {"#box{width:1000px}"}else{"#row{display:flex;width:1000px}"};let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font-size:16px;white-space:{mode}}}{rules}</style><body><div id=row><div id=box>ab<a href='bitmap-unicode-tab-destination' style='tab-size:40px'>cdé\t e<span style='tab-size:20px'>\tf</span></a></div></div></body>"));let p=build_viewport(&d,1200,480,1.0,&HashMap::new(),&HashMap::new());(d,p)};
 let(_,wide)=build(true);let expected=wide.runs.iter().map(|r|r.x+r.width()).max().unwrap();let(d,p)=build(false);assert_eq!(width(&d,&p),expected,"{mode}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);let a=p.runs.iter().find(|r|r.link.is_none()).unwrap();let b=p.runs.iter().find(|r|r.link.is_some()&&r.text!="\t").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(b.x,a.x+a.width());assert_eq!(p.link_at(b.x+1,b.y+1),Some("bitmap-unicode-tab-destination"));
 }
}

#[test]
fn bitmap_formfeed_tab_preferred_thresholds_before_and_after_stop(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for(tab,before,after) in [("40px",64,92),("24px",60,84),("26px",60,90),("0",60,72),("2",60,84)] {for (text,expected) in [("ab<span>cd&#12;\t e</span>",before),("ab<span>cdé\t&#12;e</span>",after)] {
 let(d,p)=page(text,"display:flex;width:400px",&format!("tab-size:{tab}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{tab}/{text}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);
 }}}
}
#[test]
fn bitmap_formfeed_tab_preferred_nested_compatible_and_forced_lines(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for(text,expected) in [("ab<span><em>cd&#12;\t e</em><i style='tab-size:20px'>\tf</i></span>",92),("ab<span><em>cd&#12;\t e\nf</em></span>",64),("ab<span>cd&#12;\t e<br>f</span>",64)] {
 let(d,p)=page(text,"display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),expected,"{mode}/{text}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);
 }}
}
#[test]
fn bitmap_formfeed_tab_preferred_known_free_first_line_before_later_tab(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {
 let(d,p)=page("ab<span>c\t d<i>e&#12;f\ng\t h</i></span>","display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),128,"{mode}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),128);
 }
}
#[test]
fn bitmap_formfeed_tab_preferred_constraints_and_nowrap_minima(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for(rule,expected) in [("",64),("max-width:50px",50),("width:140px",140)] {
 let(d,p)=page("ab<span>cd&#12;\t e</span>","display:flex;width:400px",&format!("tab-size:40px;{rule}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{rule}");
 }}
 for mode in ["pre","break-spaces nowrap"] {let(d,p)=page("ab<span>cd&#12;\t e</span>","display:flex;width:16px","tab-size:40px",mode);assert_eq!(width(&d,&p),64,"{mode}");}
}
#[test]
fn bitmap_formfeed_tab_preferred_native_endpoint_baseline_and_link(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {
 let build=|wide:bool|{let rules=if wide {"#box{width:1000px}"}else{"#row{display:flex;width:1000px}"};let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font-size:16px;white-space:{mode}}}{rules}</style><body><div id=row><div id=box>ab<a href='bitmap-formfeed-tab-destination' style='tab-size:40px'>cd&#12;\t e<span style='tab-size:20px'>\tf</span></a></div></div></body>"));let p=build_viewport(&d,1200,480,1.0,&HashMap::new(),&HashMap::new());(d,p)};
 let(_,wide)=build(true);let expected=wide.runs.iter().map(|r|r.x+r.width()).max().unwrap();let(d,p)=build(false);assert_eq!(width(&d,&p),expected,"{mode}");assert_eq!(p.runs.iter().map(|r|r.x+r.width()).max().unwrap(),expected);let a=p.runs.iter().find(|r|r.link.is_none()).unwrap();let b=p.runs.iter().find(|r|r.link.is_some()&&r.text!="\t").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(b.x,a.x+a.width());assert_eq!(p.link_at(b.x+1,b.y+1),Some("bitmap-formfeed-tab-destination"));
 }
}


fn native_unicode_nowrap_page(text: &str, mode: &str, tab: &str, rule: &str) -> (Document, Layout) {
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font:1px Geometry;white-space:{mode};tab-size:{tab}}}#row{{display:flex;width:30000px}}#box{{{rule}}}</style><body><div id=row><div id=box>{text}</div></div></body>"));
 let p=build_viewport_with_fonts(&d,32000,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);(d,p)
}
fn native_unicode_nowrap_endpoint(p: &Layout)->i32 {p.runs.iter().map(|r|r.x+r.width()).max().unwrap()}
#[test]
fn native_unicode_nowrap_tab_preferred_threshold_zero_numeric_and_scalars(){
 for mode in ["pre","break-spaces nowrap"] {for tab in ["4px","2px","2.6px","0","2"] {for scalar in ["é","😀","中","\u{0301}","\u{00a0}"] {
  let text=format!("Ao<span>AV{scalar}\t o</span>");let(_,wide)=native_unicode_nowrap_page(&text,mode,tab,"width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(&text,mode,tab,"");assert_eq!(width(&d,&p),expected,"{mode}/{tab}/{scalar}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}}
}
#[test]
fn native_unicode_nowrap_tab_preferred_nested_forced_lines_and_resets(){
 for mode in ["pre","break-spaces nowrap"] {for text in ["Ao<span><em>AVé\t o<i style='tab-size:2px'>\t😀</i></em></span>","Ao<span>AVé\t o\r\n😀</span>","Ao<span>A\t V<i>é o\n😀\t A</i></span>","Ao<span>AVé\t o<br>😀</span>"] {
  let(_,wide)=native_unicode_nowrap_page(text,mode,"4px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(text,mode,"4px","");assert_eq!(width(&d,&p),expected,"{mode}/{text}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}
}
#[test]
fn native_unicode_nowrap_tab_preferred_utf8_chunk_boundaries(){
 for mode in ["pre","break-spaces nowrap"] {for scalar in ["é","😀"] {for bytes in [4093,4094,4095,4096,4097,8191] {
  let prefix="A".repeat(bytes);let text=format!("o<span>{prefix}{scalar}AV\t o</span>");let(_,wide)=native_unicode_nowrap_page(&text,mode,"4px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(&text,mode,"4px","");assert_eq!(width(&d,&p),expected,"{mode}/{scalar}/{bytes}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);assert!(p.runs.iter().filter(|r|r.text!="\t").all(|r|r.text.len()<4100));
 }}}
}
#[test]
fn native_unicode_nowrap_tab_preferred_constraints(){
 for mode in ["pre","break-spaces nowrap"] {
  let text="Ao<span>AVé\t o</span>";let(_,wide)=native_unicode_nowrap_page(text,mode,"40px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);
  for (rule,want) in [("",expected),("max-width:20px",20),("width:100px",100)] {let(d,p)=native_unicode_nowrap_page(text,mode,"40px",rule);assert_eq!(width(&d,&p),want,"{mode}/{rule}");}
 }
}
#[test]
fn native_unicode_nowrap_tab_preferred_endpoint_baseline_and_link(){
 for mode in ["pre","break-spaces nowrap"] {
  let text="Ao<a href='unicode-tab-destination' style='font-size:16px'>AVé\t o<span style='tab-size:20px'>\t😀</span></a>";let(_,wide)=native_unicode_nowrap_page(text,mode,"40px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(text,mode,"40px","");assert_eq!(width(&d,&p),expected);assert_eq!(native_unicode_nowrap_endpoint(&p),expected);let a=p.runs.iter().find(|r|r.link.is_none()).unwrap();let b=p.runs.iter().find(|r|r.link.is_some()&&r.text!="\t").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(b.x,a.x+a.width());assert_eq!(p.link_at(b.x+1,b.y+1),Some("unicode-tab-destination"));
 }
}


#[test]
fn native_formfeed_nowrap_tab_preferred_thresholds_before_after_and_scalars(){
 for mode in ["pre","break-spaces nowrap"] {for tab in ["40px","4px","2.6px","0","2"] {for text in ["Ao<span>AV&#12;\t o</span>","Ao<span>AVé\t&#12;o</span>","Ao<span>AV😀&#12;\t o</span>"] {
  let(_,wide)=native_unicode_nowrap_page(text,mode,tab,"width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(text,mode,tab,"");assert_eq!(width(&d,&p),expected,"{mode}/{tab}/{text}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}}
}
#[test]
fn native_formfeed_nowrap_tab_preferred_nested_compatible_and_forced_lines(){
 for mode in ["pre","break-spaces nowrap"] {for text in ["Ao<span><em>AV&#12;\t o<i style='tab-size:20px'>\t😀</i></em></span>","Ao<span>AV&#12;\t o\n😀</span>","Ao<span>AV&#12;\t o<br>😀</span>","Ao<span>A\t V<i>é&#12;o\n😀\t A</i></span>"] {
  let(_,wide)=native_unicode_nowrap_page(text,mode,"40px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(text,mode,"40px","");assert_eq!(width(&d,&p),expected,"{mode}/{text}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}
}
#[test]
fn native_formfeed_nowrap_tab_preferred_utf8_and_kerning_chunk_boundaries(){
 for mode in ["pre","break-spaces nowrap"] {for bytes in [4093,4094,4095,4096,4097,8191] {for ending in ["&#12;AV","é&#12;AV","😀&#12;AV"] {
  let text=format!("o<span>{}{ending}\t o</span>","A".repeat(bytes));let(_,wide)=native_unicode_nowrap_page(&text,mode,"40px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(&text,mode,"40px","");assert_eq!(width(&d,&p),expected,"{mode}/{bytes}/{ending}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}}
}
#[test]
fn native_formfeed_nowrap_tab_preferred_authored_constraints(){
 for mode in ["pre","break-spaces nowrap"] {
  let text="Ao<span>AV&#12;\t o</span>";let(_,wide)=native_unicode_nowrap_page(text,mode,"40px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);for(rule,want)in[("",expected),("max-width:20px",20),("width:100px",100)] {let(d,p)=native_unicode_nowrap_page(text,mode,"40px",rule);assert_eq!(width(&d,&p),want,"{mode}/{rule}");}
 }
}
#[test]
fn native_formfeed_nowrap_tab_preferred_native_endpoint_baseline_and_link(){
 for mode in ["pre","break-spaces nowrap"] {
  let text="Ao<a href='native-formfeed-destination' style='font-size:16px'>AV&#12;\t o<span style='tab-size:20px'>\t😀</span></a>";let(_,wide)=native_unicode_nowrap_page(text,mode,"40px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(text,mode,"40px","");assert_eq!(width(&d,&p),expected);assert_eq!(native_unicode_nowrap_endpoint(&p),expected);let a=p.runs.iter().find(|r|r.link.is_none()).unwrap();let b=p.runs.iter().find(|r|r.link.is_some()&&r.text!="\t").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(b.x,a.x+a.width());assert_eq!(p.link_at(b.x+1,b.y+1),Some("native-formfeed-destination"));
 }
}


#[test]
fn native_formfeed_wrap_ascii_tab_preferred_intervals_before_and_after(){
 for mode in ["pre-wrap","break-spaces"] {for tab in ["40px","4px","2.6px","0","2"] {for text in ["Ao<span>AV&#12;\t o</span>","Ao<span>AV\t&#12;o</span>","Ao<span>&#12;AV\t o</span>"] {
  let(_,wide)=native_unicode_nowrap_page(text,mode,tab,"width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(text,mode,tab,"");assert_eq!(width(&d,&p),expected,"{mode}/{tab}/{text}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}}
}
#[test]
fn native_formfeed_wrap_ascii_tab_preferred_nested_and_forced_lines(){
 for mode in ["pre-wrap","break-spaces"] {for text in ["Ao<span><em>AV&#12;\t o<i style='tab-size:20px'>\t A</i></em></span>","Ao<span>AV&#12;\t o\nA</span>","Ao<span>AV&#12;\t o<br>A</span>","Ao<span>A\t V<i>A&#12;o\nV\t A</i></span>"] {
  let(_,wide)=native_unicode_nowrap_page(text,mode,"40px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(text,mode,"40px","");assert_eq!(width(&d,&p),expected,"{mode}/{text}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}
}
#[test]
fn native_formfeed_wrap_ascii_tab_preferred_chunk_boundaries(){
 for mode in ["pre-wrap","break-spaces"] {for bytes in [4093,4094,4095,4096,4097,8191] {
  let text=format!("o<span>{}&#12;AV\t o</span>","A".repeat(bytes));let(_,wide)=native_unicode_nowrap_page(&text,mode,"40px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(&text,mode,"40px","");assert_eq!(width(&d,&p),expected,"{mode}/{bytes}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}
}
#[test]
fn native_formfeed_wrap_ascii_tab_preferred_constraints_and_soft_wrap(){
 for mode in ["pre-wrap","break-spaces"] {
  let text="Ao<span>AV&#12;\t o</span>";let(_,wide)=native_unicode_nowrap_page(text,mode,"40px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);for(rule,want)in[("",expected),("width:100px",100),("max-width:20px",20)] {let(d,p)=native_unicode_nowrap_page(text,mode,"40px",rule);assert_eq!(width(&d,&p),want,"{mode}/{rule}");if rule=="max-width:20px" {assert!(p.runs.iter().map(|r|r.y).max()>p.runs.iter().map(|r|r.y).min());}}
 }
}
#[test]
fn native_formfeed_wrap_ascii_tab_preferred_baseline_and_link(){
 for mode in ["pre-wrap","break-spaces"] {
  let text="Ao<a href='wrapping-formfeed-destination' style='font-size:16px'>AV&#12;\t o<span style='tab-size:20px'>\t A</span></a>";let(_,wide)=native_unicode_nowrap_page(text,mode,"40px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(text,mode,"40px","");assert_eq!(width(&d,&p),expected);assert_eq!(native_unicode_nowrap_endpoint(&p),expected);let a=p.runs.iter().find(|r|r.link.is_none()).unwrap();let b=p.runs.iter().find(|r|r.link.is_some()&&r.text!="\t").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(b.x,a.x+a.width());assert_eq!(p.link_at(b.x+1,b.y+1),Some("wrapping-formfeed-destination"));
 }
}


#[test]
fn trailing_inline_margin_tab_preferred_bitmap_intervals(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for tab in ["40px","2.6px","0","2"] {for margin in [1,5,20] {
  let text=format!("ab<span style='margin-right:{margin}px'>cd\t e\tf</span>g");let(_,wide)=page(&text,"width:400px",&format!("tab-size:{tab};width:400px"),mode);let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=page(&text,"display:flex;width:400px",&format!("tab-size:{tab}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{tab}/{margin}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}}
}
#[test]
fn trailing_inline_margin_tab_preferred_nested_compatible_periods(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for text in ["ab<span style='margin-right:5px'><em>cd\t e\tf</em></span>g", "ab<span>cd\t e<i style='margin-right:5px;tab-size:20px'>\tf</i></span>g", "ab<span style='margin-right:5px'>cd\t e</span><i>\tf</i>g"] {
  let(_,wide)=page(text,"width:400px","tab-size:40px;width:400px",mode);let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=page(text,"display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),expected,"{mode}/{text}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}
}
#[test]
fn trailing_inline_margin_tab_preferred_forced_first_and_last_lines(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for text in ["ab<span style='margin-right:5px'>cd\t e\nf</span>g", "ab<span style='margin-right:5px'>cd\t e<br>f\tg</span>h", "ab<span>cd\t e<i style='margin-right:5px'>f\tg\nh</i></span>i"] {
  let(_,wide)=page(text,"width:400px","tab-size:40px;width:400px",mode);let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=page(text,"display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),expected,"{mode}/{text}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}
}
#[test]
fn trailing_inline_margin_tab_preferred_native_unicode_and_formfeed(){
 for (mode,text) in [("pre","Ao<span style='margin-right:5px'>AVé&#12;\t o</span>A"),("break-spaces nowrap","Ao<span style='margin-right:5px'>AV😀\t o</span>A"),("pre-wrap","Ao<span style='margin-right:5px'>AV&#12;\t o</span>A"),("break-spaces","Ao<span style='margin-right:5px'>AV\t o</span>A")] {for tab in ["40px","2.6px","0","2"] {
  let(_,wide)=native_unicode_nowrap_page(text,mode,tab,"width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(text,mode,tab,"");assert_eq!(width(&d,&p),expected,"{mode}/{tab}/{text}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}
}
#[test]
fn trailing_inline_margin_tab_preferred_authored_constraints(){
 for mode in ["pre-wrap","break-spaces"] {for(rule,expected)in[("",137),("max-width:110px",110),("width:160px",160)] {
  let(d,p)=page("ab<span style='margin-right:5px'>cd\t e\tf</span>","display:flex;width:400px",&format!("tab-size:40px;{rule}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{rule}");
 }}
}
#[test]
fn trailing_inline_margin_tab_preferred_native_baseline_and_link(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {
  let text="Ao<a href='trailing-margin-tab-destination' style='font-size:16px;margin-right:5px'>AV\t o</a>A";let(_,wide)=native_unicode_nowrap_page(text,mode,"40px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(text,mode,"40px","");assert_eq!(width(&d,&p),expected);assert_eq!(native_unicode_nowrap_endpoint(&p),expected);let a=p.runs.iter().find(|r|r.link.is_none()).unwrap();let b=p.runs.iter().find(|r|r.link.is_some()&&r.text!="\t").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(b.x,a.x+a.width());assert_eq!(p.link_at(b.x+1,b.y+1),Some("trailing-margin-tab-destination"));let last=p.runs.last().unwrap();let previous=&p.runs[p.runs.len()-2];assert_eq!(last.x,previous.x+previous.width()+5);
 }
}

#[test]
fn trailing_inline_margin_tab_preferred_leading_and_negative_paths_explicit(){
 for mode in ["pre-wrap","break-spaces"] {for (left,right,expected) in [(2,5,137),(0,-5,127),(-2,5,119)] {
  let text=format!("ab<span style='margin-left:{left}px;margin-right:{right}px'>cd\t e\tf</span>");let(d,p)=page(&text,"display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),expected,"{mode}/{left}/{right}");if left==0&&right<0 {let(_,wide)=page(&text,"width:400px","tab-size:40px;width:400px",mode);let last=wide.runs.last().unwrap();assert_eq!(last.x+last.width()+right,expected);}
 }}
}

#[test]
fn leading_inline_margin_tab_preferred_bitmap_intervals(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for tab in ["40px","2.6px","0","2"] {for margin in [1,5,20] {
  let text=format!("ab<span style='margin-left:{margin}px;margin-right:5px'>cd\t e\tf</span>g");let(_,wide)=page(&text,"width:400px",&format!("tab-size:{tab};width:400px"),mode);let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=page(&text,"display:flex;width:400px",&format!("tab-size:{tab}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{tab}/{margin}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}}
}
#[test]
fn leading_inline_margin_tab_preferred_nested_compatible_periods(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for text in ["ab<span style='margin-left:3px;margin-right:5px'><em>cd\t e\tf</em></span>g", "ab<span>cd\t e<i style='margin-left:3px;margin-right:5px;tab-size:20px'>\tf</i></span>g", "ab<span style='margin-left:3px;margin-right:5px'>cd\t e</span><i>\tf</i>g"] {
  let(_,wide)=page(text,"width:400px","tab-size:40px;width:400px",mode);let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=page(text,"display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),expected,"{mode}/{text}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}
}
#[test]
fn leading_inline_margin_tab_preferred_forced_first_and_last_lines(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for text in ["ab<span style='margin-left:3px;margin-right:5px'>cd\t e\nf</span>g", "ab<span style='margin-left:3px;margin-right:5px'>cd\t e<br>f\tg</span>h", "ab<span>cd\t e<i style='margin-left:3px;margin-right:5px'>f\tg\nh</i></span>i"] {
  let(_,wide)=page(text,"width:400px","tab-size:40px;width:400px",mode);let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=page(text,"display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),expected,"{mode}/{text}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}
}
#[test]
fn leading_inline_margin_tab_preferred_native_unicode_and_formfeed(){
 for (mode,text) in [("pre","Ao<span style='margin-left:3px;margin-right:5px'>AVé&#12;\t o</span>A"),("break-spaces nowrap","Ao<span style='margin-left:3px;margin-right:5px'>AV😀\t o</span>A"),("pre-wrap","Ao<span style='margin-left:3px;margin-right:5px'>AV&#12;\t o</span>A"),("break-spaces","Ao<span style='margin-left:3px;margin-right:5px'>AV\t o</span>A")] {for tab in ["40px","2.6px","0","2"] {
  let(_,wide)=native_unicode_nowrap_page(text,mode,tab,"width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(text,mode,tab,"");assert_eq!(width(&d,&p),expected,"{mode}/{tab}/{text}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}
}
#[test]
fn leading_inline_margin_tab_preferred_authored_constraints(){
 for mode in ["pre-wrap","break-spaces"] {for(rule,expected)in[("",137),("max-width:110px",110),("width:160px",160)] {
  let(d,p)=page("ab<span style='margin-left:3px;margin-right:5px'>cd\t e\tf</span>","display:flex;width:400px",&format!("tab-size:40px;{rule}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{rule}");
 }}
}
#[test]
fn leading_inline_margin_tab_preferred_native_baseline_and_link(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {
  let text="Ao<a href='leading-margin-tab-destination' style='font-size:16px;margin-left:3px;margin-right:5px'>AV\t o</a>A";let(_,wide)=native_unicode_nowrap_page(text,mode,"40px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(text,mode,"40px","");assert_eq!(width(&d,&p),expected);assert_eq!(native_unicode_nowrap_endpoint(&p),expected);let a=p.runs.iter().find(|r|r.link.is_none()).unwrap();let b=p.runs.iter().find(|r|r.link.is_some()&&r.text!="\t").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(b.x,a.x+a.width()+3);assert_eq!(p.link_at(b.x+1,b.y+1),Some("leading-margin-tab-destination"));let last=p.runs.last().unwrap();let previous=&p.runs[p.runs.len()-2];assert_eq!(last.x,previous.x+previous.width()+5);
 }
}

#[test]
fn leading_inline_margin_tab_preferred_bounds_old_native_minimum_contribution(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 let d=crate::html::parse("<style>html,body{margin:0;padding:0}body{font:1px Geometry;white-space:break-spaces;tab-size:40px}#row{display:flex;width:1px}</style><body><div id=row><div id=box>Ao<span style='margin-left:3px;margin-right:5px'>AV\t o</span>A</div></div></body>");
 let p=build_viewport_with_fonts(&d,400,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);assert_eq!(width(&d,&p),46);assert_eq!(p.runs.iter().map(|r|r.text.as_str()).collect::<String>(),"AoAV\t oA");
}

#[test]
fn leading_inline_margin_tab_preferred_native_forced_minimum_contribution(){
 for text in ["Ao<span style='margin-left:3px;margin-right:5px'>AV\t o\nA</span>A", "Ao<span style='margin-left:3px;margin-right:5px'>AV\t o<br>A</span>A", "Ao<span>AV\t o<i style='margin-left:3px;margin-right:5px'>AV\t o\nA</i></span>A"] {
  let(_,wide)=native_unicode_nowrap_page(text,"break-spaces","40px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(text,"break-spaces","40px","");assert_eq!(width(&d,&p),expected,"{text}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }
}

#[test]
fn leading_inline_margin_tab_preferred_forced_dominant_middle_and_last_lines(){
 for (middle,last) in [(100,1),(1,100),(100,100)] {
  let text=format!("Ao<span style='margin-left:3px;margin-right:5px'>AV\t o\n{}\n{}</span>A","A".repeat(middle),"A".repeat(last));let(_,wide)=native_unicode_nowrap_page(&text,"break-spaces","40px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(&text,"break-spaces","40px","");assert_eq!(width(&d,&p),expected,"{middle}/{last}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }
}


#[test]
fn trailing_inline_edge_tab_preferred_bitmap_intervals(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for tab in ["40px","2.6px","0","2"] {for edge in ["padding-right:5px","border-right:5px solid red","padding-right:3px;border-right:2px solid red"] {
  let text=format!("ab<span style='{edge}'>cd\t e\tf</span>g");let(_,wide)=page(&text,"width:400px",&format!("tab-size:{tab};width:400px"),mode);let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=page(&text,"display:flex;width:400px",&format!("tab-size:{tab}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{tab}/{edge}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}}
}
#[test]
fn trailing_inline_edge_tab_preferred_nested_compatible_periods(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for text in ["ab<span style='padding-right:5px'><em>cd\t e\tf</em></span>g", "ab<span>cd\t e<i style='border-right:5px solid red;tab-size:20px'>\tf</i></span>g", "ab<span style='padding-right:3px;border-right:2px solid red'>cd\t e</span><i>\tf</i>g"] {
  let(_,wide)=page(text,"width:400px","tab-size:40px;width:400px",mode);let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=page(text,"display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),expected,"{mode}/{text}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}
}
#[test]
fn trailing_inline_edge_tab_preferred_forced_first_and_last_lines(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for text in ["ab<span style='padding-right:5px'>cd\t e\nf</span>g", "ab<span style='border-right:5px solid red'>cd\t e<br>f\tg</span>h", "ab<span>cd\t e<i style='padding-right:3px;border-right:2px solid red'>f\tg\nh</i></span>i"] {
  let(_,wide)=page(text,"width:400px","tab-size:40px;width:400px",mode);let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=page(text,"display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),expected,"{mode}/{text}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}
}
#[test]
fn trailing_inline_edge_tab_preferred_native_unicode_formfeed_and_forced_lines(){
 for (mode,text) in [("pre","Ao<span style='padding-right:5px'>AVé&#12;\t o</span>A"),("break-spaces nowrap","Ao<span style='border-right:5px solid red'>AV😀\t o</span>A"),("pre-wrap","Ao<span style='padding-right:5px'>AV&#12;\t o</span>A"),("break-spaces","Ao<span style='padding-right:3px;border-right:2px solid red'>AV\t o</span>A"),("break-spaces","Ao<span style='padding-right:5px'>AV\t o\nA</span>A"),("pre-wrap","Ao<span style='border-right:5px solid red'>AV\t o<br>A</span>A")] {for tab in ["40px","2.6px","0","2"] {
  let(_,wide)=native_unicode_nowrap_page(text,mode,tab,"width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(text,mode,tab,"");assert_eq!(width(&d,&p),expected,"{mode}/{tab}/{text}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}
}
#[test]
fn trailing_inline_edge_tab_preferred_authored_constraints(){
 for mode in ["pre-wrap","break-spaces"] {for(rule,expected)in[("",137),("max-width:110px",110),("width:160px",160)] {
  let(d,p)=page("ab<span style='padding-right:3px;border-right:2px solid red'>cd\t e\tf</span>","display:flex;width:400px",&format!("tab-size:40px;{rule}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{rule}");
 }}
}
#[test]
fn trailing_inline_edge_tab_preferred_native_bounds_baseline_and_link(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for edge in ["padding-right:5px","border-right:5px solid red","padding-right:3px;border-right:2px solid red"] {
  let text=format!("Ao<a id=piece href='trailing-edge-tab-destination' style='font-size:16px;{edge}'>AV\t o</a>A");let(_,wide)=native_unicode_nowrap_page(&text,mode,"40px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(&text,mode,"40px","");assert_eq!(width(&d,&p),expected);assert_eq!(native_unicode_nowrap_endpoint(&p),expected);let a=p.runs.iter().find(|r|r.link.is_none()).unwrap();let b=p.runs.iter().find(|r|r.link.is_some()&&r.text!="\t").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(b.x,a.x+a.width());assert_eq!(p.link_at(b.x+1,b.y+1),Some("trailing-edge-tab-destination"));let last=p.runs.last().unwrap();let previous=&p.runs[p.runs.len()-2];assert_eq!(last.x,previous.x+previous.width()+5);let piece=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("piece")).unwrap();let bounds=p.items.iter().find_map(|item|match item {PaintItem::HitBox{node,x,width,..} if *node==piece=>Some((*x,*width)),_=>None}).expect("actual decorated link fragment");assert_eq!(bounds.0,b.x);assert_eq!(bounds.0+bounds.1,last.x);
 }}
}

#[test]
fn leading_inline_edge_tab_preferred_bitmap_intervals(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for tab in ["40px","2.6px","0","2"] {for edge in ["padding-left:3px;padding-right:5px","border-left:3px solid red;border-right:5px solid red","padding-left:2px;border-left:1px solid red;padding-right:3px;border-right:2px solid red"] {
  let text=format!("ab<span style='{edge}'>cd\t e\tf</span>g");let(_,wide)=page(&text,"width:400px",&format!("tab-size:{tab};width:400px"),mode);let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=page(&text,"display:flex;width:400px",&format!("tab-size:{tab}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{tab}/{edge}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}}
}
#[test]
fn leading_inline_edge_tab_preferred_nested_compatible_periods(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for text in ["ab<span style='padding-left:3px;padding-right:5px'><em>cd\t e\tf</em></span>g", "ab<span>cd\t e<i style='border-left:3px solid red;border-right:5px solid red;tab-size:20px'>\tf</i></span>g", "ab<span style='padding-left:2px;border-left:1px solid red;padding-right:3px;border-right:2px solid red'>cd\t e</span><i>\tf</i>g"] {
  let(_,wide)=page(text,"width:400px","tab-size:40px;width:400px",mode);let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=page(text,"display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),expected,"{mode}/{text}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}
}
#[test]
fn leading_inline_edge_tab_preferred_forced_first_and_last_lines(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for text in ["ab<span style='padding-left:3px;padding-right:5px'>cd\t e\nf</span>g", "ab<span style='border-left:3px solid red;border-right:5px solid red'>cd\t e<br>f\tg</span>h", "ab<span>cd\t e<i style='padding-left:2px;border-left:1px solid red;padding-right:3px;border-right:2px solid red'>f\tg\nh</i></span>i"] {
  let(_,wide)=page(text,"width:400px","tab-size:40px;width:400px",mode);let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=page(text,"display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),expected,"{mode}/{text}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}
}
#[test]
fn leading_inline_edge_tab_preferred_native_unicode_formfeed_and_forced_lines(){
 for (mode,text) in [("pre","Ao<span style='padding-left:3px;padding-right:5px'>AVé&#12;\t o</span>A"),("break-spaces nowrap","Ao<span style='border-left:3px solid red;border-right:5px solid red'>AV😀\t o</span>A"),("pre-wrap","Ao<span style='padding-left:3px;padding-right:5px'>AV&#12;\t o</span>A"),("break-spaces","Ao<span style='padding-left:2px;border-left:1px solid red;padding-right:3px;border-right:2px solid red'>AV\t o</span>A"),("break-spaces","Ao<span style='padding-left:3px;padding-right:5px'>AV\t o\nA</span>A"),("pre-wrap","Ao<span style='border-left:3px solid red;border-right:5px solid red'>AV\t o<br>A</span>A")] {for tab in ["40px","2.6px","0","2"] {
  let(_,wide)=native_unicode_nowrap_page(text,mode,tab,"width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(text,mode,tab,"");assert_eq!(width(&d,&p),expected,"{mode}/{tab}/{text}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}
}
#[test]
fn leading_inline_edge_tab_preferred_authored_constraints(){
 for mode in ["pre-wrap","break-spaces"] {for(rule,expected)in[("",137),("max-width:110px",110),("width:160px",160)] {
  let(d,p)=page("ab<span style='padding-left:2px;border-left:1px solid red;padding-right:3px;border-right:2px solid red'>cd\t e\tf</span>","display:flex;width:400px",&format!("tab-size:40px;{rule}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{rule}");
 }}
}
#[test]
fn leading_inline_edge_tab_preferred_native_bounds_baseline_and_link(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for edge in ["padding-left:3px;padding-right:5px","border-left:3px solid red;border-right:5px solid red","padding-left:2px;border-left:1px solid red;padding-right:3px;border-right:2px solid red"] {
  let text=format!("Ao<a id=piece href='leading-edge-tab-destination' style='font-size:16px;{edge}'>AV\t o</a>A");let(_,wide)=native_unicode_nowrap_page(&text,mode,"40px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(&text,mode,"40px","");assert_eq!(width(&d,&p),expected);assert_eq!(native_unicode_nowrap_endpoint(&p),expected);let a=p.runs.iter().find(|r|r.link.is_none()).unwrap();let b=p.runs.iter().find(|r|r.link.is_some()&&r.text!="\t").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(b.x,a.x+a.width()+3);assert_eq!(p.link_at(b.x+1,b.y+1),Some("leading-edge-tab-destination"));let last=p.runs.last().unwrap();let previous=&p.runs[p.runs.len()-2];assert_eq!(last.x,previous.x+previous.width()+5);let piece=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("piece")).unwrap();let bounds=p.items.iter().find_map(|item|match item {PaintItem::HitBox{node,x,width,..} if *node==piece=>Some((*x,*width)),_=>None}).expect("actual decorated link fragment");assert_eq!(bounds.0,b.x-3);assert_eq!(bounds.0+bounds.1,last.x);
 }}
}

#[test]
fn leading_inline_edge_tab_preferred_forced_dominant_middle_and_last_lines(){
 for (middle,last) in [(100,1),(1,100),(100,100)] {
  let text=format!("Ao<span style='padding-left:2px;border-left:1px solid red;padding-right:3px;border-right:2px solid red'>AV\t o\n{}\n{}</span>A","A".repeat(middle),"A".repeat(last));let(_,wide)=native_unicode_nowrap_page(&text,"break-spaces","40px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(&text,"break-spaces","40px","");assert_eq!(width(&d,&p),expected,"{middle}/{last}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }
}

#[test]
fn native_unicode_wrap_tab_preferred_threshold_zero_numeric_and_scalars(){
 for mode in ["pre-wrap","break-spaces"] {for tab in ["4px","2px","2.6px","0","2"] {for scalar in ["é","😀","中","\u{0301}","\u{00a0}"] {
  let text=format!("Ao<span>AV{scalar}\t o</span>");let(_,wide)=native_unicode_nowrap_page(&text,mode,tab,"width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(&text,mode,tab,"");assert_eq!(width(&d,&p),expected,"{mode}/{tab}/{scalar}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}}
}
#[test]
fn native_unicode_wrap_tab_preferred_nested_forced_lines_and_resets(){
 for mode in ["pre-wrap","break-spaces"] {for text in ["Ao<span><em>AVé\t o<i style='tab-size:2px'>\t😀</i></em></span>","Ao<span>AVé\t o\r\n😀</span>","Ao<span>A\t V<i>é o\n😀\t A</i></span>","Ao<span>AVé\t o<br>😀</span>"] {
  let(_,wide)=native_unicode_nowrap_page(text,mode,"4px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(text,mode,"4px","");assert_eq!(width(&d,&p),expected,"{mode}/{text}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}
}
#[test]
fn native_unicode_wrap_tab_preferred_utf8_chunk_boundaries(){
 for mode in ["pre-wrap","break-spaces"] {for scalar in ["é","😀"] {for bytes in [4093,4094,4095,4096,4097,8191] {
  let prefix="A".repeat(bytes);let text=format!("o<span>{prefix}{scalar}AV\t o</span>");let(_,wide)=native_unicode_nowrap_page(&text,mode,"4px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(&text,mode,"4px","");assert_eq!(width(&d,&p),expected,"{mode}/{scalar}/{bytes}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);assert!(p.runs.iter().filter(|r|r.text!="\t").all(|r|r.text.len()<4100));
 }}}
}
#[test]
fn native_unicode_wrap_tab_preferred_constraints(){
 for mode in ["pre-wrap","break-spaces"] {
  let text="Ao<span>AVé\t o</span>";let(_,wide)=native_unicode_nowrap_page(text,mode,"40px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);
  for (rule,want) in [("",expected),("max-width:20px",20),("width:100px",100)] {let(d,p)=native_unicode_nowrap_page(text,mode,"40px",rule);assert_eq!(width(&d,&p),want,"{mode}/{rule}");}
 }
}
#[test]
fn native_unicode_wrap_tab_preferred_endpoint_baseline_and_link(){
 for mode in ["pre-wrap","break-spaces"] {
  let text="Ao<a href='unicode-tab-destination' style='font-size:16px'>AVé\t o<span style='tab-size:20px'>\t😀</span></a>";let(_,wide)=native_unicode_nowrap_page(text,mode,"40px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(text,mode,"40px","");assert_eq!(width(&d,&p),expected);assert_eq!(native_unicode_nowrap_endpoint(&p),expected);let a=p.runs.iter().find(|r|r.link.is_none()).unwrap();let b=p.runs.iter().find(|r|r.link.is_some()&&r.text!="\t").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(b.x,a.x+a.width());assert_eq!(p.link_at(b.x+1,b.y+1),Some("unicode-tab-destination"));
 }
}

#[test]
fn native_unicode_wrap_tab_preferred_constraints_keep_existing_soft_wrap_path(){
 for mode in ["pre-wrap","break-spaces"] {for rule in ["width:3px","max-width:3px"] {
  let(d,p)=native_unicode_nowrap_page("Ao<span>AVé\t o</span>",mode,"40px",rule);assert_eq!(width(&d,&p),3,"{mode}/{rule}");assert!(p.runs.iter().map(|r|r.y).max()>p.runs.iter().map(|r|r.y).min());assert_eq!(p.runs.iter().map(|r|r.text.as_str()).collect::<String>(),"AoAVé\t o");
 }}
}

#[test]
fn native_formfeed_wrap_unicode_tab_preferred_thresholds_before_after_and_scalars(){
 for mode in ["pre-wrap","break-spaces"] {for tab in ["40px","4px","2.6px","0","2"] {for text in ["Ao<span>AVé&#12;\t o</span>","Ao<span>AVé\t&#12;o</span>","Ao<span>AV😀&#12;\t o</span>"] {
  let(_,wide)=native_unicode_nowrap_page(text,mode,tab,"width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(text,mode,tab,"");assert_eq!(width(&d,&p),expected,"{mode}/{tab}/{text}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}}
}
#[test]
fn native_formfeed_wrap_unicode_tab_preferred_nested_compatible_and_forced_lines(){
 for mode in ["pre-wrap","break-spaces"] {for text in ["Ao<span><em>AVé&#12;\t o<i style='tab-size:20px'>\t😀</i></em></span>","Ao<span>AVé&#12;\t o\n😀</span>","Ao<span>AVé&#12;\t o<br>😀</span>","Ao<span>A\t V<i>é&#12;o\n😀\t A</i></span>"] {
  let(_,wide)=native_unicode_nowrap_page(text,mode,"40px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(text,mode,"40px","");assert_eq!(width(&d,&p),expected,"{mode}/{text}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}
}
#[test]
fn native_formfeed_wrap_unicode_tab_preferred_utf8_and_kerning_chunk_boundaries(){
 for mode in ["pre-wrap","break-spaces"] {for bytes in [4093,4094,4095,4096,4097,8191] {for ending in ["&#12;AV","é&#12;AV","😀&#12;AV"] {
  let text=format!("o<span>{}{ending}\t o</span>","A".repeat(bytes));let(_,wide)=native_unicode_nowrap_page(&text,mode,"40px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(&text,mode,"40px","");assert_eq!(width(&d,&p),expected,"{mode}/{bytes}/{ending}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}}
}
#[test]
fn native_formfeed_wrap_unicode_tab_preferred_authored_constraints(){
 for mode in ["pre-wrap","break-spaces"] {
  let text="Ao<span>AVé&#12;\t o</span>";let(_,wide)=native_unicode_nowrap_page(text,mode,"40px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);for(rule,want)in[("",expected),("max-width:20px",20),("width:100px",100)] {let(d,p)=native_unicode_nowrap_page(text,mode,"40px",rule);assert_eq!(width(&d,&p),want,"{mode}/{rule}");}
 }
}
#[test]
fn native_formfeed_wrap_unicode_tab_preferred_native_endpoint_baseline_and_link(){
 for mode in ["pre-wrap","break-spaces"] {
  let text="Ao<a href='native-formfeed-destination' style='font-size:16px'>AVé&#12;\t o<span style='tab-size:20px'>\t😀</span></a>";let(_,wide)=native_unicode_nowrap_page(text,mode,"40px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=native_unicode_nowrap_page(text,mode,"40px","");assert_eq!(width(&d,&p),expected);assert_eq!(native_unicode_nowrap_endpoint(&p),expected);let a=p.runs.iter().find(|r|r.link.is_none()).unwrap();let b=p.runs.iter().find(|r|r.link.is_some()&&r.text!="\t").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(b.x,a.x+a.width());assert_eq!(p.link_at(b.x+1,b.y+1),Some("native-formfeed-destination"));
 }
}

#[test]
fn native_formfeed_wrap_unicode_tab_preferred_narrow_width_keeps_text_and_soft_wrap(){
 for mode in ["pre-wrap","break-spaces"] {for rule in ["width:3px","max-width:3px"] {
  let(d,p)=native_unicode_nowrap_page("Ao<span>AVé&#12;\t o</span>",mode,"40px",rule);assert_eq!(width(&d,&p),3,"{mode}/{rule}");assert!(p.runs.iter().map(|r|r.y).max()>p.runs.iter().map(|r|r.y).min());assert_eq!(p.runs.iter().map(|r|r.text.as_str()).collect::<String>(),"AoAVé\u{000c}\t o");
 }}
}

#[test]
fn negative_trailing_margin_tab_preferred_bitmap_intervals(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for tab in ["40px","2.6px","0","2"] {for margin in [-1,-5,-10] {
  let text=format!("ab<span style='margin-right:{margin}px'>cd\t e\tf</span>g");let(_,wide)=page(&text,"width:400px",&format!("tab-size:{tab};width:400px"),mode);let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=page(&text,"display:flex;width:400px",&format!("tab-size:{tab}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{tab}/{margin}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}}
}
#[test]
fn negative_trailing_margin_tab_preferred_nested_and_forced(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for text in ["ab<span style='margin-right:-5px'><em>cd\t e\tf</em></span>g","ab<span style='margin-right:-5px'>cd\t e\nf</span>g","ab<span>cd\t e<i style='margin-right:-5px;tab-size:20px'>f\tg<br>h</i></span>i"] {
  let(_,wide)=page(text,"width:400px","tab-size:40px;width:400px",mode);let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=page(text,"display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),expected,"{mode}/{text}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}
}
#[test]
fn negative_trailing_margin_tab_preferred_native_unicode_formfeed(){
 // Give the forced last line a positive post-margin advance and make the
 // final suffix dominate earlier ink, so max ink is also the final pen.
 let texts=[format!("Ao<span style='margin-right:-5px'>AVé&#12;\t o</span>{}","A".repeat(200)),format!("Ao<span style='margin-right:-5px'>AV😀\t o<br>{}</span>{}","A".repeat(80),"A".repeat(200))];
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for text in &texts {
  let(_,wide)=native_unicode_nowrap_page(text,mode,"40px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let last=wide.runs.last().unwrap();assert_eq!(expected,last.x+last.width());let(d,p)=native_unicode_nowrap_page(text,mode,"40px","");assert_eq!(width(&d,&p),expected,"{mode}/{text}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}
}

#[test]
fn negative_trailing_margin_tab_preferred_authored_constraints(){
 for mode in ["pre-wrap","break-spaces"] {for(rule,expected)in[("",139),("max-width:110px",110),("width:160px",160)] {
  let(d,p)=page("ab<span style='margin-right:-5px'>cd\t e\tf</span>g","display:flex;width:400px",&format!("tab-size:40px;{rule}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{rule}");
 }}
}
#[test]
fn negative_trailing_margin_tab_preferred_native_baseline_and_link(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {
  let text="Ao<a href='negative-trailing-destination' style='font-size:16px;margin-right:-1px'>AVé\t o</a>AAAAAAAAAAAAAAAAAAAA";let(_,wide)=native_unicode_nowrap_page(text,mode,"40px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let last=wide.runs.last().unwrap();assert_eq!(expected,last.x+last.width());let(d,p)=native_unicode_nowrap_page(text,mode,"40px","");assert_eq!(width(&d,&p),expected);assert_eq!(native_unicode_nowrap_endpoint(&p),expected);let a=p.runs.iter().find(|r|r.link.is_none()).unwrap();let b=p.runs.iter().find(|r|r.link.is_some()&&r.text!="\t").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(b.x,a.x+a.width());assert_eq!(p.link_at(b.x+1,b.y+1),Some("negative-trailing-destination"));let tail=p.runs.last().unwrap();let previous=&p.runs[p.runs.len()-2];assert_eq!(tail.x,previous.x+previous.width()-1);
 }
}

#[test]
fn negative_trailing_margin_tab_preferred_nonpositive_translation_stays_partial(){
 for (margin,legacy) in [(-30,58),(-40,48)] {
  let text=format!("ab<span style='margin-right:{margin}px'>\t</span>gg");let(d,p)=page(&text,"display:flex;width:400px","tab-size:40px","pre");assert_eq!(width(&d,&p),legacy);
  // The backwards pen still has no intrinsic descriptor. Preserve the
  // exclusion, with an independent placement witness of the remaining gap.
  let(_,wide)=page(&text,"width:400px","tab-size:40px;width:400px","pre");let tail=wide.runs.last().unwrap();assert_eq!(tail.x+tail.width(),64+margin);assert_ne!(legacy,tail.x+tail.width());
 }
}

#[test]
fn signed_inline_margin_tab_preferred_bitmap_intervals(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for tab in ["40px","2.6px","0","2"] {for (left,margin) in [(1,-1),(3,-5),(20,-10)] {
  let text=format!("ab<span style='margin-left:{left}px;margin-right:{margin}px'>cd\t e\tf</span>g");let(_,wide)=page(&text,"width:400px",&format!("tab-size:{tab};width:400px"),mode);let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=page(&text,"display:flex;width:400px",&format!("tab-size:{tab}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{tab}/{margin}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}}
}
#[test]
fn signed_inline_margin_tab_preferred_nested_and_forced(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for text in ["ab<span style='margin-left:3px;margin-right:-5px'><em>cd\t e\tf</em></span>g","ab<span style='margin-left:3px;margin-right:-5px'>cd\t e\nf</span>g","ab<span>cd\t e<i style='margin-left:3px;margin-right:-5px;tab-size:20px'>f\tg<br>h</i></span>i"] {
  let(_,wide)=page(text,"width:400px","tab-size:40px;width:400px",mode);let expected=native_unicode_nowrap_endpoint(&wide);let(d,p)=page(text,"display:flex;width:400px","tab-size:40px",mode);assert_eq!(width(&d,&p),expected,"{mode}/{text}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}
}
#[test]
fn signed_inline_margin_tab_preferred_native_unicode_formfeed(){
 // Give the forced last line a positive post-margin advance and make the
 // final suffix dominate earlier ink, so max ink is also the final pen.
 let texts=[format!("Ao<span style='margin-left:3px;margin-right:-5px'>AVé&#12;\t o</span>{}","A".repeat(200)),format!("Ao<span style='margin-left:3px;margin-right:-5px'>AV😀\t o<br>{}</span>{}","A".repeat(80),"A".repeat(200))];
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for text in &texts {
  let(_,wide)=native_unicode_nowrap_page(text,mode,"40px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let last=wide.runs.last().unwrap();assert_eq!(expected,last.x+last.width());let(d,p)=native_unicode_nowrap_page(text,mode,"40px","");assert_eq!(width(&d,&p),expected,"{mode}/{text}");assert_eq!(native_unicode_nowrap_endpoint(&p),expected);
 }}
}


#[test]
fn signed_inline_margin_tab_preferred_authored_constraints(){
 for mode in ["pre-wrap","break-spaces"] {for(rule,expected)in[("",139),("max-width:110px",110),("width:160px",160)] {
  let(d,p)=page("ab<span style='margin-left:3px;margin-right:-5px'>cd\t e\tf</span>g","display:flex;width:400px",&format!("tab-size:40px;{rule}"),mode);assert_eq!(width(&d,&p),expected,"{mode}/{rule}");
 }}
}
#[test]
fn signed_inline_margin_tab_preferred_native_baseline_and_link(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {
  let text="Ao<a href='signed-margin-destination' style='font-size:16px;margin-left:3px;margin-right:-1px'>AVé\t o</a>AAAAAAAAAAAAAAAAAAAA";let(_,wide)=native_unicode_nowrap_page(text,mode,"40px","width:30000px");let expected=native_unicode_nowrap_endpoint(&wide);let last=wide.runs.last().unwrap();assert_eq!(expected,last.x+last.width());let(d,p)=native_unicode_nowrap_page(text,mode,"40px","");assert_eq!(width(&d,&p),expected);assert_eq!(native_unicode_nowrap_endpoint(&p),expected);let a=p.runs.iter().find(|r|r.link.is_none()).unwrap();let b=p.runs.iter().find(|r|r.link.is_some()&&r.text!="\t").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(b.x,a.x+a.width()+3);assert_eq!(p.link_at(b.x+1,b.y+1),Some("signed-margin-destination"));let tail=p.runs.last().unwrap();let previous=&p.runs[p.runs.len()-2];assert_eq!(tail.x,previous.x+previous.width()-1);
 }
}

#[test]
fn signed_inline_margin_tab_preferred_caps_small_font_minimum(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for row in [1,30000] {
  let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font:1px Geometry;white-space:break-spaces;tab-size:40px}}#row{{display:flex;width:{row}px}}</style><body><div id=row><div id=box>Ao<span style='margin-left:3px;margin-right:-1px'>AV\t o</span>A</div></div></body>"));let p=build_viewport_with_fonts(&d,400,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);assert_eq!(width(&d,&p),if row==1{40}else{41},"{row}");assert_eq!(p.runs.iter().map(|r|r.text.as_str()).collect::<String>(),"AoAV\t oA");if row==30000{let last=p.runs.last().unwrap();assert_eq!(last.x+last.width(),41);}
 }
}
