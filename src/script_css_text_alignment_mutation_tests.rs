//! Native inline gap keyword invalid-value preservation.
use super::*;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body><div id=target style='opacity:0.5;font-size:20px;--Tone:red;--tone:blue'></div></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn css_text_alignment_mutation_original_method(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.setProperty('text-align','left','');if(s.textAlign!=='left')throw 'native text align method positive';var before=t.getAttribute('style');s.setProperty('text-align','nonsense','');if(t.getAttribute('style')!==before||s.textAlign!=='left')throw 'invalid text align method replaced declaration';");}
#[test]
fn css_text_alignment_mutation_original_attribute(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.textAlign='center';if(s.textAlign!=='center')throw 'native text align attribute positive';var before=t.getAttribute('style');s.textAlign='left right';if(t.getAttribute('style')!==before||s.textAlign!=='center')throw 'invalid text align attribute replaced declaration';");}
#[test]
fn css_text_alignment_mutation_original_priority(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.setProperty('text-align','right','important');if(s.textAlign!=='right'||s.getPropertyPriority('text-align')!=='important')throw 'native text align priority positive';var before=t.getAttribute('style');s.setProperty('text-align','42px','important');if(t.getAttribute('style')!==before||s.textAlign!=='right')throw 'invalid text align priority replaced declaration';");}

#[test]
fn css_text_alignment_mutation_invalid_matrix_preserves_priorities_indices_and_observers(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style,cases=[['text-align','center',['nonsense','left right','42px','center center']]];
for(var row of cases){s.cssText='';s.setProperty(row[0],row[1],'important');var observer=new MutationObserver(function(){});observer.observe(t,{attributes:true});var before=t.getAttribute('style'),length=s.length,first=s[0];for(var value of row[2]){s.setProperty(row[0],value,'');s[row[0]]=value;}if(s.getPropertyValue(row[0])!==row[1]||s.getPropertyPriority(row[0])!=='important')throw 'invalid shorthand mutated';if(t.getAttribute('style')!==before||s.length!==length||s[0]!==first||observer.takeRecords().length)throw 'invalid shorthand observation';s.setProperty(row[0],'','urgent');if(s.getPropertyValue(row[0])!==''||observer.takeRecords().length!==1)throw 'exact empty removal';observer.disconnect();}
"#);}
#[test]
fn css_text_alignment_mutation_existing_valid_grammar_conversions_and_custom_controls(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style,cases=[['text-align',['left','start','center','right','end','CeNtEr']]];
for(var row of cases){s.cssText='';for(var value of row[1]){s.setProperty(row[0],value,'important');if(s.getPropertyValue(row[0])!==value||s.getPropertyPriority(row[0])!=='important')throw 'supported text-alignment grammar';}for(var value of ['initial','inherit','unset','revert','revert-layer','var(--Shorthand)']){s.setProperty(row[0],value,'');if(s.getPropertyValue(row[0])!==value)throw 'shorthand variable/wide positive';}}
s.setProperty('--Shorthand','3px','');if(s.getPropertyValue('--Shorthand').trim()!=='3px')throw 'custom positive';s.textAlign='/* Align */left';if(s.textAlign!=='left')throw 'ordinary comment positive';
var events=[],name={toString:function(){events.push('name');return 'text-align';}},value={toString:function(){events.push('value');return 'nonsense';}},priority={toString:function(){events.push('priority');return '';}};var before=t.getAttribute('style');s.setProperty(name,value,priority);if(events.join(',')!=='name,value,priority'||t.getAttribute('style')!==before)throw 'conversion order';events=[];s.textAlign=value;if(events.join(',')!=='value'||t.getAttribute('style')!==before)throw 'attribute conversion';
var marker={},abrupt={toString:function(){throw marker;}};try{s.textAlign=abrupt;throw 'missing abrupt';}catch(e){if(e!==marker)throw e;}var failed=false;try{s.textAlign=Symbol('value');}catch(e){failed=e instanceof TypeError;}if(!failed||t.getAttribute('style')!==before)throw 'abrupt/Symbol mutation';
"#);}
#[test]
fn css_text_alignment_mutation_real_source_budget_refusal_other_guards_and_recovery(){let(mut d,mut f,mut p)=fixture();let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let before=d.attr(n,"style").unwrap().to_owned();
for copies in [false,true]{p.begin_job();let value="left";if copies{p.state.copy_work=0}else{p.state.host_work=value.len()*4};let commits=p.state.dom_commits;let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};assert!(b.set_style(n,"text-align",value,"").is_err());assert_eq!(b.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(b.state.dom_commits,commits);}
p.begin_job();let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};for value in ["bad;value","url(unavailable)","\u{b}"]{assert!(b.set_style(n,"text-align",value,"").is_ok(),"{value}");}assert_eq!(b.doc.attr(n,"style"),Some(before.as_str()));drop(b);
run(&mut d,&mut f,&mut p,"var s=document.getElementById('target').style;s.textAlign='left';s.textAlign='nonsense';if(s.textAlign!=='left')throw 'fresh invalid recovery';s.setProperty('text-align','right','important');if(s.textAlign!=='right'||s.getPropertyPriority('text-align')!=='important')throw 'valid write recovery';");}
#[test]
fn css_text_alignment_parts_are_read_and_written(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style,c=getComputedStyle(t);
function parts(){return [c.textAlign,c.textAlignAll,c.textAlignLast,c.textJustify].join();}
function check(text,wanted){s.cssText=text;if(parts()!==wanted)throw text+' gives '+parts();}
check('','start,start,auto,auto');
check('text-align:justify','justify,justify,auto,auto');
check('text-align-last:center;text-align:justify','justify,justify,auto,auto');
check('text-align:justify-all','justify-all,justify,justify,auto');
check('text-align:justify;text-align-last:justify','justify-all,justify,justify,auto');
check('text-align:right;text-align-last:end;text-justify:distribute',',right,end,inter-character');
check('text-align:match-parent','left,left,auto,auto');
var parent=t.parentNode;
parent.style.cssText='direction:rtl;text-align:end;text-align-last:start';
check('direction:ltr;text-align:match-parent',',left,right,auto');
check('text-align-all:match-parent;text-align-last:match-parent;direction:ltr',',left,right,auto');
check('direction:ltr',',end,start,auto');
parent.style.cssText='';
s.cssText='';s.textJustify='inter-word';s.textAlignLast='right';s.textAlignAll='center';
if([s.textJustify,s.textAlignLast,s.textAlignAll].join()!=='inter-word,right,center')throw 'written '+s.cssText;
s.textJustify='ruby auto';s.textAlignLast='justify-all';s.textAlignAll='justify-all';
if([s.textJustify,s.textAlignLast,s.textAlignAll].join()!=='inter-word,right,center')throw 'refused '+s.cssText;
var root=document.documentElement;root.style.textAlign='match-parent';if(getComputedStyle(root).textAlignAll!=='start')throw 'root';
for(var row of [['text-align','justify-all',true],['text-align-all','justify-all',false],['text-align-last','match-parent',true],['text-justify','distribute',true],['text-justify','ruby',true]])if(CSS.supports(row[0],row[1])!==row[2])throw row.join();
"#);}
