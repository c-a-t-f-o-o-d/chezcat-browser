//! Original native signed-length spacing mutation and observation witness.
use super::*;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body><div id=target style='opacity:0.5;--Spacing:12px'></div></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,360,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
#[test]
fn word_spacing_cssom_original_method_attribute_priority_invalid_observation_identity(){
 let(mut d,mut f,mut p)=fixture();assert_eq!(p.console_eval(&mut d,&mut f,r#"
 var t=document.getElementById('target'),s=t.style,a=t.getAttributeNode('style');
 for(var value of ['8px','-8px','0','normal','calc(1em + 4px)','inherit','initial','unset','var(--Spacing)']){
  s.setProperty('word-spacing',value,'important');if(s.wordSpacing!==value||s.getPropertyValue('word-spacing')!==value||s.getPropertyPriority('word-spacing')!=='important')throw 'spacing native method readback';
 }
 s.wordSpacing='16px';if(s.wordSpacing!=='16px'||s.getPropertyPriority('word-spacing')!=='')throw 'spacing attribute';
 var observer=new MutationObserver(function(){});observer.observe(t,{attributes:true});var before=t.getAttribute('style'),length=s.length,keys=Object.keys(s).join(',');
 for(var value of ['auto','10%','calc(10% + 2px)','1px 2px','normal 1px','calc(1px + 1)']){s.setProperty('word-spacing',value,'important');s.wordSpacing=value;}
 if(t.getAttribute('style')!==before||s.length!==length||Object.keys(s).join(',')!==keys||observer.takeRecords().length)throw 'invalid spacing mutation';
 if(t.getAttributeNode('style')!==a||a.ownerElement!==t||s.opacity!=='0.5'||s.getPropertyValue('--Spacing').trim()!=='12px')throw 'spacing preserves Attr/custom/unrelated';
 if(s.removeProperty('word-spacing')!=='16px'||s.wordSpacing!=='')throw 'spacing removal';observer.disconnect();
 "#).errors,0,"{}",p.report());
}
