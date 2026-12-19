//! Original collapsed horizontal spacing geometry, intrinsic and ownership witnesses.
use super::*;
fn page(markup:&str,rules:&str,zoom:f32)->(crate::html::Document,Layout){
 let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0;font-size:16px}}#host{{margin-left:80px;width:200px;line-height:24px}}{rules}</style>{markup}"));
 let p=build_viewport(&d,640,360,zoom,&HashMap::new(),&HashMap::new());(d,p)
}
fn id(d:&crate::html::Document,name:&str)->usize{(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(name)).unwrap()}
fn run<'a>(d:&crate::html::Document,p:&'a Layout,name:&str,word:&str)->&'a TextRun{
 let n=id(d,name);p.runs.iter().find(|r|d.nodes[n].children.contains(&r.node)&&r.text==word).unwrap()
}
#[test]
fn word_spacing_native_original_signed_lengths_and_collapsed_modes(){
 for mode in ["normal","nowrap","pre-line"]{
  for(value,extra)in[("8px",8),("-8px",-8),("2em",32),("calc(1em + 4px)",20)]{
   let(d,p)=page(&format!("<div id=host style='white-space:{mode};word-spacing:{value}'>AAA \t  BBB CCC</div>"),"",1.0);
   assert_eq!(run(&d,&p,"host","AAA").x,80);
   assert_eq!(run(&d,&p,"host","BBB").x,128+extra,"{mode}/{value}");
   assert_eq!(run(&d,&p,"host","CCC").x,176+2*extra,"{mode}/{value}");
  }
 }
}
#[test]
fn word_spacing_native_original_inheritance_variables_resets_and_sheet(){
 for(extra,x)in[("",124),("word-spacing:var(--Spacing)",116),("word-spacing:9px;word-spacing:var(--missing)",124),("word-spacing:initial",104),("word-spacing:unset",124),("word-spacing:8px;word-spacing:bad!important",112)]{
  let(d,p)=page(&format!("<div style='font-size:20px;word-spacing:1em;--Spacing:12px'><div id=host style='font-size:10px;{extra}'>AAA BBB</div></div>"),"",1.0);
  assert_eq!(run(&d,&p,"host","BBB").x,x,"{extra}");
 }
 let(d,p)=page("<div id=host style='word-spacing:revert-layer'>AAA BBB</div>","#host{word-spacing:16px}",1.0);
 assert_eq!(run(&d,&p,"host","BBB").x,144);
}
#[test]
fn word_spacing_native_original_collapsed_source_ownership_and_trimming(){
 let(d,p)=page("<div id=host style='word-spacing:8px'>  AAA <span id=child style='font-size:10px;word-spacing:24px'> BBB </span> CCC  </div>","",1.0);
 assert_eq!(run(&d,&p,"host","AAA").x,80);
 assert_eq!(run(&d,&p,"child","BBB").x,136,"first retained collapsed space belongs to parent text");
 assert_eq!(run(&d,&p,"host","CCC").x,184,"next retained collapsed space belongs to child text");
}
#[test]
fn word_spacing_native_original_wrap_forced_alignment_zoom_and_intrinsic(){
 let(d,p)=page("<div id=host style='width:140px;word-spacing:8px'>AAA BBB CCC</div>","",1.0);
 assert_eq!((run(&d,&p,"host","CCC").x,run(&d,&p,"host","CCC").y),(80,27));
 let(d,p)=page("<div id=host style='white-space:pre-line;word-spacing:8px'>AAA BBB\nCCC DDD</div>","",1.0);
 assert_eq!((run(&d,&p,"host","DDD").x,run(&d,&p,"host","DDD").y),(136,27));
 for align in ["left","center","right"]{
  for zoom in [0.5,1.0,2.0]{
   let(d,p)=page(&format!("<div id=host style='word-spacing:8px;text-align:{align}'>AAA BBB</div>"),"",zoom);
   let a=run(&d,&p,"host","AAA");let b=run(&d,&p,"host","BBB");let gap=(12.0*zoom).round()as i32+(8.0*zoom).round()as i32;
   assert_eq!(b.x-a.x,a.width()+gap,"{align}/{zoom}");
   let left=(80.0*zoom).round()as i32;let width=(200.0*zoom).round()as i32;let occupied=a.width()+gap+b.width();
   let shift=match align{"center"=>(width-occupied).max(0)/2,"right"=>(width-occupied).max(0),_=>0};
   assert_eq!(a.x,left+shift);
  }
 }
 let(d,p)=page("<div id=host><span id=item style='display:inline-block;word-spacing:8px'>AAA BBB</span></div>","",1.0);
 assert_eq!(p.border_rects[id(&d,"item")].as_ref().unwrap().width,92);
 assert_eq!(run(&d,&p,"item","BBB").x,136);
}
#[test]
fn word_spacing_native_original_default_and_preserved_controls(){
 for mode in ["normal","nowrap","pre-line"]{
  for value in ["normal","0px"]{
   let(d,p)=page(&format!("<div id=host style='white-space:{mode};word-spacing:{value}'>  AAA  BBB  </div>"),"",1.0);assert_eq!(run(&d,&p,"host","AAA").x,80);assert_eq!(run(&d,&p,"host","BBB").x,128);
  }
 }
 for mode in ["pre","pre-wrap","break-spaces"]{
  let(d,p)=page(&format!("<div id=host style='white-space:{mode};word-spacing:normal'>AAA  BBB</div>"),"",1.0);
  let n=id(&d,"host");let runs:Vec<_>=p.runs.iter().filter(|r|d.nodes[n].children.contains(&r.node)).collect();assert_eq!(runs.iter().map(|r|r.width()).sum::<i32>(),96);
 }
}
