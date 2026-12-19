//! Original native indentation mutation and raw readback witness.
use super::*;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body><div id=target style='opacity:0.5;--Indent:12px'></div></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,360,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
#[test]
fn text_indent_cssom_original_method_attribute_priority_invalid_observation_and_identity() {
 let(mut d,mut f,mut p)=fixture();assert_eq!(p.console_eval(&mut d,&mut f,r#"
 var t=document.getElementById('target'),s=t.style,a=t.getAttributeNode('style');
 for(var value of ['0','24px','-8px','10%','calc(10% + 8px)','24px hanging each-line','each-line 24px hanging','inherit','initial','unset','var(--Indent)']){
  s.setProperty('text-indent',value,'important');if(s.textIndent!==value||s.getPropertyValue('text-indent')!==value||s.getPropertyPriority('text-indent')!=='important')throw 'indent native method readback';
 }
 s.textIndent='16px';if(s.textIndent!=='16px'||s.getPropertyPriority('text-indent')!=='')throw 'indent attribute';
 var observer=new MutationObserver(function(){});observer.observe(t,{attributes:true});var before=t.getAttribute('style'),length=s.length,keys=Object.keys(s).join(',');
 for(var value of ['auto','normal','1px 2px','hanging','1px hanging hanging','1px each-line each-line','initial hanging']){s.setProperty('text-indent',value,'important');s.textIndent=value;}
 if(t.getAttribute('style')!==before||s.length!==length||Object.keys(s).join(',')!==keys||observer.takeRecords().length)throw 'invalid indent mutation';
 if(t.getAttributeNode('style')!==a||a.ownerElement!==t||s.opacity!=='0.5'||s.getPropertyValue('--Indent').trim()!=='12px')throw 'indent preserves Attr/custom/unrelated';
 if(s.removeProperty('text-indent')!=='16px'||s.textIndent!=='')throw 'indent removal';observer.disconnect();
 "#).errors,0,"{}",p.report());
}
