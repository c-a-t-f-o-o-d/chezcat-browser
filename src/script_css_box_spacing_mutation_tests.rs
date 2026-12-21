//! Native inline sizing invalid-value preservation.
use super::*;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body><div id=target style='opacity:0.5;font-size:20px;--Tone:red;--tone:blue'></div></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn css_box_spacing_mutation_original_margin_left(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.setProperty('margin-left','10px','');if(s.marginLeft!=='10px')throw 'native margin positive';var before=t.getAttribute('style');s.setProperty('margin-left','nonsense','');if(t.getAttribute('style')!==before||s.marginLeft!=='10px')throw 'invalid margin replaced declaration';");}
#[test]
fn css_box_spacing_mutation_original_padding_top(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.paddingTop='20px';if(s.paddingTop!=='20px')throw 'native padding positive';var before=t.getAttribute('style');s.paddingTop='-1px';if(t.getAttribute('style')!==before||s.paddingTop!=='20px')throw 'negative padding replaced declaration';");}
#[test]
fn css_box_spacing_mutation_original_padding_right(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.setProperty('padding-right','30px','important');if(s.paddingRight!=='30px'||s.getPropertyPriority('padding-right')!=='important')throw 'native padding priority positive';var before=t.getAttribute('style');s.setProperty('padding-right','auto','important');if(t.getAttribute('style')!==before||s.paddingRight!=='30px')throw 'invalid padding auto replaced declaration';");}

#[test]
fn css_box_spacing_mutation_invalid_matrix_preserves_priorities_indices_and_observers(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style,names=['margin-top','margin-right','margin-bottom','margin-left','padding-top','padding-right','padding-bottom','padding-left'];for(var name of names)s.setProperty(name,'10px','important');var observer=new MutationObserver(function(){});observer.observe(t,{attributes:true});var before=t.getAttribute('style'),length=s.length,first=s[0];
for(var name of names){for(var value of ['nonsense','10 px','1px 2px','1/**/0px','calc(','var(--missing']){s.setProperty(name,value,'');s[name]=value;}if(s.getPropertyValue(name)!=='10px'||s.getPropertyPriority(name)!=='important')throw 'invalid spacing mutated';}for(var name of ['padding-top','padding-right','padding-bottom','padding-left']){s.setProperty(name,'-1px','important');s.setProperty(name,'auto','important');}
if(t.getAttribute('style')!==before||s.length!==length||s[0]!==first||observer.takeRecords().length)throw 'invalid spacing observation';s.setProperty('margin-left','','urgent');if(s.marginLeft!==''||observer.takeRecords().length!==1)throw 'exact empty removal';
"#);}
#[test]
fn css_box_spacing_mutation_existing_valid_grammar_conversions_and_custom_controls(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style;for(var name of ['margin-top','margin-right','margin-bottom','margin-left','padding-top','padding-right','padding-bottom','padding-left']){for(var value of ['12px','0','25%','2em','3rem','5vw','calc(10px + 2px)','initial','inherit','unset','revert','revert-layer','var(--Gutter)']){s.setProperty(name,value,'important');if(s.getPropertyValue(name)!==value||s.getPropertyPriority(name)!=='important')throw 'supported spacing grammar';}}
for(var name of ['margin-top','margin-right','margin-bottom','margin-left']){s.setProperty(name,'-2px','');if(s.getPropertyValue(name)!=='-2px')throw 'negative margin positive';s.setProperty(name,'auto','');if(s.getPropertyValue(name)!=='auto')throw 'margin auto positive';}s.paddingTop='calc(-3px * 2)';if(s.paddingTop!=='calc(-3px * 2)')throw 'computed range clamp positive';
s.setProperty('--Gutter','20px','');if(s.getPropertyValue('--Gutter').trim()!=='20px')throw 'case-sensitive custom positive';s.marginLeft='/* Gutter */10px';if(s.marginLeft!=='10px')throw 'ordinary comment positive';
var events=[],name={toString:function(){events.push('name');return 'margin-left';}},value={toString:function(){events.push('value');return 'nonsense';}},priority={toString:function(){events.push('priority');return '';}};var before=t.getAttribute('style');s.setProperty(name,value,priority);if(events.join(',')!=='name,value,priority'||t.getAttribute('style')!==before)throw 'conversion order';events=[];s.marginLeft=value;if(events.join(',')!=='value'||t.getAttribute('style')!==before)throw 'attribute conversion';
var marker={},abrupt={toString:function(){throw marker;}};try{s.paddingTop=abrupt;throw 'missing abrupt';}catch(e){if(e!==marker)throw e;}var failed=false;try{s.paddingTop=Symbol('value');}catch(e){failed=e instanceof TypeError;}if(!failed||t.getAttribute('style')!==before)throw 'abrupt/Symbol mutation';
"#);}
#[test]
fn css_box_spacing_mutation_real_source_budget_refusal_other_guards_and_recovery(){let(mut d,mut f,mut p)=fixture();let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let before=d.attr(n,"style").unwrap().to_owned();
for copies in [false,true]{p.begin_job();let value="20px";if copies{p.state.copy_work=0}else{p.state.host_work=value.len()*4};let commits=p.state.dom_commits;let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};assert!(b.set_style(n,"padding-top",value,"").is_err());assert_eq!(b.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(b.state.dom_commits,commits);}
p.begin_job();let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};for value in ["bad;value","url(unavailable)","\u{b}"]{assert!(b.set_style(n,"margin-left",value,"").is_err(),"{value}");}assert_eq!(b.doc.attr(n,"style"),Some(before.as_str()));drop(b);
run(&mut d,&mut f,&mut p,"var s=document.getElementById('target').style;s.marginLeft='-30px';s.marginLeft='nonsense';if(s.marginLeft!=='-30px')throw 'fresh invalid recovery';s.setProperty('padding-top','20px','important');if(s.paddingTop!=='20px'||s.getPropertyPriority('padding-top')!=='important')throw 'valid write recovery';");}


#[test]
fn css_box_spacing_whole_assignment_and_clearing_are_single_updates() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style;
for(var name of ['margin','padding'])for(var prefix of ['',name+':33px;',name+':var(--Old)!important;'+name+':2px;'])for(var mode of ['method','member','important','empty','invalid-priority','empty-member','remove','null']){
 var old='';for(var side of ['top','right','bottom','left'])old+=name+'-'+side+':20px!important;';
 var raw='--Tone:MiXeD;--tone:blue;opacity:0.5;'+prefix+old+'--unrelated:raw';t.setAttribute('style',raw);
 var o=new MutationObserver(function(){});o.observe(t,{attributes:true,attributeOldValue:true});var prior=s.getPropertyValue(name),clear=['method','member','important'].indexOf(mode)<0,priority=mode==='important'?'important':'';
 if(mode==='member')s[name]='6px 10px';else if(mode==='empty-member')s[name]='';else if(mode==='remove'){if(s.removeProperty(name)!==prior)throw 'prior getter return';}else if(mode==='null')s.setProperty(name,null,'urgent');else s.setProperty(name,clear?'':'6px 10px',mode==='invalid-priority'?'urgent':priority);
 if(s.getPropertyValue(name)!==(clear?'':'6px 10px')||s[name]!==(clear?'':'6px 10px')||s.getPropertyPriority(name)!==priority)throw 'whole spacing readback';
 for(var side of ['top','right','bottom','left'])if(t.getAttribute('style').indexOf(name+'-'+side+':')>=0||s.getPropertyPriority(name+'-'+side)!==priority)throw 'stale side or priority';
 if(s.getPropertyValue('--Tone').trim()!=='MiXeD'||s.getPropertyValue('--tone').trim()!=='blue'||s.opacity!=='0.5'||t.getAttribute('style').indexOf('--unrelated:raw')<0)throw 'unrelated source';
 var records=o.takeRecords();if(records.length!==1||records[0].oldValue!==raw)throw 'single oldValue';
 var before=t.getAttribute('style');s.setProperty(name,clear?'':'6px 10px',priority);if(t.getAttribute('style')!==before||o.takeRecords().length)throw 'repeat no-op';o.disconnect();
}
"#);
}

#[test]
fn css_box_spacing_whole_supported_tokens_conversions_detachment_and_invalid_controls() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style;
for(var name of ['margin','padding']){
 for(var value of ['initial','inherit','unset','revert','revert-layer','var(--Gutter)','calc(10px + 2px) 5%','1px 2px 3px 4px']){
  t.setAttribute('style',name+'-left:20px!important;opacity:0.5');s.setProperty(name,value,'important');if(s.getPropertyValue(name)!==value||s.getPropertyPriority(name)!=='important'||t.getAttribute('style').indexOf(name+'-left:')>=0)throw 'supported whole token';s[name]='';if(s.getPropertyValue(name)!==''||s.getPropertyPriority(name+'-left')!==''||s.opacity!=='0.5')throw 'clear whole token';
 }
 var raw=name+'-left:20px!important;opacity:0.5';t.setAttribute('style',raw);var o=new MutationObserver(function(){});o.observe(t,{attributes:true});
 for(var value of ['nonsense','1px 2px 3px 4px 5px','1/**/0px','calc(',' ']){s[name]=value;s.setProperty(name,value,'important');}s.setProperty(name,'6px','urgent');if(t.getAttribute('style')!==raw||o.takeRecords().length)throw 'invalid nonempty altered state';
 var order='',marker={},caught=false;try{s.setProperty({toString:function(){order+='n';return name;}},{toString:function(){order+='v';return '';}},{toString:function(){order+='p';throw marker;}});}catch(e){caught=e===marker;}
 if(!caught||order!=='nvp'||t.getAttribute('style')!==raw||o.takeRecords().length)throw 'abrupt conversion';
 order='';s.setProperty({toString:function(){order+='n';return name;}},{toString:function(){order+='v';return '';}},{toString:function(){order+='p';return 'urgent';}});if(order!=='nvp'||s.getPropertyValue(name+'-left')!==''||o.takeRecords().length!==1)throw 'empty conversion before priority';o.disconnect();
 t.setAttribute('style',raw);t.remove();s[name]='6px 10px';if(s.getPropertyValue(name)!=='6px 10px'||s.getPropertyPriority(name+'-left')!=='')throw 'detached update';s[name]='';document.body.appendChild(t);if(s.getPropertyValue(name)!==''||s.getPropertyValue(name+'-left')!=='')throw 'reattached clear';
}
"#);
}

#[test]
fn css_box_spacing_whole_preserves_parsed_source_other_family_and_logical_order() {
    let mut d=crate::html::parse(r#"<!doctype html><html><body><div id=target style='--quoted:"a;b";/* remove */MaRgIn /**/:var(--Gutter)!important;MARGIN-LEFT:20px!important;margin-right:30px;padding:4px!important;/* keep */unrelated:raw;margin-inline-start:7px;--margin:kept;opacity:0.5'></div></body></html>"#);
    d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);
    run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style,raw=t.getAttribute('style'),o=new MutationObserver(function(){});o.observe(t,{attributes:true,attributeOldValue:true});s.margin='';
if(t.getAttribute('style')!=='--quoted:"a;b";padding:4px!important;/* keep */unrelated:raw;margin-inline-start:7px;--margin:kept;opacity:0.5'||s.padding!=='4px'||s.getPropertyPriority('padding')!=='important')throw 'unrelated parsed source';var records=o.takeRecords();if(records.length!==1||records[0].oldValue!==raw)throw 'parsed clear record';o.disconnect();
"#);
    // Logical names are retained even while their full CSSOM surface is open.
    // Repeating the same shorthand across a later mapped declaration must move
    // the new physical reset after it, rather than incorrectly report a no-op.
    for name in ["margin","padding"] {
        for logical in ["inline", "inline-start", "inline-end", "block", "block-start", "block-end"] {
            let raw=format!("{name}:6px;{name}-{logical}:9px;--keep:value");p.begin_job();
            let changed=replace(&raw,name,"6px","",usize::MAX,&mut p.state).unwrap().unwrap();
            assert_eq!(changed,format!("{name}-{logical}:9px;--keep:value;{name}:6px;"));
            p.begin_job();assert_eq!(replace(&changed,name,"6px","",usize::MAX,&mut p.state).unwrap(),None);
            p.begin_job();let cleared=replace(&changed,name,"","",usize::MAX,&mut p.state).unwrap().unwrap();assert_eq!(cleared,format!("{name}-{logical}:9px;--keep:value;"));
        }
    }
}

#[test]
fn css_box_spacing_whole_exact_budgets_output_limit_and_atomic_recovery() {
    let (mut d,mut f,mut p)=fixture();let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();const FUNDS:usize=usize::MAX/4;
    for name in ["margin","padding"] {for value in ["6px 10px",""] {
        let raw=format!("{name}:33px;{name}-left:20px!important;{name}-top:40px!important;opacity:0.5;--Tone:red");let reset=format!("document.getElementById('target').setAttribute('style','{raw}');");
        for copies in [false,true] {
            run(&mut d,&mut f,&mut p,&reset);p.begin_job();p.state.host_work=FUNDS;p.state.copy_work=FUNDS;
            let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};b.set_style(n,name,value,"").unwrap();let needed=FUNDS-if copies {b.state.copy_work}else{b.state.host_work};assert!(needed>1);drop(b);
            for budget in [0,needed-1,needed] {
                run(&mut d,&mut f,&mut p,&reset);p.begin_job();p.state.host_work=FUNDS;p.state.copy_work=FUNDS;if copies {p.state.copy_work=budget;}else{p.state.host_work=budget;}
                let commits=p.state.dom_commits;let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};let result=b.set_style(n,name,value,"");
                if budget<needed {assert!(result.is_err(),"{name}/{value} copies={copies} budget={budget}");assert_eq!(b.doc.attr(n,"style"),Some(raw.as_str()));assert_eq!(b.state.dom_commits,commits);}else{assert!(result.is_ok());assert_ne!(b.doc.attr(n,"style"),Some(raw.as_str()));assert_eq!(b.state.dom_commits,commits.and_then(|v|v.checked_add(1)));}
            }
        }
        run(&mut d,&mut f,&mut p,&reset);p.begin_job();let output=replace(&raw,name,value,"",usize::MAX,&mut p.state).unwrap().unwrap();
        p.begin_job();assert!(replace(&raw,name,value,"",output.len()-1,&mut p.state).is_err());assert_eq!(d.attr(n,"style"),Some(raw.as_str()));p.begin_job();assert_eq!(replace(&raw,name,value,"",output.len(),&mut p.state).unwrap(),Some(output));
    }}
    p.begin_job();p.state.copy_work=0;assert_eq!(replace("opacity:0.5;--margin:kept","margin","","",0,&mut p.state).unwrap(),None);
    run(&mut d,&mut f,&mut p,"var s=document.getElementById('target').style;s.margin='6px';s.padding='10px';s.margin='';s.padding='';if(s.margin!==''||s.padding!==''||s.opacity!=='0.5')throw 'funded recovery';");
}
