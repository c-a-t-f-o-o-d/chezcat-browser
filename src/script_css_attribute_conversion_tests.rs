//! Native supported CSS attribute conversions.
use super::*;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body><div id=target style='opacity:0.5;font-size:20px;--Tone:red;--tone:blue'></div></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn css_attribute_conversion_original_camel(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;if(s.fontSize!=='20px')throw 'supported font';s.opacity={toString:function(){return '0.5';}};if(s.opacity!=='0.5')throw 'existing selected object setter';var hits=0;s.fontSize={toString:function(){hits++;return '22px';}};if(hits!==1||s.fontSize!=='22px')throw 'camel conversion';");}
#[test]
fn css_attribute_conversion_original_dashed(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.setProperty('background-color','red','');if(s.getPropertyValue('background-color')!=='red')throw 'supported background color';var hits=0;s['background-color']={toString:function(){hits++;return 'blue';}};if(hits!==1||s.backgroundColor!=='blue')throw 'dashed conversion';");}
#[test]
fn css_attribute_conversion_original_null(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;if(s.fontSize!=='20px'||t.getAttribute('style').indexOf('font-size')===-1)throw 'supported font';s.fontSize=null;if(s.fontSize!==''||t.getAttribute('style').indexOf('font-size')!==-1)throw 'null must remove supported CSS attribute';");}

#[test]
fn css_attribute_conversion_string_hint_once_and_reentry(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style,events=[],observer=new MutationObserver(function(){});observer.observe(t,{attributes:true});
var value={toString:function(){events.push('string');return {};},valueOf:function(){events.push('value');return '24px';}};s.fontSize=value;if(events.join(',')!=='string,value'||s.fontSize!=='24px'||observer.takeRecords().length!==1)throw 'ordinary string hint';
events=[];s.width={toString:function(){events.push('width');s.opacity='0.75';return '10px';}};if(events.join(',')!=='width'||s.width!=='10px'||s.opacity!=='0.75'||observer.takeRecords().length!==2)throw 'conversion reentry effects';
s['font-size']={toString:function(){return '26px';}};if(s.fontSize!=='26px'||observer.takeRecords().length!==1)throw 'dashed font conversion';
s.backgroundColor={toString:function(){return 'red';}};if(s['background-color']!=='red'||observer.takeRecords().length!==1)throw 'camel background conversion';
s.cssText={toString:function(){return 'font-size:28px;opacity:0.5';}};if(s.fontSize!=='28px'||s.opacity!=='0.5'||observer.takeRecords().length!==1)throw 'existing cssText conversion';
"#);}
#[test]
fn css_attribute_conversion_null_abrupt_symbol_priority_and_indices(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style,observer=new MutationObserver(function(){});observer.observe(t,{attributes:true});var before=t.getAttribute('style'),marker={},abrupt={toString:function(){throw marker;}};
try{s.fontSize=abrupt;throw 'missing abrupt';}catch(e){if(e!==marker)throw e;}try{s.fontSize=Symbol('value');throw 'missing Symbol failure';}catch(e){if(!(e instanceof TypeError))throw e;}
if(t.getAttribute('style')!==before||observer.takeRecords().length)throw 'failed conversion mutated';
s.setProperty('font-size','20px','important');observer.takeRecords();s.fontSize={toString:function(){return '22px';}};if(s.fontSize!=='22px'||s.getPropertyPriority('font-size')!==''||observer.takeRecords().length!==1)throw 'attribute removes priority';
var length=s.length;s['font-size']=null;if(s.fontSize!==''||s.length!==length-1||s[0]!=='opacity'||observer.takeRecords().length!==1)throw 'null removal indices';
before=t.getAttribute('style');s.fontSize=null;if(t.getAttribute('style')!==before||observer.takeRecords().length)throw 'absent null no-op';
"#);}
#[test]
fn css_attribute_conversion_unknown_boundary_real_refusal_and_recovery() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
        var t=document.getElementById('target'),s=t.style,hits=0,before=t.getAttribute('style');
        var value={toString:function(){hits++;return 'none';}};
        if ('scrollSnapType' in s) throw 'unexpected native support';
        s.scrollSnapType=value;
        if(hits!==0||t.getAttribute('style')!==before||s.scrollSnapType!==value||
           s.getPropertyValue('scroll-snap-type')!=='')throw 'unknown name entered CSS conversion';
        if(!delete s.scrollSnapType||'scrollSnapType' in s)throw 'ordinary property was retained';
    "#);
let limit=p.state.limits.host.string_bytes;p.state.limits.host.string_bytes=8;assert_eq!(p.console_eval(&mut d,&mut f,"hits=0;s.fontSize={toString:function(){hits++;return '123456789px';}};").errors,1);p.state.limits.host.string_bytes=limit;run(&mut d,&mut f,&mut p,"if(hits!==1||t.getAttribute('style')!==before)throw 'string bound changed style';");
let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let before=d.attr(n,"style").unwrap().to_owned();
for copies in [false,true]{p.begin_job();let commits=p.state.dom_commits;if copies{p.state.copy_work=0}else{p.state.host_work=0};let mut bridge=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};assert!(bridge.set_style(n,"font-size","22px","").is_err());assert_eq!(bridge.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(bridge.state.dom_commits,commits);}
run(&mut d,&mut f,&mut p,"s.fontSize={toString:function(){return '22px';}};if(s.fontSize!=='22px')throw 'valid conversion recovery';");}
