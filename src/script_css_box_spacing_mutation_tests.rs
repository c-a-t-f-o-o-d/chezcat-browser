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
for(var name of names){for(var value of ['nonsense','10 px','1px 2px','1/**/0px','calc(','var(--missing;']){s.setProperty(name,value,'');s[name]=value;}if(s.getPropertyValue(name)!=='10px'||s.getPropertyPriority(name)!=='important')throw 'invalid spacing mutated';}for(var name of ['padding-top','padding-right','padding-bottom','padding-left']){s.setProperty(name,'-1px','important');s.setProperty(name,'auto','important');}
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
p.begin_job();let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};for value in ["bad;value","url(unavailable)","\u{b}"]{assert!(b.set_style(n,"margin-left",value,"").is_ok(),"{value}");}assert_eq!(b.doc.attr(n,"style"),Some(before.as_str()));drop(b);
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

#[test]
fn css_box_spacing_physical_readbacks_expand_shorthands_without_mutation() {
    let(mut d,mut f,mut p)=fixture();
    run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style,names=['top','right','bottom','left'],camel=['Top','Right','Bottom','Left'];
for(var family of ['margin','padding']) {
 for(var row of [['0','0','0','0','0'],['1px','1px','1px','1px','1px'],['1px 2px','1px','2px','1px','2px'],['1px 2px 3px','1px','2px','3px','2px'],['1px 2px 3px 4px','1px','2px','3px','4px'],['calc(1px + 2px) 5%','calc(1px + 2px)','5%','calc(1px + 2px)','5%']]) {
  t.setAttribute('style',family+':'+row[0]+'!important;opacity:0.5;--Tone:red');var before=t.getAttribute('style'),count=s.length,first=s[0],o=new MutationObserver(function(){});o.observe(t,{attributes:true});
  for(var i=0;i<4;i++)if(s.getPropertyValue(family+'-'+names[i])!==row[i+1]||s[family+camel[i]]!==row[i+1]||s.getPropertyPriority(family+'-'+names[i])!=='important')throw 'physical spacing component';
  if(t.getAttribute('style')!==before||s.length!==count||s[0]!==first||o.takeRecords().length)throw 'readback mutated declaration';o.disconnect();
 }
 for(var value of ['initial','inherit','unset','revert','revert-layer']){t.setAttribute('style',family+':'+value);for(var side of names)if(s.getPropertyValue(family+'-'+side)!==value)throw 'wide spacing component';}
 for(var row of [[family+'-left:9px;'+family+':1px 2px','2px'],[family+':1px 2px;'+family+'-left:9px','9px'],[family+'-left:9px!important;'+family+':1px 2px','9px'],[family+':1px 2px!important;'+family+'-left:9px','2px'],[family+'-left:9px!important;'+family+':1px 2px!important','2px'],[family+':1px 2px!important;'+family+'-left:9px!important','9px'],[family+'-left:9px;'+family+':bogus','9px'],[family+':1px 2px;'+family+'-left:bogus','2px'],[family.toUpperCase()+':/* var(--Ignored) */3px/**/4px !/**/important','4px']]){t.setAttribute('style',row[0]);if(s.getPropertyValue(family+'-left')!==row[1])throw 'physical spacing priority/source order';}
 for(var value of ['var(--Gutter)','var(--Gutter, 1px 2px)','calc(var(--Gutter) + 1px)']){t.setAttribute('style',family+'-left:9px;'+family+':'+value+'!important');if(s.getPropertyValue(family)!==value)throw 'pending raw shorthand';for(var side of names)if(s.getPropertyValue(family+'-'+side)!==''||s.getPropertyPriority(family+'-'+side)!=='important')throw 'pending physical spacing';}
}
t.setAttribute('style','margin:-2px auto 3px -4px;padding:5px 6px');if(s.marginTop!=='-2px'||s.marginRight!=='auto'||s.marginBottom!=='3px'||s.marginLeft!=='-4px'||s.paddingLeft!=='6px')throw 'margin range and distinct family';
"#);
}

#[test]
fn css_box_spacing_physical_readbacks_preserve_raw_mutation_and_detached_handles() {
    let(mut d,mut f,mut p)=fixture();
    run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style;t.setAttribute('style','margin:1px 2px;padding:3px 4px;opacity:0.5');
s.marginLeft='8px';s.paddingTop='9px';if(s.margin!=='1px 2px'||s.padding!=='3px 4px'||s.marginLeft!=='8px'||s.marginRight!=='2px'||s.marginTop!=='1px'||s.paddingTop!=='9px'||s.paddingRight!=='4px'||s.paddingBottom!=='3px'||s.opacity!=='0.5')throw 'raw mutation selection';
var raw=t.getAttribute('style');if(raw.indexOf('margin:1px 2px')<0||raw.indexOf('padding:3px 4px')<0)throw 'readback rewrote parents';
var o=new MutationObserver(function(){});o.observe(t,{attributes:true});s.marginLeft='bogus';s.paddingTop='-1px';if(t.getAttribute('style')!==raw||s.marginLeft!=='8px'||s.paddingTop!=='9px'||o.takeRecords().length)throw 'invalid mutation changed getter';o.disconnect();
t.remove();if(s.marginBottom!=='1px'||s.paddingLeft!=='4px')throw 'detached spacing read';s.margin='5px 6px';s.padding='7px 8px';if(s.marginLeft!=='6px'||s.paddingTop!=='7px')throw 'detached whole reset';document.body.appendChild(t);if(s.marginLeft!=='6px'||s.paddingRight!=='8px')throw 'reattached spacing read';
s.margin='';if(s.marginLeft!==''||s.marginTop!==''||s.paddingTop!=='7px'||s.opacity!=='0.5')throw 'separate family removal';s.padding='';if(s.paddingTop!==''||s.paddingLeft!=='')throw 'whole padding removal';
"#);
}

