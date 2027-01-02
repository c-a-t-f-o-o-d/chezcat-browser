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
for(var name of names){for(var value of ['nonsense','10 px','1/**/0px','calc(','var(--missing;','1px 2px 3px 4px 5px']){s.setProperty(name,value,'');s[name]=value;}if(s.getPropertyValue(name)!=='10px'||s.getPropertyPriority(name)!=='important')throw 'invalid inset mutated';}for(var name of ['top','right','bottom','left'])s.setProperty(name,'1px 2px','important');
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
p.begin_job();let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};for value in ["bad;value","url(unavailable)","\u{b}"]{assert!(b.set_style(n,"left",value,"").is_ok(),"{value}");}assert_eq!(b.doc.attr(n,"style"),Some(before.as_str()));drop(b);
run(&mut d,&mut f,&mut p,"var s=document.getElementById('target').style;s.left='-30px';s.left='nonsense';if(s.left!=='-30px')throw 'fresh invalid recovery';s.setProperty('inset','20px 3%','important');if(s.inset!=='20px 3%'||s.getPropertyPriority('inset')!=='important')throw 'valid write recovery';");}


#[test]
fn css_inset_mutation_whole_assignment_and_clearing_single_updates() {
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;");
    run(&mut d,&mut f,&mut p,r#"
for(var prefix of ['', 'inset:33px;', 'inset:var(--Old)!important;inset:2px;'])for(var mode of ['method','member','important','empty','invalid-priority','empty-member','remove','null']){
 var old='top:54px!important;right:48px!important;bottom:44px!important;left:40px!important;';
 var raw='--Tone:MiXeD;--tone:blue;opacity:0.5;'+prefix+old+'--unrelated:raw';t.setAttribute('style',raw);
 var o=new MutationObserver(function(){});o.observe(t,{attributes:true,attributeOldValue:true});var prior=s.inset,clear=['method','member','important'].indexOf(mode)<0,priority=mode==='important'?'important':'';
 if(mode==='member')s.inset='24px';else if(mode==='empty-member')s.inset='';else if(mode==='remove'){if(s.removeProperty('inset')!==prior)throw 'prior getter return';}else if(mode==='null')s.setProperty('inset',null,'urgent');else s.setProperty('inset',clear?'':'24px',mode==='invalid-priority'?'urgent':priority);
 if(s.inset!==(clear?'':'24px')||s.getPropertyValue('inset')!==s.inset||s.getPropertyPriority('inset')!==priority)throw 'whole inset readback';
 for(var side of ['top','right','bottom','left'])if(t.getAttribute('style').indexOf(side+':')>=0||s.getPropertyPriority(side)!==priority)throw 'stale side or priority';
 if(s.getPropertyValue('--Tone').trim()!=='MiXeD'||s.getPropertyValue('--tone').trim()!=='blue'||s.opacity!=='0.5'||t.getAttribute('style').indexOf('--unrelated:raw')<0)throw 'unrelated source';
 var records=o.takeRecords();if(records.length!==1||records[0].oldValue!==raw)throw 'single oldValue';
 var before=t.getAttribute('style');s.setProperty('inset',clear?'':'24px',priority);if(t.getAttribute('style')!==before||o.takeRecords().length)throw 'repeat no-op';o.disconnect();
}
"#);
}

#[test]
fn css_inset_mutation_whole_supported_tokens_conversion_and_detached() {
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;");
    run(&mut d,&mut f,&mut p,r#"
for(var value of ['0','24px','1px 2px 3px 4px','auto -3px 4em','-50%','1rem auto','calc(-8px / 2)','initial','inherit','unset','revert','revert-layer','var(--Missing)','var(--Missing,8px)']){
 t.setAttribute('style','top:54px!important;opacity:0.5');s.setProperty('inset',value,'important');if(s.inset!==value||s.getPropertyPriority('inset')!=='important'||t.getAttribute('style').indexOf('top:')>=0)throw 'supported whole token';s.inset='';if(s.inset!==''||s.getPropertyPriority('top')!==''||s.opacity!=='0.5')throw 'clear whole token';
}
var raw='top:54px!important;opacity:0.5';t.setAttribute('style',raw);var o=new MutationObserver(function(){});o.observe(t,{attributes:true});
for(var value of ['bogus','1 px','1_px','calc()','unknown(8px)','8px / / 8px','1px 2px 3px 4px 5px',' ']){s.inset=value;s.setProperty('inset',value,'important');}s.setProperty('inset','8px','urgent');if(t.getAttribute('style')!==raw||o.takeRecords().length)throw 'invalid altered state';
var order='',marker={},caught=false;try{s.setProperty({toString:function(){order+='n';return 'inset';}},{toString:function(){order+='v';return '';}},{toString:function(){order+='p';throw marker;}});}catch(e){caught=e===marker;}
if(!caught||order!=='nvp'||t.getAttribute('style')!==raw||o.takeRecords().length)throw 'abrupt conversion';
order='';s.setProperty({toString:function(){order+='n';return 'inset';}},{toString:function(){order+='v';return '';}},{toString:function(){order+='p';return 'urgent';}});if(order!=='nvp'||s.getPropertyValue('top')!==''||o.takeRecords().length!==1)throw 'empty before priority';o.disconnect();
t.setAttribute('style',raw);t.remove();s.inset='24px';if(s.inset!=='24px'||s.getPropertyPriority('top')!=='')throw 'detached update';s.inset='';document.body.appendChild(t);if(s.inset!==''||s.getPropertyValue('top')!=='')throw 'reattached clear';
"#);
}

#[test]
fn css_inset_mutation_whole_preserves_raw_families_and_logical_order() {
    let mut d=crate::html::parse(r#"<!doctype html><html><body><div id=target style='--quoted:"a;b";/* remove */InSeT /**/:var(--Offset)!important;TOP:54px!important;bottom:44px;border:3px solid blue;border-width:4px;border-image-source:none;border-spacing:2px;margin:4px;padding:6px;/* keep */unrelated:raw;inset-inline-start:7px;--inset:kept;opacity:0.5'></div></body></html>"#);
    d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);
    run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style,raw=t.getAttribute('style');var o=new MutationObserver(function(){});o.observe(t,{attributes:true,attributeOldValue:true});s.inset='';
if(t.getAttribute('style')!=='--quoted:"a;b";border:3px solid blue;border-width:4px;border-image-source:none;border-spacing:2px;margin:4px;padding:6px;/* keep */unrelated:raw;inset-inline-start:7px;--inset:kept;opacity:0.5'||s.border!=='4px solid blue'||s.borderWidth!=='4px'||s.borderSpacing!=='2px'||s.margin!=='4px'||s.padding!=='6px')throw 'unrelated parsed source';
var records=o.takeRecords();if(records.length!==1||records[0].oldValue!==raw)throw 'parsed clear record';o.disconnect();
"#);
    // Preserve logical declarations and their ordering without extending CSSOM authority.
    for logical in ["inline","inline-start","inline-end","block","block-start","block-end"] {
        let raw=format!("inset:24px;inset-{logical}:initial;--keep:value");p.begin_job();
        let changed=replace(&raw,"inset","24px","",usize::MAX,&mut p.state).unwrap().unwrap();
        assert_eq!(changed,format!("inset-{logical}:initial;--keep:value;inset:24px;"));
        p.begin_job();assert_eq!(replace(&changed,"inset","24px","",usize::MAX,&mut p.state).unwrap(),None);
        p.begin_job();assert_eq!(replace(&changed,"inset","","",usize::MAX,&mut p.state).unwrap(),Some(format!("inset-{logical}:initial;--keep:value;")));
    }
}

#[test]
fn css_inset_mutation_whole_exact_budgets_output_limit_and_recovery() {
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;");
    let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();const FUNDS:usize=usize::MAX/4;
    for value in ["24px",""] {
        let raw="inset:33px;top:54px!important;bottom:44px!important;opacity:0.5;--Tone:red";
        let reset=format!("t.setAttribute('style','{raw}');");
        for copies in [false,true] {
            run(&mut d,&mut f,&mut p,&reset);p.begin_job();p.state.host_work=FUNDS;p.state.copy_work=FUNDS;
            let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};b.set_style(n,"inset",value,"").unwrap();
            let needed=FUNDS-if copies{b.state.copy_work}else{b.state.host_work};assert!(needed>1);drop(b);
            for budget in [0,needed-1,needed] {
                run(&mut d,&mut f,&mut p,&reset);p.begin_job();p.state.host_work=FUNDS;p.state.copy_work=FUNDS;
                if copies{p.state.copy_work=budget;}else{p.state.host_work=budget;}
                let commits=p.state.dom_commits;let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};let result=b.set_style(n,"inset",value,"");
                if budget<needed{assert!(result.is_err(),"value={value} copies={copies} budget={budget}");assert_eq!(b.doc.attr(n,"style"),Some(raw));assert_eq!(b.state.dom_commits,commits);}
                else{assert!(result.is_ok());assert_ne!(b.doc.attr(n,"style"),Some(raw));assert_eq!(b.state.dom_commits,commits.and_then(|v|v.checked_add(1)));}
            }
        }
        run(&mut d,&mut f,&mut p,&reset);p.begin_job();let output=replace(raw,"inset",value,"",usize::MAX,&mut p.state).unwrap().unwrap();
        p.begin_job();assert!(replace(raw,"inset",value,"",output.len()-1,&mut p.state).is_err());assert_eq!(d.attr(n,"style"),Some(raw));
        p.begin_job();assert_eq!(replace(raw,"inset",value,"",output.len(),&mut p.state).unwrap(),Some(output));
    }
    p.begin_job();p.state.copy_work=0;assert_eq!(replace("opacity:0.5;--inset:kept","inset","","",0,&mut p.state).unwrap(),None);
    run(&mut d,&mut f,&mut p,"s.inset='24px';s.inset='';if(s.inset!==''||s.opacity!=='0.5')throw 'funded recovery';");
}


