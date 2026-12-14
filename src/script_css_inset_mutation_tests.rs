//! Native inline inset invalid-value preservation.
use super::*;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body><div id=target style='opacity:0.5;font-size:20px;--Tone:red;--tone:blue'></div></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn css_inset_mutation_original_left(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.setProperty('left','10px','');if(s.left!=='10px')throw 'native left positive';var before=t.getAttribute('style');s.setProperty('left','nonsense','');if(t.getAttribute('style')!==before||s.left!=='10px')throw 'invalid left replaced declaration';");}
#[test]
fn css_inset_mutation_original_top(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.top='-20px';if(s.top!=='-20px')throw 'native top positive';var before=t.getAttribute('style');s.top='1px 2px';if(t.getAttribute('style')!==before||s.top!=='-20px')throw 'multiple top components replaced declaration';");}
#[test]
fn css_inset_mutation_original_inset(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.setProperty('inset','1px 2px','important');if(s.inset!=='1px 2px'||s.getPropertyPriority('inset')!=='important')throw 'native inset priority positive';var before=t.getAttribute('style');s.setProperty('inset','1px 2px 3px 4px 5px','important');if(t.getAttribute('style')!==before||s.inset!=='1px 2px')throw 'invalid inset shorthand replaced declaration';");}

#[test]
fn css_inset_mutation_invalid_matrix_preserves_priorities_indices_and_observers(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style,names=['top','right','bottom','left','inset'];for(var name of names)s.setProperty(name,'10px','important');var observer=new MutationObserver(function(){});observer.observe(t,{attributes:true});var before=t.getAttribute('style'),length=s.length,first=s[0];
for(var name of names){for(var value of ['nonsense','10 px','1/**/0px','calc(','var(--missing','1px 2px 3px 4px 5px']){s.setProperty(name,value,'');s[name]=value;}if(s.getPropertyValue(name)!=='10px'||s.getPropertyPriority(name)!=='important')throw 'invalid inset mutated';}for(var name of ['top','right','bottom','left'])s.setProperty(name,'1px 2px','important');
if(t.getAttribute('style')!==before||s.length!==length||s[0]!==first||observer.takeRecords().length)throw 'invalid inset observation';s.setProperty('inset','','urgent');if(s.inset!==''||observer.takeRecords().length!==1)throw 'exact empty removal';
"#);}
#[test]
fn css_inset_mutation_existing_valid_grammar_conversions_and_custom_controls(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style;for(var name of ['top','right','bottom','left','inset']){for(var value of ['12px','-2px','0','25%','-5%','2em','3rem','5vw','-2vh','calc(10px + 2px)','auto','initial','inherit','unset','revert','revert-layer','var(--Offset)']){s.setProperty(name,value,'important');if(s.getPropertyValue(name)!==value||s.getPropertyPriority(name)!=='important')throw 'supported inset grammar';}}
for(var value of ['1px','1px 2px','auto -3px 4em','0 2rem -5% auto','calc(-2px * 3) 10%']){s.inset=value;if(s.inset!==value)throw 'supported inset components';}
s.setProperty('--Offset','20px','');if(s.getPropertyValue('--Offset').trim()!=='20px')throw 'case-sensitive custom positive';s.left='/* Offset */-10px';if(s.left!=='-10px')throw 'ordinary comment positive';
var events=[],name={toString:function(){events.push('name');return 'left';}},value={toString:function(){events.push('value');return 'nonsense';}},priority={toString:function(){events.push('priority');return '';}};var before=t.getAttribute('style');s.setProperty(name,value,priority);if(events.join(',')!=='name,value,priority'||t.getAttribute('style')!==before)throw 'conversion order';events=[];s.left=value;if(events.join(',')!=='value'||t.getAttribute('style')!==before)throw 'attribute conversion';
var marker={},abrupt={toString:function(){throw marker;}};try{s.inset=abrupt;throw 'missing abrupt';}catch(e){if(e!==marker)throw e;}var failed=false;try{s.inset=Symbol('value');}catch(e){failed=e instanceof TypeError;}if(!failed||t.getAttribute('style')!==before)throw 'abrupt/Symbol mutation';
"#);}
#[test]
fn css_inset_mutation_real_source_budget_refusal_other_guards_and_recovery(){let(mut d,mut f,mut p)=fixture();let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let before=d.attr(n,"style").unwrap().to_owned();
for copies in [false,true]{p.begin_job();let value="20px";if copies{p.state.copy_work=0}else{p.state.host_work=value.len()*4};let commits=p.state.dom_commits;let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};assert!(b.set_style(n,"inset",value,"").is_err());assert_eq!(b.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(b.state.dom_commits,commits);}
p.begin_job();let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};for value in ["bad;value","url(unavailable)","\u{b}"]{assert!(b.set_style(n,"left",value,"").is_err(),"{value}");}assert_eq!(b.doc.attr(n,"style"),Some(before.as_str()));drop(b);
run(&mut d,&mut f,&mut p,"var s=document.getElementById('target').style;s.left='-30px';s.left='nonsense';if(s.left!=='-30px')throw 'fresh invalid recovery';s.setProperty('inset','20px 3%','important');if(s.inset!=='20px 3%'||s.getPropertyPriority('inset')!=='important')throw 'valid write recovery';");}