#[test]
fn css_box_spacing_physical_readbacks_exact_work_copy_refusal_and_recovery() {
    let(d,_f,mut p)=fixture();
    let source="margin:/* var(--Ignored) */calc(1px + 2px) 4px!important;margin-left:9px;padding:5px 6px 7px 8px!important;padding-top:9px";
    for(family,expected)in [("margin",["calc(1px + 2px)","4px","calc(1px + 2px)","4px"]),("padding",["5px","6px","7px","8px"])] {
        for(side,value)in ["top","right","bottom","left"].into_iter().zip(expected) {
            let name=format!("{family}-{side}");p.begin_job();let work=p.state.host_work;let copies=p.state.copy_work;
            assert_eq!(super::winner(source,&name,&mut p.state).unwrap().unwrap().1,value);
            let used_work=work-p.state.host_work;let used_copies=copies-p.state.copy_work;assert!(used_work>1&&used_copies>1);
            for copy_budget in [false,true] {for budget in [0,if copy_budget{used_copies-1}else{used_work-1},if copy_budget{used_copies}else{used_work}] {
                p.begin_job();p.state.host_work=used_work;p.state.copy_work=used_copies;
                if copy_budget{p.state.copy_work=budget;}else{p.state.host_work=budget;}
                let commits=p.state.dom_commits;let nodes=d.nodes.len();let result=super::winner(source,&name,&mut p.state);
                assert_eq!(result.is_ok(),budget==if copy_budget{used_copies}else{used_work});
                if let Ok(Some((_,raw)))=result{assert_eq!(raw,value);}
                assert_eq!(p.state.dom_commits,commits);assert_eq!(d.nodes.len(),nodes);
            }}
            p.begin_job();assert_eq!(super::winner(source,&name,&mut p.state).unwrap().unwrap().1,value);
        }
    }
}

#[test]
fn css_scroll_spacing_physical_readbacks_mapping_priority_pending_and_read_only() {
    let(mut d,mut f,mut p)=fixture();
    run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style,sides=['top','right','bottom','left'],ends=['Top','Right','Bottom','Left'];
for(var pair of [['scroll-margin','scrollMargin'],['scroll-padding','scrollPadding']]) {
 var family=pair[0],camel=pair[1];
 for(var row of [['0','0','0','0','0'],['1px','1px','1px','1px','1px'],['1px 2px','1px','2px','1px','2px'],['1px 2px 3px','1px','2px','3px','2px'],['1px 2px 3px 4px','1px','2px','3px','4px'],['calc(1px + 2px) 4em','calc(1px + 2px)','4em','calc(1px + 2px)','4em']]) {
  t.setAttribute('style',family+':'+row[0]+'!important;opacity:0.5;--Tone:red');var before=t.getAttribute('style'),count=s.length,first=s[0],o=new MutationObserver(function(){});o.observe(t,{attributes:true});
  for(var i=0;i<4;i++)if(s.getPropertyValue(family+'-'+sides[i])!==row[i+1]||s[camel+ends[i]]!==row[i+1]||s.getPropertyPriority(family+'-'+sides[i])!=='important')throw 'physical scroll spacing component';
  if(t.getAttribute('style')!==before||s.length!==count||s[0]!==first||s.opacity!=='0.5'||s.getPropertyValue('--Tone').trim()!=='red'||o.takeRecords().length)throw 'scroll spacing getter mutation';o.disconnect();
 }
 for(var value of ['initial','inherit','unset','revert','revert-layer']){t.setAttribute('style',family+':'+value);for(var side of sides)if(s.getPropertyValue(family+'-'+side)!==value)throw 'scroll spacing wide component';}
 for(var row of [[family+'-left:9px;'+family+':1px 2px','2px'],[family+':1px 2px;'+family+'-left:9px','9px'],[family+'-left:9px!important;'+family+':1px 2px','9px'],[family+':1px 2px!important;'+family+'-left:9px','2px'],[family+'-left:9px!important;'+family+':1px 2px!important','2px'],[family+':1px 2px!important;'+family+'-left:9px!important','9px'],[family+'-left:9px;'+family+':bogus','9px'],[family+':1px 2px;'+family+'-left:bogus','2px'],[family.toUpperCase()+':/* var(--Ignored) */3px/**/4px !/**/important','4px']]){t.setAttribute('style',row[0]);if(s.getPropertyValue(family+'-left')!==row[1])throw 'scroll spacing priority/source order';}
 for(var value of ['var(--Gap)','var(--Gap, 1px 2px)','calc(var(--Gap) + 1px)']){t.setAttribute('style',family+'-left:9px;'+family+':'+value+'!important');if(s.getPropertyValue(family)!==value)throw 'pending raw scroll spacing';for(var side of sides)if(s.getPropertyValue(family+'-'+side)!==''||s.getPropertyPriority(family+'-'+side)!=='important')throw 'pending physical scroll spacing';}
}
t.setAttribute('style','scroll-margin:-2px 3px -4px 5px;scroll-padding:auto 12% 3px 4em');if(s.scrollMarginTop!=='-2px'||s.scrollMarginBottom!=='-4px'||s.scrollPaddingTop!=='auto'||s.scrollPaddingRight!=='12%'||s.scrollPaddingBottom!=='3px'||s.scrollPaddingLeft!=='4em')throw 'distinct scroll spacing grammar';
"#);
}

