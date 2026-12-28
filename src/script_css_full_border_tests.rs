//! Existing full border values and complete reset metadata.
use super::*;
const NAMES: [&str;17] = ["border-top-width","border-right-width","border-bottom-width","border-left-width","border-top-style","border-right-style","border-bottom-style","border-left-style","border-top-color","border-right-color","border-bottom-color","border-left-color","border-image-source","border-image-slice","border-image-width","border-image-outset","border-image-repeat"];
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body><div id=target style='opacity:0.5'></div><div id=parsed style='border:thick solid rgba(4,6,8,0.5)'></div></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){assert_eq!(p.console_eval(d,f,s).errors,0,"{s}\n{}",p.report());}
fn positive(d:&mut Document,f:&mut Forms,p:&mut Page){let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("parsed")).unwrap();let c=crate::css::compute(d,&HashMap::new());assert_eq!(c[n].border_width,[const { crate::css::Length::Px(5.0) }; 4]);assert_eq!(c[n].border_solid,[true;4]);assert_eq!(c[n].border_color,[Some(0x040608);4]);assert_eq!(c[n].border_alpha,[128;4]);run(d,f,p,"var t=document.getElementById('target'),s=t.style;s.width='7px';if(s.width!=='7px')throw 'positive';t.setAttribute('style','opacity:0.5');");}
#[test]
fn css_full_border_native_complete_reset_inventory(){let(mut d,mut f,mut p)=fixture();positive(&mut d,&mut f,&mut p);run(&mut d,&mut f,&mut p,&format!("s.cssText='border:thin solid red!important';var names={:?};if(s.length!==17||s.border!=='thin solid red'||s.getPropertyPriority('border')!=='important')throw 'full metadata';for(var i=0;i<names.length;i++)if(s.item(i)!==names[i]||s[i]!==names[i]||s.getPropertyPriority(names[i])!=='important')throw 'component '+i;if(s.item(17)!==''||s[17]!==undefined)throw 'index bound';",NAMES));}
#[test]
fn css_full_border_winner_order_and_mixed_priority(){assert_eq!(crate::css::inline_declaration_names("border:thin solid red",PROPERTIES,None).unwrap(),NAMES);let names=crate::css::inline_declaration_names("border:thin solid red;border-top-width:7px",PROPERTIES,None).unwrap();assert_eq!(names.last().unwrap(),"border-top-width");assert_eq!(&names[..16],&NAMES[1..]);for source in ["border:thin solid red!important;border-top-width:7px","border-top-width:7px!important;border:thin solid red!important"]{assert!(crate::css::inline_declaration_priority(source,PROPERTIES,"border",None).unwrap());}assert!(!crate::css::inline_declaration_priority("border:thin solid red;border-top-width:7px!important",PROPERTIES,"border",None).unwrap());assert!(!crate::css::inline_declaration_priority("border-width:thin!important;border-style:solid!important;border-color:red!important",PROPERTIES,"border",None).unwrap());for name in &NAMES[12..]{assert!(crate::css::inline_declaration_priority("border:thin solid red!important;border-top:7px none blue",PROPERTIES,name,None).unwrap());}assert!(crate::css::inline_declaration_priority("border:thin solid red!important;border-image-source:none",PROPERTIES,"border",None).is_err());}
#[test]
fn css_full_border_finite_values_wide_pending_and_invalid_atomicity(){let(mut d,mut f,mut p)=fixture();positive(&mut d,&mut f,&mut p);run(&mut d,&mut f,&mut p,r#"var o=new MutationObserver(function(){});o.observe(t,{attributes:true,attributeOldValue:true});for(var value of ['0','thin','solid','none','hidden','red','thick solid rgba(4,6,8,0.5)','initial','inherit','unset','revert','revert-layer','var(--Missing)','var(--Missing,thin solid red)']){s.cssText='opacity:0.5';o.takeRecords();var before=t.getAttribute('style');s.setProperty('border',value,'important');var records=o.takeRecords();if(s.border!==value||s.length!==18||s.getPropertyPriority('border')!=='important'||records.length!==1||records[0].oldValue!==before)throw 'finite '+value;if(s.removeProperty('border')!==value||s.length!==1)throw 'direct removal';}s.border='thin solid red';o.takeRecords();var before=t.getAttribute('style');for(var value of ['bogus','dashed','1% solid red','-1px solid red','thin thick solid','solid none red','red blue','rgba(4,6)','solid red extra'])s.setProperty('border',value,'important');if(t.getAttribute('style')!==before||o.takeRecords().length!==0)throw 'invalid atomicity';s.cssText='border:bogus;opacity:0.5';if(s.length!==1||s.border!=='')throw 'block invalid';"#);}
#[test]
fn css_full_border_attr_transfer_and_conversion(){let(mut d,mut f,mut p)=fixture();positive(&mut d,&mut f,&mut p);run(&mut d,&mut f,&mut p,r#"var raw='border:thin solid red !/**/important';t.setAttributeNS(null,'style',raw);var held=t.getAttributeNode('style');if(s.length!==17||s.getPropertyPriority('border')!=='important')throw 'raw';held.value='border:thick solid blue';if(held!==t.getAttributeNode('style')||s.border!=='thick solid blue'||s.length!==17)throw 'Attr';var calls=[],name={toString:function(){calls.push('name');return 'border';}},value={toString:function(){calls.push('value');return 'solid red';}},priority={toString:function(){calls.push('priority');return 'important';}};s.setProperty(name,value,priority);if(calls.join(',')!=='name,value,priority')throw 'order';var before=t.getAttribute('style'),marker={};try{s.border={toString:function(){throw marker;}};throw 'missing';}catch(e){if(e!==marker)throw e;}if(t.getAttribute('style')!==before)throw 'abrupt';var host=document.createElement('div');document.body.appendChild(host);host.innerHTML='<span style="'+raw+'"></span>';for(var copy of [host.firstElementChild,host.firstElementChild.cloneNode(true),document.importNode(host.firstElementChild,true)])if(copy.getAttribute('style')!==raw||copy.style.length!==17||copy.style.border!=='thin solid red')throw 'transfer';"#);}
#[test]
fn css_full_border_unrelated_inventory_and_authority(){let(mut d,mut f,mut p)=fixture();positive(&mut d,&mut f,&mut p);run(&mut d,&mut f,&mut p,r#"s.cssText='border:thin solid red!important;border-radius:8px;border-spacing:2px';if(s.length!==22||s.getPropertyPriority('border-radius')!==''||s.getPropertyPriority('border-spacing')!=='')throw 'independence';var before=t.getAttribute('style');s.setProperty('border-image-source','none','important');if(t.getAttribute('style')!==before||s.getPropertyValue('border-image-source')!=='')throw 'no image authority';"#);for (name,count) in [("background",8),("font",19),("text-decoration",4)]{assert_eq!(crate::css::inline_declaration_names(&format!("{name}:initial"),PROPERTIES,None).unwrap().len(),count);}}
#[test]
fn css_full_border_resource_refusal_and_recovery(){let(mut d,mut f,mut p)=fixture();positive(&mut d,&mut f,&mut p);run(&mut d,&mut f,&mut p,"s.border='thin solid red';var o=new MutationObserver(function(){});o.observe(t,{attributes:true});");let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let before=d.attr(n,"style").unwrap().to_owned();let commits=p.state.dom_commits;for copies in [false,true]{p.begin_job();if copies{p.state.copy_work=0}else{p.state.host_work=0}let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};assert!(b.set_style(n,"border","thick solid blue","").is_err());assert_eq!(b.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(b.state.dom_commits,commits);}p.begin_job();run(&mut d,&mut f,&mut p,"if(o.takeRecords().length!==0)throw 'refusal leak';s.border='thick solid blue';if(s.border!=='thick solid blue'||s.length!==18||o.takeRecords().length!==1)throw 'funded recovery';");}

#[test]
fn css_full_border_short_expansion_funds_backing_before_winners(){let(mut work,mut copies)=(1000000,2048);let mut meter=crate::css::CssBudget::new(&mut work,&mut copies);assert!(crate::css::inline_declaration_names("color:red",PROPERTIES,Some(&mut meter)).is_ok());let(mut work,mut copies)=(1000000,2048);let mut meter=crate::css::CssBudget::new(&mut work,&mut copies);assert!(crate::css::inline_declaration_names("border:0",PROPERTIES,Some(&mut meter)).is_err());let(mut work,mut copies)=(1000000,65536);let mut meter=crate::css::CssBudget::new(&mut work,&mut copies);assert_eq!(crate::css::inline_declaration_names("border:0",PROPERTIES,Some(&mut meter)).unwrap(),NAMES);}

#[test]
fn css_full_border_whole_assignment_and_clearing_are_single_updates() {
    let(mut d,mut f,mut p)=fixture();positive(&mut d,&mut f,&mut p);
    run(&mut d,&mut f,&mut p,r#"
for(var prefix of ['','border:33px solid blue;','border:var(--Old)!important;border:2px solid red;'])for(var mode of ['method','member','important','empty','invalid-priority','empty-member','remove','null']){
 var old='border-width:22px!important;border-style:solid!important;border-color:red!important;border-left:18px solid blue!important;';
 for(var side of ['top','right','bottom','left'])for(var channel of ['width','style','color'])old+='border-'+side+'-'+channel+':'+(channel==='width'?'20px':channel==='style'?'solid':'red')+'!important;';
 var raw='--Tone:MiXeD;--tone:blue;opacity:0.5;'+prefix+old+'--unrelated:raw';t.setAttribute('style',raw);
 var o=new MutationObserver(function(){});o.observe(t,{attributes:true,attributeOldValue:true});var prior=s.border,clear=['method','member','important'].indexOf(mode)<0,priority=mode==='important'?'important':'';
 if(mode==='member')s.border='6px solid #305070';else if(mode==='empty-member')s.border='';else if(mode==='remove'){if(s.removeProperty('border')!==prior)throw 'prior getter return';}else if(mode==='null')s.setProperty('border',null,'urgent');else s.setProperty('border',clear?'':'6px solid #305070',mode==='invalid-priority'?'urgent':priority);
 if(s.border!==(clear?'':'6px solid #305070')||s.getPropertyValue('border')!==s.border||s.getPropertyPriority('border')!==priority)throw 'whole border readback';
 for(var side of ['top','right','bottom','left'])for(var channel of ['width','style','color'])if(t.getAttribute('style').indexOf('border-'+side+'-'+channel+':')>=0||s.getPropertyPriority('border-'+side+'-'+channel)!==priority)throw 'stale side or priority';
 for(var channel of ['width','style','color'])if(t.getAttribute('style').indexOf('border-'+channel+':')>=0)throw 'stale channel';
 if(t.getAttribute('style').indexOf('border-left:')>=0||s.getPropertyValue('--Tone').trim()!=='MiXeD'||s.getPropertyValue('--tone').trim()!=='blue'||s.opacity!=='0.5'||t.getAttribute('style').indexOf('--unrelated:raw')<0)throw 'unrelated source';
 var records=o.takeRecords();if(records.length!==1||records[0].oldValue!==raw)throw 'single oldValue';
 var before=t.getAttribute('style');s.setProperty('border',clear?'':'6px solid #305070',priority);if(t.getAttribute('style')!==before||o.takeRecords().length)throw 'repeat no-op';o.disconnect();
}
"#);
}

#[test]
fn css_full_border_whole_supported_tokens_conversions_and_invalid_controls() {
    let(mut d,mut f,mut p)=fixture();positive(&mut d,&mut f,&mut p);
    run(&mut d,&mut f,&mut p,r#"
for(var value of ['0','thin','solid','none','hidden','red','thick solid rgba(4,6,8,0.5)','initial','inherit','unset','revert','revert-layer','var(--Missing)','var(--Missing,thin solid red)']){
 t.setAttribute('style','border-left:20px solid red!important;opacity:0.5');s.setProperty('border',value,'important');if(s.border!==value||s.getPropertyPriority('border')!=='important'||t.getAttribute('style').indexOf('border-left:')>=0)throw 'supported whole token';s.border='';if(s.border!==''||s.getPropertyPriority('border-left')!==''||s.opacity!=='0.5')throw 'clear whole token';
}
var raw='border-left:20px solid red!important;opacity:0.5';t.setAttribute('style',raw);var o=new MutationObserver(function(){});o.observe(t,{attributes:true});
for(var value of ['bogus','dashed','1% solid red','-1px solid red','thin thick solid','solid none red','red blue','rgba(4,6)','solid red extra',' ']){s.border=value;s.setProperty('border',value,'important');}s.setProperty('border','solid red','urgent');if(t.getAttribute('style')!==raw||o.takeRecords().length)throw 'invalid altered state';
var order='',marker={},caught=false;try{s.setProperty({toString:function(){order+='n';return 'border';}},{toString:function(){order+='v';return '';}},{toString:function(){order+='p';throw marker;}});}catch(e){caught=e===marker;}
if(!caught||order!=='nvp'||t.getAttribute('style')!==raw||o.takeRecords().length)throw 'abrupt conversion';
order='';s.setProperty({toString:function(){order+='n';return 'border';}},{toString:function(){order+='v';return '';}},{toString:function(){order+='p';return 'urgent';}});if(order!=='nvp'||s.getPropertyValue('border-left')!==''||o.takeRecords().length!==1)throw 'empty before priority';o.disconnect();
t.setAttribute('style',raw);t.remove();s.border='6px solid blue';if(s.border!=='6px solid blue'||s.getPropertyPriority('border-left')!=='')throw 'detached update';s.border='';document.body.appendChild(t);if(s.border!==''||s.getPropertyValue('border-left')!=='')throw 'reattached clear';
"#);
}

#[test]
fn css_full_border_whole_preserves_other_families_and_logical_order() {
    let mut d=crate::html::parse(r#"<!doctype html><html><body><div id=target style='--quoted:"a;b";/* remove */BoRdEr /**/:var(--Edge)!important;BORDER-LEFT:20px solid red!important;border-width:30px;border-image:url(never);border-image-source:none;border-image-slice:30;border-image-width:2;border-image-outset:1;border-image-repeat:round;border-radius:8px;border-spacing:2px;margin:4px;padding:6px;/* keep */unrelated:raw;border-inline-start:7px solid red;--border:kept;opacity:0.5'></div></body></html>"#);
    d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);
    assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);
    run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style,raw=t.getAttribute('style');var o=new MutationObserver(function(){});o.observe(t,{attributes:true,attributeOldValue:true});s.border='';
if(t.getAttribute('style')!=='--quoted:"a;b";border-radius:8px;border-spacing:2px;margin:4px;padding:6px;/* keep */unrelated:raw;border-inline-start:7px solid red;--border:kept;opacity:0.5'||s.borderRadius!=='8px'||s.borderSpacing!=='2px'||s.margin!=='4px'||s.padding!=='6px')throw 'unrelated parsed source';
var records=o.takeRecords();if(records.length!==1||records[0].oldValue!==raw)throw 'parsed clear record';o.disconnect();
s.border='thin solid blue';var before=t.getAttribute('style');s.setProperty('border-image-source','none','important');if(t.getAttribute('style')!==before||s.getPropertyValue('border-image-source')!=='')throw 'no image write authority';
"#);
    // Preserve logical raw declarations without claiming their full CSSOM.
    // A later logical declaration prevents an early raw-shorthand no-op.
    for logical in ["inline","inline-start","inline-end","block","block-start","block-end",
        "inline-width","inline-style","inline-color","inline-start-width","inline-start-style","inline-start-color",
        "inline-end-width","inline-end-style","inline-end-color","block-width","block-style","block-color",
        "block-start-width","block-start-style","block-start-color","block-end-width","block-end-style","block-end-color"] {
        let raw=format!("border:6px solid blue;border-{logical}:initial;--keep:value");p.begin_job();
        let changed=replace(&raw,"border","6px solid blue","",usize::MAX,&mut p.state).unwrap().unwrap();
        assert_eq!(changed,format!("border-{logical}:initial;--keep:value;border:6px solid blue;"));
        p.begin_job();assert_eq!(replace(&changed,"border","6px solid blue","",usize::MAX,&mut p.state).unwrap(),None);
        p.begin_job();assert_eq!(replace(&changed,"border","","",usize::MAX,&mut p.state).unwrap(),Some(format!("border-{logical}:initial;--keep:value;")));
    }
}

#[test]
fn css_full_border_whole_exact_budgets_output_limit_and_atomic_recovery() {
    let(mut d,mut f,mut p)=fixture();positive(&mut d,&mut f,&mut p);
    let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();const FUNDS:usize=usize::MAX/4;
    for value in ["6px solid blue",""] {
        let raw="border:33px solid red;border-left:20px solid blue!important;border-top-width:40px!important;opacity:0.5;--Tone:red";
        let reset=format!("t.setAttribute('style','{raw}');");
        for copies in [false,true] {
            run(&mut d,&mut f,&mut p,&reset);p.begin_job();p.state.host_work=FUNDS;p.state.copy_work=FUNDS;
            let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};b.set_style(n,"border",value,"").unwrap();
            let needed=FUNDS-if copies{b.state.copy_work}else{b.state.host_work};assert!(needed>1);drop(b);
            for budget in [0,needed-1,needed] {
                run(&mut d,&mut f,&mut p,&reset);p.begin_job();p.state.host_work=FUNDS;p.state.copy_work=FUNDS;
                if copies{p.state.copy_work=budget;}else{p.state.host_work=budget;}
                let commits=p.state.dom_commits;let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};let result=b.set_style(n,"border",value,"");
                if budget<needed{assert!(result.is_err(),"value={value} copies={copies} budget={budget}");assert_eq!(b.doc.attr(n,"style"),Some(raw));assert_eq!(b.state.dom_commits,commits);}
                else{assert!(result.is_ok());assert_ne!(b.doc.attr(n,"style"),Some(raw));assert_eq!(b.state.dom_commits,commits.and_then(|v|v.checked_add(1)));}
            }
        }
        run(&mut d,&mut f,&mut p,&reset);p.begin_job();let output=replace(raw,"border",value,"",usize::MAX,&mut p.state).unwrap().unwrap();
        p.begin_job();assert!(replace(raw,"border",value,"",output.len()-1,&mut p.state).is_err());assert_eq!(d.attr(n,"style"),Some(raw));
        p.begin_job();assert_eq!(replace(raw,"border",value,"",output.len(),&mut p.state).unwrap(),Some(output));
    }
    p.begin_job();p.state.copy_work=0;assert_eq!(replace("opacity:0.5;--border:kept","border","","",0,&mut p.state).unwrap(),None);
    run(&mut d,&mut f,&mut p,"s.border='6px solid blue';s.border='';if(s.border!==''||s.opacity!=='0.5')throw 'funded recovery';");
}
