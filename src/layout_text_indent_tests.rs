//! Original observable native horizontal indentation witnesses.
use super::*;
fn page(body:&str,zoom:f32)->(crate::html::Document,Layout) {
 let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0;font-size:16px}}#host{{margin-left:80px;width:200px;line-height:24px}}</style>{body}"));
 let p=build_viewport(&d,640,360,zoom,&HashMap::new(),&HashMap::new());(d,p)
}
fn run<'a>(d:&crate::html::Document,p:&'a Layout,id:&str)->&'a TextRun {
 let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(id)).unwrap();p.runs.iter().find(|r|d.nodes[n].children.contains(&r.node)&&!r.text.is_empty()).unwrap()
}
#[test]
fn text_indent_native_original_signed_lengths_percentage_calc_and_zoom() {
 for(value,offset)in[("24px",24),("-24px",-24),("10%",20),("-10%",-20),("2em",32),("calc(10% + 8px)",28)] {
  for zoom in [0.5,1.0,2.0] {
   let(d,p)=page(&format!("<div id=host style='text-indent:{value}'><a id=a href='#next'>AAA</a></div>"),zoom);let a=run(&d,&p,"a");assert_eq!(a.x,((80+offset)as f32*zoom).round()as i32,"{value}/{zoom}");assert_eq!(p.link_at(a.x+1,a.y+1),Some("#next"));
  }
 }
}
#[test]
fn text_indent_native_original_soft_forced_and_hanging_line_selection() {
 for(flags,expected)in[
 ("",[(104,0),(80,24),(80,48),(128,48),(80,72)]),
 ("each-line",[(104,0),(80,24),(104,48),(80,72),(128,72)]),
 ("hanging",[(80,0),(128,0),(104,24),(104,48),(104,72)]),
 ("hanging each-line",[(80,0),(128,0),(80,24),(128,24),(104,48)])] {
  let(d,p)=page(&format!("<div id=host style='width:100px;text-indent:24px {flags}'><span id=a>AAA</span> <span id=b>BBB</span><br><span id=c>CCC</span> <span id=d>DDD</span> <span id=e>EEE</span></div>"),1.0);
  for(id,xy)in["a","b","c","d","e"].into_iter().zip(expected){let a=run(&d,&p,id);assert_eq!((a.x,a.y),(xy.0,xy.1+3),"{flags}/{id} glyph top includes existing half-leading");}
 }
}
#[test]
fn text_indent_native_original_computed_inheritance_variables_and_invalid_defaults() {
 let source="<div id=host style='font-size:20px;text-indent:2em;--Indent:12px'><div style='font-size:10px'><span id=em>AAA</span></div><div style='text-indent:var(--Indent)'><span id=variable>AAA</span></div><div style='text-indent:9px;text-indent:var(--missing)'><span id=invalid>AAA</span></div><div style='text-indent:initial'><span id=initial>AAA</span></div><div style='text-indent:unset'><span id=unset>AAA</span></div><div style='text-indent:16px;text-indent:bad!important'><span id=literal>AAA</span></div></div>";
 let(d,p)=page(source,1.0);for(id,x)in[("em",120),("variable",92),("invalid",120),("initial",80),("unset",120),("literal",96)] {assert_eq!(run(&d,&p,id).x,x,"{id}");}
 let(d,p)=page("<div id=host style='width:400px;text-indent:10%'><div style='width:200px'><span id=percent>AAA</span></div></div>",1.0);assert_eq!(run(&d,&p,"percent").x,100);
}
#[test]
fn text_indent_native_original_inline_block_intrinsic_percentage_zero_and_absolute_contribution() {
 for(value,width,x)in[("50%",36,98),("24px",60,104)] {
  let(d,p)=page(&format!("<div id=host><span id=box style='display:inline-block;text-indent:{value};white-space:nowrap'><span id=a>AAA</span></span></div>"),1.0);
  let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("box")).unwrap();assert_eq!(p.border_rects[n].as_ref().unwrap().width,width,"{value} intrinsic");assert_eq!(run(&d,&p,"a").x,x,"{value} layout");
 }
}
#[test]
fn text_indent_native_original_alignment_and_nested_first_formatted_line() {
 for(align,expected)in[("left",104),("center",174),("right",244)] {
  let(d,p)=page(&format!("<div id=host style='text-indent:24px;text-align:{align}'><span id=a>AAA</span></div>"),1.0);assert_eq!(run(&d,&p,"a").x,expected,"{align}");
 }
 let(d,p)=page("<div id=host style='text-indent:24px'><div><span id=first>AAA</span></div><span id=tail>BBB</span></div>",1.0);assert_eq!(run(&d,&p,"first").x,104);assert_eq!(run(&d,&p,"tail").x,80);
}
#[test]
fn text_indent_native_original_zero_and_hidden_inline_controls() {
 let(d,p)=page("<div id=host style='text-indent:0'><span style='display:none'>hidden</span><span id=a>AAA</span><br><span id=b>BBB</span></div>",1.0);assert_eq!((run(&d,&p,"a").x,run(&d,&p,"b").x),(80,80));
 assert_eq!(p.runs.iter().map(|r|r.text.as_str()).collect::<String>(),"AAABBB");
}