#[test]
fn css_scroll_spacing_physical_readbacks_preserve_raw_mutations_and_detached_handles() {
    let(mut d,mut f,mut p)=fixture();
    run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style;t.setAttribute('style','scroll-margin:1px 2px;scroll-padding:3px 4px;opacity:0.5');
s.scrollMarginLeft='-8px';s.scrollPaddingTop='9px';if(s.scrollMarginLeft!=='-8px'||s.scrollMarginRight!=='2px'||s.scrollMarginTop!=='1px'||s.scrollPaddingTop!=='9px'||s.scrollPaddingRight!=='4px'||s.scrollPaddingBottom!=='3px'||s.opacity!=='0.5')throw 'scroll spacing raw mutation selection';
var raw=t.getAttribute('style');for(var family of ['scroll-margin','scroll-padding'])for(var side of ['top','right','bottom','left']){s.getPropertyValue(family+'-'+side);s.getPropertyPriority(family+'-'+side);}if(t.getAttribute('style')!==raw)throw 'scroll spacing getter rewrote edited source';
var o=new MutationObserver(function(){});o.observe(t,{attributes:true});for(var value of ['bogus','auto','10%'])s.scrollMarginLeft=value;for(var value of ['bogus','-1px','-3%'])s.scrollPaddingTop=value;if(t.getAttribute('style')!==raw||s.scrollMarginLeft!=='-8px'||s.scrollPaddingTop!=='9px'||o.takeRecords().length)throw 'invalid scroll spacing mutation';o.disconnect();
t.remove();if(s.scrollMarginBottom!=='1px'||s.scrollPaddingLeft!=='4px')throw 'detached scroll spacing';document.body.appendChild(t);if(s.scrollMarginLeft!=='-8px'||s.scrollPaddingTop!=='9px')throw 'reattached scroll spacing';
t.setAttribute('style','scroll-margin:5px 6px;scroll-padding:7px 8px;opacity:0.5');s.scrollMargin='';if(s.scrollMarginLeft!==''||s.scrollMarginTop!==''||s.scrollPaddingTop!=='7px'||s.opacity!=='0.5')throw 'separate scroll family removal';s.scrollPadding='';if(s.scrollPaddingTop!==''||s.scrollPaddingLeft!=='')throw 'scroll padding removal';
"#);
}

#[test]
fn css_scroll_spacing_physical_readbacks_exact_work_copy_refusal_and_recovery() {
    let(d,_f,mut p)=fixture();
    let source="scroll-margin:/* var(--Ignored) */calc(1px + 2px) -4px!important;scroll-margin-left:9px;scroll-padding:auto 6% 7px 8px!important;scroll-padding-top:9px";
    for(family,expected)in [("scroll-margin",["calc(1px + 2px)","-4px","calc(1px + 2px)","-4px"]),("scroll-padding",["auto","6%","7px","8px"])] {
        for(side,value)in ["top","right","bottom","left"].into_iter().zip(expected) {
            let name=format!("{family}-{side}");p.begin_job();let work=p.state.host_work;let copies=p.state.copy_work;
            assert_eq!(super::winner(source,&name,&mut p.state).unwrap().unwrap().1,value);
            let used_work=work-p.state.host_work;let used_copies=copies-p.state.copy_work;assert!(used_work>1&&used_copies>1);
            for copy_budget in [false,true] {for budget in [0,if copy_budget{used_copies-1}else{used_work-1},if copy_budget{used_copies}else{used_work}] {
                p.begin_job();p.state.host_work=used_work;p.state.copy_work=used_copies;
                if copy_budget{p.state.copy_work=budget;}else{p.state.host_work=budget;}
                let commits=p.state.dom_commits;let nodes=d.nodes.len();let result=super::winner(source,&name,&mut p.state);
                assert_eq!(result.is_ok(),budget==if copy_budget{used_copies}else{used_work});
                if let Ok(Some((_,raw)))=result{assert_eq!(raw,value);}
                assert_eq!(p.state.dom_commits,commits);assert_eq!(d.nodes.len(),nodes);
            }}
            p.begin_job();assert_eq!(super::winner(source,&name,&mut p.state).unwrap().unwrap().1,value);
        }
    }
}