#[test]
fn css_inset_mutation_physical_readback_components_priority_and_pending() {
    let(mut d,mut f,mut p)=fixture();
    run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style;
for(var row of [['1px','1px','1px','1px','1px'],['1px 2px','1px','2px','1px','2px'],['1px 2px 3px','1px','2px','3px','2px'],['1px 2px 3px auto','1px','2px','3px','auto'],['inherit','inherit','inherit','inherit','inherit'],['calc(1px + 2px) 5%','calc(1px + 2px)','5%','calc(1px + 2px)','5%']]) {
 t.setAttribute('style','inset:'+row[0]+' !important');var before=t.getAttribute('style'),o=new MutationObserver(function(){});o.observe(t,{attributes:true});
 var names=['top','right','bottom','left'];for(var i=0;i<4;i++)if(s[names[i]]!==row[i+1]||s.getPropertyValue(names[i])!==row[i+1]||s.getPropertyPriority(names[i])!=='important')throw 'physical component';
 if(t.getAttribute('style')!==before||o.takeRecords().length)throw 'getter mutation';o.disconnect();
}
for(var row of [['top:9px;inset:1px 2px','1px'],['inset:1px 2px;top:9px','9px'],['top:9px!important;inset:1px','9px'],['inset:1px!important;top:9px','1px'],['top:9px!important;inset:1px!important','1px'],['inset:1px!important;top:9px!important','9px'],['top:9px;inset:bad','9px'],['inset:1px;top:bad','1px'],['INSET:/* var(--Ignored) */ 3px/**/4px !/**/important','3px']]) {t.setAttribute('style',row[0]);if(s.top!==row[1])throw 'physical cascade';}
for(var value of ['var(--Offset)','var(--Offset, 1px 2px)','calc(var(--Offset) + 1px)']) {t.setAttribute('style','top:9px;inset:'+value+'!important');if(s.inset!==value||s.top!==''||s.right!==''||s.bottom!==''||s.left!==''||s.getPropertyPriority('top')!=='important')throw 'pending substitution';}
"#);
}

