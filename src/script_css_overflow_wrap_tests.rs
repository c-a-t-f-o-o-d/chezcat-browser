//! Original same-property legacy alias and live native keyword witnesses.
use super::*;
fn fixture()->(Document,Forms,Page){
 let mut d=crate::html::parse("<!doctype html><html><head><style>#parent{overflow-wrap:break-word;--Wrap:anywhere}#target{word-wrap:var(--Wrap)}</style></head><body><div id=parent><div id=target style='opacity:0.5'></div><div id=other></div></div></body></html>");
 d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,360,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)
}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){assert_eq!(p.console_eval(d,f,s).errors,0,"{}",p.report());}
#[test]
fn wrap_cssom_original_alias_identity_order_importance_and_removal(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
 var t=document.getElementById('target'),s=t.style,a=t.getAttributeNode('style');
 if(!('wordWrap' in s)||!('overflowWrap' in s))throw 'wrapping accessors missing';
 s.cssText='overflow-wrap:normal;word-wrap:anywhere!important;overflow-wrap:break-word;opacity:0.5';
 if(s.overflowWrap!=='anywhere'||s.wordWrap!=='anywhere'||s.getPropertyValue('WORD-WRAP')!=='anywhere'||s.getPropertyPriority('overflow-wrap')!=='important'||s.getPropertyPriority('word-wrap')!=='important')throw 'legacy priority identity';
 if(s.length!==2||s.item(0)!=='overflow-wrap'||s.cssText!=='overflow-wrap: anywhere !important; opacity: 0.5;')throw 'canonical identity/order';
 s.wordWrap='break-word';
 if(s.overflowWrap!=='break-word'||s.getPropertyPriority('overflow-wrap')!=='')throw 'alias setter';
 if(s.removeProperty('word-wrap')!=='break-word'||s.overflowWrap!==''||s.wordWrap!==''||s.length!==1)throw 'alias removal';
 if(t.getAttributeNode('style')!==a||a.ownerElement!==t||s.opacity!=='0.5')throw 'preserved identity';
 "#);
}
#[test]
fn wrap_cssom_original_live_inherited_variables_wide_keywords_and_readonly(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
 var t=document.getElementById('target'),s=t.style,c=getComputedStyle(t),parent=document.getElementById('parent');
 if(c.overflowWrap!=='anywhere'||c.wordWrap!=='anywhere'||c.getPropertyValue('WORD-WRAP')!=='anywhere'||getComputedStyle(document.getElementById('other')).overflowWrap!=='break-word')throw 'native inherited keywords';
 parent.style.setProperty('--Wrap','normal');if(c.wordWrap!=='normal')throw 'live variable';
 for(var v of ['inherit','unset','var(--missing)']){s.overflowWrap=v;if(c.overflowWrap!=='break-word')throw 'inherit invalid substitution';}
 s.wordWrap='initial';if(c.wordWrap!=='normal')throw 'initial';
 s.wordWrap='revert';if(c.overflowWrap!=='break-word')throw 'stylesheet rollback';
 "#);
 for script in ["c.wordWrap='anywhere';","c.setProperty('overflow-wrap','anywhere');"] {
  assert_eq!(p.console_eval(&mut d,&mut f,script).errors,1);
 }
 run(&mut d,&mut f,&mut p,r#"
 if(c.overflowWrap!=='break-word'||s.wordWrap!=='revert')throw 'readonly state';
 s.overflowWrap='anywhere';s.wordWrap='garbage';if(c.wordWrap!=='anywhere')throw 'invalid literal shadow';
 "#);
}
#[test]
fn wrap_cssom_original_invalid_mutations_and_alias_conversion(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
 var t=document.getElementById('target'),s=t.style;s.wordWrap='anywhere';
 if(s.overflowWrap!=='anywhere')throw 'alias missing';var a=t.getAttribute('style'),calls=0;
 var o=new MutationObserver(function(){});o.observe(t,{attributes:true});
 for(var bad of ['auto','10px','normal anywhere','break-all']){s.overflowWrap=bad;s.setProperty('word-wrap',bad,'important');}
 if(t.getAttribute('style')!==a||o.takeRecords().length)throw 'invalid mutation';
 "#);
 for script in ["s.overflowWrap='anywhere!bad';","s.setProperty('word-wrap','anywhere!bad','important');"] {
  assert_eq!(p.console_eval(&mut d,&mut f,script).errors,1);
 }
 run(&mut d,&mut f,&mut p,r#"
 if(t.getAttribute('style')!==a||o.takeRecords().length)throw 'forbidden syntax mutation';
 s.wordWrap={toString:function(){calls++;return 'break-word';}};
 if(calls!==1||s.overflowWrap!=='break-word'||o.takeRecords().length!==1)throw 'single conversion';
 o.disconnect();
 "#);
}