#[test]
fn css_scroll_spacing_whole_assignment_and_clearing_reset_all_physical_sides() {
    let(mut d,mut f,mut p)=fixture();
    run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style,sides=['top','right','bottom','left'];
for(var pair of [['scroll-margin','scrollMargin'],['scroll-padding','scrollPadding']])for(var prefix of ['',pair[0]+':33px;',pair[0]+':var(--Old)!important;'+pair[0]+':2px;'])for(var mode of ['method','member','important','remove','empty','empty-member','null']){
 var name=pair[0],camel=pair[1],raw='--Tone:MiXeD;--tone:blue;opacity:0.5;'+prefix;for(var side of sides)raw+=name+'-'+side+':20px!important;';raw+='--unrelated:raw';t.setAttribute('style',raw);
 var o=new MutationObserver(function(){});o.observe(t,{attributes:true,attributeOldValue:true});var prior=s.getPropertyValue(name),clear=['method','member','important'].indexOf(mode)<0,priority=mode==='important'?'important':'';
 if(mode==='member')s[camel]='6px 10px';else if(mode==='empty-member')s[camel]='';else if(mode==='remove'){if(s.removeProperty(name)!==prior)throw 'whole removal return';}else if(mode==='null')s.setProperty(name,null,'urgent');else s.setProperty(name,clear?'':'6px 10px',mode==='empty'?'urgent':priority);
 if(s.getPropertyValue(name)!==(clear?'':'6px 10px')||s[camel]!==(clear?'':'6px 10px')||s.getPropertyPriority(name)!==priority)throw 'whole scroll reset';
 for(var i=0;i<4;i++){if(t.getAttribute('style').indexOf(name+'-'+sides[i]+':')>=0||s.getPropertyValue(name+'-'+sides[i])!==(clear?'':i%2?'10px':'6px')||s.getPropertyPriority(name+'-'+sides[i])!==priority)throw 'stale physical scroll side';}
 if(s.getPropertyValue('--Tone').trim()!=='MiXeD'||s.getPropertyValue('--tone').trim()!=='blue'||s.opacity!=='0.5'||t.getAttribute('style').indexOf('--unrelated:raw')<0)throw 'unrelated source';
 var records=o.takeRecords();if(records.length!==1||records[0].oldValue!==raw)throw 'one atomic scroll reset';var before=t.getAttribute('style');s.setProperty(name,clear?'':'6px 10px',priority);if(t.getAttribute('style')!==before||o.takeRecords().length)throw 'repeat scroll reset no-op';o.disconnect();
}
"#);
}

#[test]
fn css_scroll_spacing_whole_preserves_invalid_detached_and_logical_order_controls() {
    let(mut d,mut f,mut p)=fixture();
    run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style;
for(var pair of [['scroll-margin','scrollMargin'],['scroll-padding','scrollPadding']]){
 var name=pair[0],camel=pair[1],raw=name+'-left:20px!important;opacity:0.5;--quoted:kept';t.setAttribute('style',raw);var o=new MutationObserver(function(){});o.observe(t,{attributes:true});
 for(var value of ['nonsense','1px 2px 3px 4px 5px','1/**/0px','calc(',' ']){s[camel]=value;s.setProperty(name,value,'important');}s.setProperty(name,'6px','urgent');s[camel]=name==='scroll-margin'?'auto':'-1px';if(t.getAttribute('style')!==raw||o.takeRecords().length)throw 'invalid scroll family changed';
 var order='',marker={},caught=false;try{s.setProperty({toString:function(){order+='n';return name;}},{toString:function(){order+='v';return '';}},{toString:function(){order+='p';throw marker;}});}catch(e){caught=e===marker;}if(!caught||order!=='nvp'||t.getAttribute('style')!==raw||o.takeRecords().length)throw 'abrupt reset conversion';o.disconnect();
 t.remove();s[camel]='6px 10px';if(s.getPropertyValue(name+'-left')!=='10px'||s.getPropertyPriority(name+'-left')!=='')throw 'detached reset';s[camel]='';document.body.appendChild(t);if(s.getPropertyValue(name+'-left')!==''||s.opacity!=='0.5'||s.getPropertyValue('--quoted').trim()!=='kept')throw 'reattached reset';
 for(var value of ['initial','inherit','unset','revert','revert-layer','var(--Gap)','calc(10px + 2px) 4px']){t.setAttribute('style',name+'-left:20px!important;opacity:0.5');s.setProperty(name,value,'important');if(s.getPropertyValue(name)!==value||s.getPropertyPriority(name)!=='important'||t.getAttribute('style').indexOf(name+'-left:')>=0)throw 'admitted reset tokens';s[camel]='';if(s.getPropertyValue(name+'-left')!==''||s.opacity!=='0.5')throw 'admitted clear';}
}
t.setAttribute('style','scroll-margin-left:20px!important;scroll-padding:3px 4px!important;opacity:0.5');s.scrollMargin='';if(s.scrollMarginLeft!==''||s.scrollPaddingLeft!=='4px'||s.getPropertyPriority('scroll-padding-left')!=='important')throw 'distinct family preservation';
"#);
    // Keep logical declarations until their own CSSOM support is qualified,
    // while preserving the physical reset's order after any later logical row.
    for name in ["scroll-margin","scroll-padding"] {
        for logical in ["inline","inline-start","inline-end","block","block-start","block-end"] {
            let raw=format!("{name}:6px;{name}-{logical}:9px;--keep:value");p.begin_job();
            let changed=replace(&raw,name,"6px","",usize::MAX,&mut p.state).unwrap().unwrap();
            assert_eq!(changed,format!("{name}-{logical}:9px;--keep:value;{name}:6px;"));
            p.begin_job();assert_eq!(replace(&changed,name,"6px","",usize::MAX,&mut p.state).unwrap(),None);
            p.begin_job();assert_eq!(replace(&changed,name,"","",usize::MAX,&mut p.state).unwrap(),Some(format!("{name}-{logical}:9px;--keep:value;")));
        }
        let raw=format!("--quoted:\"a;b\";/* remove */{} /**/:var(--Gap)!important;{}-LEFT:20px!important;/* keep */unrelated:raw;--{}:kept",name.to_uppercase(),name.to_uppercase(),name);
        p.begin_job();assert_eq!(replace(&raw,name,"","",usize::MAX,&mut p.state).unwrap(),Some(format!("--quoted:\"a;b\";/* keep */unrelated:raw;--{name}:kept")));
    }
}

