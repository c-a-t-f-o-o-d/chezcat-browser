//! Original anonymous flex/grid indentation consumers and independent controls.
use super::*;
fn page(markup:&str,rules:&str,zoom:f32)->(crate::html::Document,Layout){
 let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0;font-size:16px}}#host{{margin-left:80px;width:200px;line-height:24px}}{rules}</style>{markup}"));
 let p=build_viewport(&d,640,360,zoom,&HashMap::new(),&HashMap::new());(d,p)
}
fn id(d:&crate::html::Document,name:&str)->usize{(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(name)).unwrap()}
fn run<'a>(d:&crate::html::Document,p:&'a Layout,name:&str,text:&str)->&'a TextRun{
 let n=id(d,name);p.runs.iter().find(|r|d.nodes[n].children.contains(&r.node)&&r.text==text).unwrap()
}
fn formatting(display:&str)->String{if display=="flex"{"display:flex;flex-direction:column".into()}else{"display:grid;grid-template-columns:1fr".into()}}
#[test]
fn anonymous_indent_original_flex_inherited_signed_percentage_and_calc(){
 for(value,offset)in[("24px",24),("-24px",-24),("10%",20),("-10%",-20),("calc(10% + 8px)",28),("2em",32)]{
  let(d,p)=page(&format!("<div id=host style='display:flex;flex-direction:column;text-indent:{value}'>AAA</div>"),"",1.0);
  assert_eq!(run(&d,&p,"host","AAA").x,80+offset,"flex {value}");
 }
}
#[test]
fn anonymous_indent_original_grid_assigned_track_width_and_percentage(){
 for(column,expected)in[("1fr",100),("100px",90),("150px",95)]{
  let(d,p)=page(&format!("<div id=host style='display:grid;grid-template-columns:{column};text-indent:10%'>AAA</div>"),"",1.0);
  assert_eq!(run(&d,&p,"host","AAA").x,expected,"grid {column} own inner width");
 }
}
#[test]
fn anonymous_indent_original_line_selection_soft_forced_hanging(){
 for(display,flags,expected)in[
 ("flex","",[(104,3),(80,27),(80,51),(128,51),(80,75)]),
 ("flex","each-line",[(104,3),(80,27),(104,51),(80,75),(128,75)]),
 ("flex","hanging",[(80,3),(128,3),(104,27),(104,51),(104,75)]),
 ("flex","hanging each-line",[(80,3),(128,3),(80,27),(128,27),(104,51)]),
 ("grid","",[(104,3),(80,27),(80,51),(128,51),(80,75)]),
 ("grid","each-line",[(104,3),(80,27),(104,51),(80,75),(128,75)]),
 ("grid","hanging",[(80,3),(128,3),(104,27),(104,51),(104,75)]),
 ("grid","hanging each-line",[(80,3),(128,3),(80,27),(128,27),(104,51)])]{
  let(d,p)=page(&format!("<div id=host style='{};width:100px;white-space:pre-line;text-indent:24px {flags}'>AAA BBB\nCCC DDD EEE</div>",formatting(display)),"",1.0);
  for(word,xy)in["AAA","BBB","CCC","DDD","EEE"].into_iter().zip(expected){let r=run(&d,&p,"host",word);assert_eq!((r.x,r.y),xy,"{display}/{flags}/{word}");}
 }
}
#[test]
fn anonymous_indent_original_computed_inheritance_variables_and_resets(){
 for display in ["flex","grid"]{
  for(extra,x)in[("",120),("text-indent:var(--Indent)",92),("text-indent:9px;text-indent:var(--missing)",120),("text-indent:initial",80),("text-indent:unset",120),("text-indent:16px;text-indent:bad!important",96)]{
   let(d,p)=page(&format!("<div style='font-size:20px;text-indent:2em;--Indent:12px'><div id=host style='{};font-size:10px;{extra}'>AAA</div></div>",formatting(display)),"",1.0);assert_eq!(run(&d,&p,"host","AAA").x,x,"{display}/{extra}");
  }
 }
}
#[test]
fn anonymous_indent_original_alignment_and_zoom(){
 for display in ["flex","grid"]{
  for(align,x)in[("left",104),("center",174),("right",244)]{
   for zoom in [0.5,1.0,2.0]{
    let(d,p)=page(&format!("<div id=host style='{};text-indent:24px;text-align:{align}'>AAA</div>",formatting(display)),"",zoom);
    // Fractional font zoom has its existing rounded bitmap advance; use the
    // actual glyph width and physical indented line start for alignment.
    let r=run(&d,&p,"host","AAA");let left=(80.0*zoom).round()as i32;let indent=(24.0*zoom).round()as i32;let right=left+(200.0*zoom).round()as i32;
    let expected=match align{"left"=>left+indent,"center"=>left+indent+(right-left-indent-r.width()).max(0)/2,_=>right-r.width()};
    assert_eq!(r.x,expected,"{display}/{align}/{zoom}");if zoom==1.0{assert_eq!(r.x,x);}
   }
  }
 }
}
#[test]
fn anonymous_indent_original_zero_element_and_table_controls(){
 for display in ["flex","grid"]{
  let(d,p)=page(&format!("<div id=host style='{};text-indent:0'>AAA</div>",formatting(display)),"",1.0);assert_eq!(run(&d,&p,"host","AAA").x,80);
  let(d,p)=page(&format!("<div id=host style='{};text-indent:24px'><span id=element>AAA</span></div>",formatting(display)),"",1.0);assert_eq!(run(&d,&p,"element","AAA").x,104,"element item indents once");
 }
 let(d,p)=page("<div id=host style='text-indent:24px'>AAA</div>","",1.0);assert_eq!(run(&d,&p,"host","AAA").x,104);
 let(d,p)=page("<table id=host style='border-spacing:0;text-indent:24px'><tr><td id=cell style='padding:0'>AAA</td></tr></table>","",1.0);assert_eq!(run(&d,&p,"cell","AAA").x,104,"table already uses block path");
}