#[test]
fn css_inset_mutation_physical_readback_keeps_raw_setter_selection() {
    let(mut d,mut f,mut p)=fixture();
    run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style;t.setAttribute('style','inset:1px 2px;opacity:0.5');s.left='8px';if(s.inset!=='1px 2px 1px 8px'||s.left!=='8px'||s.right!=='2px'||s.opacity!=='0.5'||t.getAttribute('style').indexOf('inset:1px 2px')<0)throw 'raw setter selection';s.top='3px';if(s.inset!=='3px 2px 1px 8px'||s.top!=='3px'||s.bottom!=='1px')throw 'other raw setter';
"#);
}

#[test]
fn css_inset_mutation_physical_readback_exact_budgets_and_recovery() {
    let(d,_f,mut p)=fixture();let source="inset:/* var(--Ignored) */calc(1px + 2px) 4px !important;top:9px";
    p.begin_job();let work=p.state.host_work;let copies=p.state.copy_work;
    assert_eq!(super::winner(source,"left",&mut p.state).unwrap().unwrap().1,"4px");
    let used_work=work-p.state.host_work;let used_copies=copies-p.state.copy_work;
    assert!(used_work>0 && used_copies>0);
    let before=d.nodes.len();let commits=p.state.dom_commits;
    for copy_budget in [false,true] {for deficit in [1,0] {
        p.begin_job();p.state.host_work=used_work;p.state.copy_work=used_copies;
        if copy_budget {p.state.copy_work-=deficit;} else {p.state.host_work-=deficit;}
        let result=super::winner(source,"left",&mut p.state);
        assert_eq!(result.is_ok(),deficit==0);if deficit==0 {assert_eq!(result.unwrap().unwrap().1,"4px");}
        assert_eq!(p.state.dom_commits,commits);assert_eq!(d.nodes.len(),before);
    }}
    p.begin_job();assert_eq!(super::winner("inset:1px 2px 3px 4px","left",&mut p.state).unwrap().unwrap().1,"4px");
}