#[test]
fn css_scroll_spacing_whole_exact_work_copy_string_refusal_and_atomic_recovery() {
    let(mut d,mut f,mut p)=fixture();let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();const FUNDS:usize=usize::MAX/4;
    for name in ["scroll-margin","scroll-padding"] {for value in ["6px 10px",""] {
        let raw=format!("{name}:33px;{name}-left:20px!important;{name}-top:40px!important;opacity:0.5;--Tone:red");let reset=format!("document.getElementById('target').setAttribute('style','{raw}');");
        for copies in [false,true] {
            run(&mut d,&mut f,&mut p,&reset);p.begin_job();p.state.host_work=FUNDS;p.state.copy_work=FUNDS;
            let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};b.set_style(n,name,value,"").unwrap();let needed=FUNDS-if copies{b.state.copy_work}else{b.state.host_work};assert!(needed>1);drop(b);
            for budget in [0,needed-1,needed] {
                run(&mut d,&mut f,&mut p,&reset);p.begin_job();p.state.host_work=FUNDS;p.state.copy_work=FUNDS;if copies{p.state.copy_work=budget;}else{p.state.host_work=budget;}
                let commits=p.state.dom_commits;let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};let result=b.set_style(n,name,value,"");
                if budget<needed{assert!(result.is_err(),"{name}/{value} copies={copies} budget={budget}");assert_eq!(b.doc.attr(n,"style"),Some(raw.as_str()));assert_eq!(b.state.dom_commits,commits);}else{assert!(result.is_ok());assert_ne!(b.doc.attr(n,"style"),Some(raw.as_str()));assert_eq!(b.state.dom_commits,commits.and_then(|v|v.checked_add(1)));}
            }
        }
        run(&mut d,&mut f,&mut p,&reset);p.begin_job();let output=replace(&raw,name,value,"",usize::MAX,&mut p.state).unwrap().unwrap();
        p.begin_job();assert!(replace(&raw,name,value,"",output.len()-1,&mut p.state).is_err());assert_eq!(d.attr(n,"style"),Some(raw.as_str()));p.begin_job();assert_eq!(replace(&raw,name,value,"",output.len(),&mut p.state).unwrap(),Some(output));
    }}
    p.begin_job();p.state.copy_work=0;assert_eq!(replace("opacity:0.5;--scroll-margin:kept","scroll-margin","","",0,&mut p.state).unwrap(),None);
    run(&mut d,&mut f,&mut p,"var s=document.getElementById('target').style;s.scrollMargin='-6px';s.scrollPadding='10px';s.scrollMargin='';s.scrollPadding='';if(s.scrollMarginLeft!==''||s.scrollPaddingTop!==''||s.opacity!=='0.5')throw 'funded scroll recovery';");
}

#[test]
fn css_scroll_spacing_side_edits_preserve_siblings_priorities_and_atomic_notifications() {
    let(mut d,mut f,mut p)=fixture();
    run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style,sides=['top','right','bottom','left'],ends=['Top','Right','Bottom','Left'];
for(var pair of [['scroll-margin','scrollMargin'],['scroll-padding','scrollPadding']])for(var side=0;side<4;side++)for(var mode of ['method','member','important','remove','empty','empty-member']){
 var family=pair[0],camel=pair[1],name=family+'-'+sides[side],clear=mode==='remove'||mode==='empty'||mode==='empty-member';
 t.setAttribute('style',family+':1px 2px 3px 4px!important;'+name+':12px;opacity:0.5;--kept:yes');
 var before=t.getAttribute('style'),o=new MutationObserver(function(){});o.observe(t,{attributes:true,attributeOldValue:true});
 if(mode==='method')s.setProperty(name,'9px','');if(mode==='member')s[camel+ends[side]]='9px';if(mode==='important')s.setProperty(name,'9px','important');if(mode==='remove')s.removeProperty(name);if(mode==='empty')s.setProperty(name,'','');if(mode==='empty-member')s[camel+ends[side]]='';
 for(var i=0;i<4;i++){var expected=i===side?(clear?'':'9px'):String(i+1)+'px',priority=i===side?(mode==='important'?'important':''):'important';if(s.getPropertyValue(family+'-'+sides[i])!==expected||s[camel+ends[i]]!==expected||s.getPropertyPriority(family+'-'+sides[i])!==priority)throw 'side value or retained priority';}
 if(s.opacity!=='0.5'||s.getPropertyValue('--kept').trim()!=='yes')throw 'unrelated source';var records=o.takeRecords();if(records.length!==1||records[0].oldValue!==before)throw 'side atomic notification';
 var raw=t.getAttribute('style');s.setProperty(name,clear?'':'9px',mode==='important'?'important':'');if(t.getAttribute('style')!==raw||o.takeRecords().length)throw 'repeat side mutation';o.disconnect();
}
"#);
}

#[test]
fn css_scroll_spacing_side_noops_invalid_and_detached_handles_preserve_source() {
    let(mut d,mut f,mut p)=fixture();
    run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style;
for(var family of ['scroll-margin','scroll-padding']){
 t.setAttribute('style',family+':/* var(--Ignored) */calc(1px + 2px) 4px!important;opacity:0.5');var raw=t.getAttribute('style'),o=new MutationObserver(function(){});o.observe(t,{attributes:true});
 s.setProperty(family+'-left','4px','important');if(t.getAttribute('style')!==raw||o.takeRecords().length)throw 'effective parent no-op';
 for(var bad of ['nonsense','1px 2px','calc(','1/**/0px'])s.setProperty(family+'-left',bad,'important');s.setProperty(family+'-left','8px','urgent');if(t.getAttribute('style')!==raw||o.takeRecords().length)throw 'invalid side edit';o.disconnect();
 t.remove();s.setProperty(family+'-left','8px','');if(s.getPropertyValue(family+'-top')!=='calc(1px + 2px)'||s.getPropertyValue(family+'-left')!=='8px'||s.getPropertyPriority(family+'-top')!=='important')throw 'detached side edit';document.body.appendChild(t);
}
"#);
}

#[test]
fn css_scroll_spacing_side_exact_work_copy_string_refusal_and_recovery() {
    let(mut d,mut f,mut p)=fixture();let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();const FUNDS:usize=usize::MAX/4;
    for family in ["scroll-margin","scroll-padding"] {for value in ["9px",""] {
        let name=format!("{family}-left");let raw=format!("--quoted:\"a;b\";{family}:1px 2px 3px 4px!important;{family}-left:12px;{family}-inline-start:7px;opacity:0.5;--Tone:red");
        for copies in [false,true] {
            p.begin_job();p.state.host_work=FUNDS;p.state.copy_work=FUNDS;let output=replace(&raw,&name,value,"",usize::MAX,&mut p.state).unwrap().unwrap();let needed=FUNDS-if copies{p.state.copy_work}else{p.state.host_work};assert!(needed>1);
            assert!(output.contains("--quoted:\"a;b\";")&&output.contains(&format!("{family}-inline-start:7px;"))&&output.contains("opacity:0.5;--Tone:red"));
            for budget in [0,needed-1,needed] {
                p.begin_job();p.state.host_work=FUNDS;p.state.copy_work=FUNDS;if copies{p.state.copy_work=budget;}else{p.state.host_work=budget;}
                let result=replace(&raw,&name,value,"",usize::MAX,&mut p.state);assert_eq!(result.is_ok(),budget==needed);if let Ok(actual)=result{assert_eq!(actual,Some(output.clone()));}
            }
            p.begin_job();assert!(replace(&raw,&name,value,"",output.len()-1,&mut p.state).is_err());p.begin_job();assert_eq!(replace(&raw,&name,value,"",output.len(),&mut p.state).unwrap(),Some(output));
        }
        let setup=format!("document.getElementById('target').setAttribute('style','{family}:1px 2px 3px 4px!important;opacity:0.5');");
        run(&mut d,&mut f,&mut p,&setup);p.begin_job();p.state.host_work=FUNDS;p.state.copy_work=FUNDS;
        let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};b.set_style(n,&name,value,"").unwrap();let work=FUNDS-b.state.host_work;let copies=FUNDS-b.state.copy_work;drop(b);
        for copy_budget in [false,true] {for budget in [0,if copy_budget{copies-1}else{work-1},if copy_budget{copies}else{work}] {
            run(&mut d,&mut f,&mut p,&setup);let before=d.attr(n,"style").unwrap().to_owned();p.begin_job();p.state.host_work=FUNDS;p.state.copy_work=FUNDS;if copy_budget{p.state.copy_work=budget;}else{p.state.host_work=budget;}let commits=p.state.dom_commits;
            let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};let result=b.set_style(n,&name,value,"");if budget<if copy_budget{copies}else{work}{assert!(result.is_err());assert_eq!(b.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(b.state.dom_commits,commits);}else{assert!(result.is_ok());assert_eq!(b.state.dom_commits,commits.and_then(|v|v.checked_add(1)));}
        }}
    }}
}

#[test]
fn css_scroll_spacing_side_pending_substitution_survives_mutation_and_custom_property_changes() {
    let(mut d,mut f,mut p)=fixture();let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();
    for family in ["scroll-margin","scroll-padding"] {for side in 0..4 {for clear in [false,true] {
        let setup=format!("document.getElementById('target').setAttribute('style','--Gap:1px 2px 3px 4px;{family}:var(--Gap)!important;opacity:0.5');");run(&mut d,&mut f,&mut p,&setup);
        let name=format!("{family}-{}",["top","right","bottom","left"][side]);p.begin_job();let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};let result=b.set_style(n,&name,if clear{""}else{"9px"},"");assert!(result.is_ok(),"Pending-substitution qualification must succeed without losing sibling semantics: {family}/{side}/clear={clear}: {result:?}");drop(b);
        for values in [[1,2,3,4],[8,12,16,20]] {
            let update=format!("document.getElementById('target').style.setProperty('--Gap','{}px {}px {}px {}px');",values[0],values[1],values[2],values[3]);run(&mut d,&mut f,&mut p,&update);
            let styles=crate::css::compute(&d,&HashMap::new());let actual=if family=="scroll-margin"{styles[n].scroll_margin.clone()}else{styles[n].scroll_padding.clone()};
            for i in 0..4 {let expected=if i==side{if clear{if family=="scroll-margin"{crate::css::Length::Px(0.0)}else{crate::css::Length::Auto}}else{crate::css::Length::Px(9.0)}}else{crate::css::Length::Px(values[i]as f32)};assert_eq!(actual[i],expected,"pending sibling {family}/{side}/{i}");}
        }
    }}}
}

#[test]
fn css_scroll_spacing_side_pending_cssom_enumeration_text_and_attribute_invalidation() {
    let(mut d,mut f,mut p)=fixture();
    run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style;
t.setAttribute('style','--Gap:1px 2px 3px 4px;--Pad:5px 6px 7px 8px;scroll-margin:var(--Gap)!important;scroll-padding:var(--Pad)!important;opacity:0.5');
s.scrollMarginTop='9px';s.scrollPaddingTop='10px';
var raw=t.getAttribute('style'),o=new MutationObserver(function(){});o.observe(t,{attributes:true});
if(s.scrollMarginTop!=='9px'||s.scrollPaddingTop!=='10px'||s.getPropertyPriority('scroll-margin-top')!==''||s.getPropertyPriority('scroll-padding-top')!=='')throw 'pending edited side readback';
for(var family of ['scroll-margin','scroll-padding'])for(var side of ['right','bottom','left']){var name=family+'-'+side;if(s.getPropertyValue(name)!==''||s.getPropertyPriority(name)!=='important')throw 'native pending value or priority';var found=false;for(var i=0;i<s.length;i++)if(s.item(i)===name)found=true;if(!found)throw 'pending enumeration';}
if(s.length!==11||s.scrollMargin!==''||s.scrollPadding!=='')throw 'partial pending shorthand';
var text=s.cssText;if(text.indexOf('var(--Gap)')>=0||text.indexOf('var(--Pad)')>=0||text.indexOf('scroll-margin-right:  !important;')<0||text.indexOf('scroll-padding-left:  !important;')<0)throw 'pending serialization exposed source';
if(t.getAttribute('style')!==raw||o.takeRecords().length)throw 'pending getter mutation';o.disconnect();
s.scrollMargin='';if(s.getPropertyPriority('scroll-margin-left')!==''||s.getPropertyPriority('scroll-padding-left')!=='important'||s.scrollPaddingTop!=='10px')throw 'pending whole reset';
var serialized=t.getAttribute('style');t.setAttribute('style',serialized);if(s.getPropertyPriority('scroll-padding-left')!==''||s.scrollPaddingTop!=='10px')throw 'same-text attribute failed to reparse';
t.setAttribute('style','scroll-padding:var(--Pad)!important;--Pad:4px 5px');s.scrollPaddingLeft='8px';s.cssText='opacity:0.25';if(s.length!==1||s.opacity!=='0.25'||s.getPropertyPriority('scroll-padding-top')!=='')throw 'cssText failed to invalidate pending state';
"#);
    assert!(d.pending_scroll_styles.is_empty());
}

#[test]
fn css_scroll_spacing_side_pending_exact_funding_and_retained_refusal_are_atomic() {
    let(mut d,mut f,mut p)=fixture();let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();const FUNDS:usize=usize::MAX/4;
    let setup="document.getElementById('target').setAttribute('style','--Gap:1px 2px 3px 4px;scroll-margin:var(--Gap)!important;opacity:0.5');";
    // Compare exact budgets with the same already-reserved owner backing.
    run(&mut d,&mut f,&mut p,setup);p.begin_job();let mut warm=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};warm.set_style(n,"scroll-margin-top","9px","").unwrap();drop(warm);
    run(&mut d,&mut f,&mut p,setup);p.begin_job();p.state.host_work=FUNDS;p.state.copy_work=FUNDS;
    let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};b.set_style(n,"scroll-margin-top","9px","").unwrap();let work=FUNDS-b.state.host_work;let copies=FUNDS-b.state.copy_work;drop(b);
    for copy_budget in [false,true] {for budget in [0,if copy_budget{copies-1}else{work-1},if copy_budget{copies}else{work}] {
        run(&mut d,&mut f,&mut p,setup);let raw=d.attr(n,"style").unwrap().to_owned();p.begin_job();p.state.host_work=FUNDS;p.state.copy_work=FUNDS;if copy_budget{p.state.copy_work=budget;}else{p.state.host_work=budget;}let commits=p.state.dom_commits;let retained=p.state.retained;
        let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};let result=b.set_style(n,"scroll-margin-top","9px","");
        if budget<if copy_budget{copies}else{work}{assert!(result.is_err());assert_eq!(b.doc.attr(n,"style"),Some(raw.as_str()));assert!(b.doc.pending_scroll_styles.is_empty());assert_eq!(b.state.dom_commits,commits);assert_eq!(b.state.retained,retained);}else{assert!(result.is_ok(),"{result:?}");assert_eq!(b.doc.pending_scroll_styles[&n].len(),3);}
    }}
    run(&mut d,&mut f,&mut p,setup);p.begin_job();let retained=p.state.retained;let limit=p.state.retained_limit;let raw=d.attr(n,"style").unwrap().to_owned();let commits=p.state.dom_commits;p.state.retained_limit=retained;
    let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};assert!(b.set_style(n,"scroll-margin-top","9px","").is_err());assert_eq!(b.doc.attr(n,"style"),Some(raw.as_str()));assert!(b.doc.pending_scroll_styles.is_empty());assert_eq!(b.state.retained,retained);assert_eq!(b.state.dom_commits,commits);b.state.retained_limit=limit;drop(b);
    p.begin_job();let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};b.set_style(n,"scroll-margin-top","9px","").unwrap();drop(b);
    let copied=crate::css::pending_scroll::copy_store(&d.pending_scroll_styles,|_,_|Ok(())).unwrap();assert_eq!(copied[&n].len(),3);assert_eq!(copied[&n][0].source,d.pending_scroll_styles[&n][0].source);assert_ne!(copied[&n][0].source.as_ptr(),d.pending_scroll_styles[&n][0].source.as_ptr());
}


#[test]
fn css_scroll_spacing_side_pending_duplicate_noops_and_source_order() {
    let(mut d,mut f,mut p)=fixture();
    run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style;
for(var family of ['scroll-margin','scroll-padding'])for(var side of ['top','right','bottom','left'])for(var important of ['', 'important']){
 var suffix=important?'!important':'',name=family+'-'+side;
 t.setAttribute('style','--Gap:1px 2px 3px 4px;'+family+':var(--Gap)'+suffix+';'+name+':9px'+suffix+';opacity:0.5');
 var raw=t.getAttribute('style'),o=new MutationObserver(function(){});o.observe(t,{attributes:true});
 s.setProperty(name,'9px',important);if(t.getAttribute('style')!==raw||o.takeRecords().length)throw 'pending duplicate effective no-op';o.disconnect();
}
"#);
    for family in ["scroll-margin","scroll-padding"] {for logical_after in [false,true] {
        let parent=format!("{family}:var(--Gap);");let logical=format!("{family}-inline-start:45px;");
        let raw=format!("--Gap:1px 2px 3px 4px;{}{}opacity:0.5",if logical_after{&parent}else{&logical},if logical_after{&logical}else{&parent});
        // Attribute setters reject unsupported logical properties. The parser
        // retains authored unknown declarations; exercise that existing path.
        let mut d=crate::html::parse(&format!("<!doctype html><html><body><div id=target style='{raw}'></div></body></html>"));d.scripting_enabled=true;
        let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);
        p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);
        let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();
        run(&mut d,&mut f,&mut p,&format!("document.getElementById('target').style.setProperty('{family}-right','9px');"));
        // Logical computed mapping remains open; preserve its authored position.
        let edited=d.attr(n,"style").unwrap();assert_eq!(edited.find(&format!("{family}-inline-start:")).unwrap()>edited.find(&format!("{family}-left:")).unwrap(),logical_after);
        for values in [[1,2,3,4],[8,12,16,20]] {
            run(&mut d,&mut f,&mut p,&format!("document.getElementById('target').style.setProperty('--Gap','{}px {}px {}px {}px');",values[0],values[1],values[2],values[3]));
            let styles=crate::css::compute(&d,&HashMap::new());let actual=if family=="scroll-margin"{styles[n].scroll_margin.clone()}else{styles[n].scroll_padding.clone()};
            assert_eq!(actual,[crate::css::Length::Px(values[0]as f32),crate::css::Length::Px(9.0),crate::css::Length::Px(values[2]as f32),crate::css::Length::Px(values[3]as f32)],"pending physical computation {family}/{logical_after}");
        }
    }}
}
