//! Native radius members and metadata reuse the renderer's existing grammar.
use super::*;
fn node(d:&Document,id:&str)->usize{(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(id)).unwrap()}
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body><div id=target style='opacity:0.5'></div><div id=parsed style='border-radius:8px;border-top-left-radius:4px'></div><div id=spacing style='border:thin solid red!important;border-spacing:3px'></div></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
fn positive(d:&mut Document,f:&mut Forms,p:&mut Page){let c=crate::css::compute(d,&HashMap::new());assert_eq!(c[node(d,"parsed")].border_radius,[Some(crate::css::Length::Px(4.0)),Some(crate::css::Length::Px(8.0)),Some(crate::css::Length::Px(8.0)),Some(crate::css::Length::Px(8.0))]);assert_eq!(c[node(d,"spacing")].border_spacing,[const { crate::css::Length::Px(3.0) }; 2]);run(d,f,p,"var t=document.getElementById('target'),s=t.style;s.setProperty('width','7px','important');if(s.width!=='7px'||s.getPropertyPriority('width')!=='important')throw 'native positive';t.setAttribute('style','opacity:0.5');");}
#[test]fn css_radius_native_original_member(){let(mut d,mut f,mut p)=fixture();positive(&mut d,&mut f,&mut p);let out=p.console_eval(&mut d,&mut f,"s.setProperty('border-radius','8px','important');if(s.borderRadius!=='8px'||s.getPropertyPriority('border-radius')!=='important')throw 'native radius declaration missing';");assert_eq!(out.errors,0,"native radius declaration missing: {}",p.report());}
#[test]fn css_radius_native_original_metadata(){let(mut d,mut f,mut p)=fixture();positive(&mut d,&mut f,&mut p);let names=crate::css::inline_declaration_names("border-radius:8px!important",PROPERTIES,None).expect("metadata read");assert_eq!(names,["border-top-left-radius","border-top-right-radius","border-bottom-right-radius","border-bottom-left-radius"],"four-corner indexed metadata missing");}
#[test]fn css_radius_native_original_unrelated_border_reset(){let(mut d,mut f,mut p)=fixture();positive(&mut d,&mut f,&mut p);let out=p.console_eval(&mut d,&mut f,"if(document.getElementById('spacing').style.getPropertyPriority('border-spacing')!=='')throw 'unrelated border reset';");assert_eq!(out.errors,0,"unrelated border reset contaminates spacing priority: {}",p.report());}

#[test]
fn css_radius_native_finite_corner_matrix_and_unavailable_state(){let corners=["top-left","top-right","bottom-right","bottom-left"];for (i,corner) in corners.iter().enumerate(){let(mut d,mut f,mut p)=fixture();positive(&mut d,&mut f,&mut p);let name=format!("border-{corner}-radius");run(&mut d,&mut f,&mut p,&format!("s.cssText='border-radius:8px';s.setProperty('{name}','4px 4px','important');if(s.getPropertyValue('{name}')!=='4px 4px'||s.getPropertyPriority('{name}')!=='important'||s.length!==4)throw 'corner declaration';"));let c=crate::css::compute(&d,&HashMap::new());let n=node(&d,"target");for j in 0..4{assert_eq!(c[n].border_radius[j],Some(crate::css::Length::Px(if i==j{4.0}else{8.0})));}run(&mut d,&mut f,&mut p,&format!("s.setProperty('{name}','4px 2px','important');if(s.getPropertyValue('{name}')!=='4px 2px')throw 'elliptical declaration';"));let c=crate::css::compute(&d,&HashMap::new());assert_eq!(c[n].border_radius[i],None);assert_eq!(c[n].circular_radius(),None);}let(mut d,mut f,mut p)=fixture();positive(&mut d,&mut f,&mut p);for value in ["50%","1vw","calc(50% + 8px)","calc(0% + 8px)","calc(50% - 50% + 8px)","8px / 4px"]{run(&mut d,&mut f,&mut p,&format!("s.cssText='border-radius:8px';s.borderRadius={value:?};if(s.borderRadius!=={value:?}||s.length!==4)throw 'retained unavailable winner';"));let c=crate::css::compute(&d,&HashMap::new());assert_eq!(c[node(&d,"target")].border_radius,[const { None }; 4],"{value}");}run(&mut d,&mut f,&mut p,"s.cssText='border-radius:1px 2px 3px 4px / 1px 2px 3px 4px!important';if(s.length!==4||s.item(0)!=='border-top-left-radius'||s.item(3)!=='border-bottom-left-radius'||s.getPropertyPriority('border-radius')!=='important')throw 'four-corner inventory';");let c=crate::css::compute(&d,&HashMap::new());assert_eq!(c[node(&d,"target")].border_radius,[1.0,2.0,3.0,4.0].map(|v|Some(crate::css::Length::Px(v))));}

#[test]
fn css_radius_native_shorthand_corner_priority_and_border_independence(){let(mut d,mut f,mut p)=fixture();positive(&mut d,&mut f,&mut p);run(&mut d,&mut f,&mut p,r#"for(var corner of ['top-left','top-right','bottom-right','bottom-left']){var name='border-'+corner+'-radius';s.cssText='border-radius:8px!important;'+name+':4px';if(s.getPropertyPriority(name)!=='important'||s.getPropertyPriority('border-radius')!=='important')throw 'important shorthand';s.cssText='border-radius:8px;'+name+':4px!important';if(s.getPropertyPriority(name)!=='important'||s.getPropertyPriority('border-radius')!=='')throw 'mixed flags';}s.cssText='border-top-left-radius:1px!important;border-top-right-radius:2px!important;border-bottom-right-radius:3px!important;border-bottom-left-radius:4px!important';if(s.getPropertyPriority('border-radius')!=='important')throw 'all corners important';var q=document.getElementById('spacing').style;if(q.getPropertyPriority('border-spacing')!==''||q.getPropertyPriority('border-radius')!==''||q.getPropertyPriority('border-top-width')!=='important')throw 'full border independence';"#);assert!(crate::css::inline_declaration_names("border:thin solid red;border-radius:8px",PROPERTIES,None).is_ok_and(|names|names.len()==21));}

#[test]
fn css_radius_native_wide_pending_and_direct_removal(){let(mut d,mut f,mut p)=fixture();positive(&mut d,&mut f,&mut p);run(&mut d,&mut f,&mut p,r#"for(var name of ['border-radius','border-top-left-radius','border-top-right-radius','border-bottom-right-radius','border-bottom-left-radius']){for(var value of ['initial','inherit','unset','revert','revert-layer','var(--Missing)','var(--Missing,8px)']){s.cssText=name+':'+value+'!important';if(s.getPropertyValue(name)!==value||s.getPropertyPriority(name)!=='important'||s.length!==(name==='border-radius'?4:1))throw 'wide/pending';}if(s.removeProperty(name)!=='var(--Missing,8px)'||s.length!==0)throw 'direct removal';}s.borderTopLeftRadius='1px';s.borderTopRightRadius='2px';s.borderBottomRightRadius='3px';s.borderBottomLeftRadius='4px';if(s.borderTopLeftRadius!=='1px'||s.borderTopRightRadius!=='2px'||s.borderBottomRightRadius!=='3px'||s.borderBottomLeftRadius!=='4px'||s.length!==4)throw 'camel corner members';"#);}

#[test]
fn css_radius_native_attr_observer_transfer_and_conversion(){let(mut d,mut f,mut p)=fixture();positive(&mut d,&mut f,&mut p);run(&mut d,&mut f,&mut p,r#"var raw='border-radius:8px / 4px !/**/important';t.setAttributeNS(null,'style',raw);var held=t.getAttributeNode('style'),o=new MutationObserver(function(){});o.observe(t,{attributes:true,attributeOldValue:true});if(s.borderRadius!=='8px / 4px'||s.length!==4||s.getPropertyPriority('border-radius')!=='important')throw 'raw';held.value='border-bottom-left-radius:3px 2px';var records=o.takeRecords();if(held!==t.getAttributeNode('style')||records.length!==1||records[0].oldValue!==raw||s.borderBottomLeftRadius!=='3px 2px'||s.length!==1)throw 'held Attr';var events=[],name={toString:function(){events.push('name');return 'border-radius';}},value={toString:function(){events.push('value');return '8px';}},priority={toString:function(){events.push('priority');return 'important';}};s.setProperty(name,value,priority);if(events.join(',')!=='name,value,priority'||s.borderRadius!=='8px')throw 'conversion';var before=t.getAttribute('style'),marker={},abrupt={toString:function(){throw marker;}};try{s.borderRadius=abrupt;throw 'missing abrupt';}catch(e){if(e!==marker)throw e;}var failed=false;try{s.borderTopLeftRadius=Symbol('value');}catch(e){failed=e instanceof TypeError;}if(!failed||t.getAttribute('style')!==before)throw 'conversion atomicity';var host=document.createElement('div');document.body.appendChild(host);host.innerHTML='<span style="'+raw+'"></span>';for(var copy of [host.firstElementChild,host.firstElementChild.cloneNode(true),document.importNode(host.firstElementChild,true)])if(copy.getAttribute('style')!==raw||copy.style.borderRadius!=='8px / 4px'||copy.style.length!==4||copy.style.getPropertyPriority('border-radius')!=='important')throw 'transfer';"#);}

#[test]
fn css_radius_native_invalid_fatal_resource_atomicity(){let(mut d,mut f,mut p)=fixture();positive(&mut d,&mut f,&mut p);run(&mut d,&mut f,&mut p,r#"s.cssText='border-radius:8px!important';var o=new MutationObserver(function(){});o.observe(t,{attributes:true});var before=t.getAttribute('style');for(var value of ['bogus','-1px','1_px','1.px','calc()','unknown(8px)','8px / / 8px','1px 2px 3px 4px 5px'])s.borderRadius=value;for(var value of ['bogus','-1px','8px / 4px','1px 2px 3px'])s.borderTopLeftRadius=value;if(t.getAttribute('style')!==before||o.takeRecords().length!==0)throw 'invalid atomicity';"#);let n=node(&d,"target");let before=d.attr(n,"style").unwrap().to_owned();let commits=p.state.dom_commits;for name in ["border-radius","border-top-left-radius"]{for value in ["url(never)","'8px'","8p\\!","\0"]{let source=format!("s.setProperty({name:?},{value:?},'');");assert_eq!(p.console_eval(&mut d,&mut f,&source).errors,0,"{source}");assert!(!p.runtime.invocation_failed_fatally());assert_eq!(d.attr(n,"style"),Some(before.as_str()));assert_eq!(p.state.dom_commits,commits);}for copies in [false,true]{p.begin_job();if copies{p.state.copy_work=0}else{p.state.host_work=0}let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};assert!(b.set_style(n,name,"4px/**/","").is_err());assert_eq!(b.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(b.state.dom_commits,commits);}}p.begin_job();run(&mut d,&mut f,&mut p,"if(o.takeRecords().length!==0)throw 'refusal observer leak';s.borderRadius='4px';if(s.borderRadius!=='4px'||s.length!==4||o.takeRecords().length!==1)throw 'funded recovery';");}


#[test]
fn css_radius_native_supported_calculations_keep_text_and_nonnegative_used_range() {
    let(mut d,mut f,mut p)=fixture();positive(&mut d,&mut f,&mut p);
    for(value,used)in[("calc(8px / 2)",4.0),("calc(4px - 8px)",0.0)] {
        run(&mut d,&mut f,&mut p,&format!("s.cssText='border-radius:12px';s.borderRadius={value:?};if(s.borderRadius!=={value:?}||s.length!==4)throw 'calculated radius declaration';"));
        let c=crate::css::compute(&d,&HashMap::new());
        assert_eq!(c[node(&d,"target")].border_radius,std::array::from_fn(|_| Some(crate::css::Length::Px(used))),"{value}");
    }
}

#[test]
fn css_radius_native_equivalent_axes_keep_specified_text_and_recompute_font_changes() {
    let(mut d,mut f,mut p)=fixture();positive(&mut d,&mut f,&mut p);
    run(&mut d,&mut f,&mut p,"s.cssText='font-size:16px;border-radius:1em / 16px!important';if(s.borderRadius!=='1em / 16px'||s.getPropertyPriority('border-radius')!=='important'||s.length!==5)throw 'equivalent axis metadata';");
    let target=node(&d,"target");
    assert_eq!(crate::css::compute(&d,&HashMap::new())[target].border_radius,[const { Some(crate::css::Length::Px(16.0)) }; 4]);
    run(&mut d,&mut f,&mut p,"s.fontSize='24px';if(s.borderRadius!=='1em / 16px')throw 'specified axis text';");
    assert_eq!(crate::css::compute(&d,&HashMap::new())[target].border_radius,[const { None }; 4]);
    run(&mut d,&mut f,&mut p,"s.fontSize='16px';");
    assert_eq!(crate::css::compute(&d,&HashMap::new())[target].border_radius,[const { Some(crate::css::Length::Px(16.0)) }; 4]);
}


#[test]
fn css_radius_native_whole_assignment_and_clearing_single_updates() {
    let(mut d,mut f,mut p)=fixture();positive(&mut d,&mut f,&mut p);
    run(&mut d,&mut f,&mut p,r#"
for(var prefix of ['', 'border-radius:33px;', 'border-radius:var(--Old)!important;border-radius:2px;'])for(var mode of ['method','member','important','empty','invalid-priority','empty-member','remove','null']){
 var old='border-top-left-radius:54px!important;border-top-right-radius:48px!important;border-bottom-right-radius:44px!important;border-bottom-left-radius:40px!important;';
 var raw='--Tone:MiXeD;--tone:blue;opacity:0.5;'+prefix+old+'--unrelated:raw';t.setAttribute('style',raw);
 var o=new MutationObserver(function(){});o.observe(t,{attributes:true,attributeOldValue:true});var prior=s.borderRadius,clear=['method','member','important'].indexOf(mode)<0,priority=mode==='important'?'important':'';
 if(mode==='member')s.borderRadius='24px';else if(mode==='empty-member')s.borderRadius='';else if(mode==='remove'){if(s.removeProperty('border-radius')!==prior)throw 'prior getter return';}else if(mode==='null')s.setProperty('border-radius',null,'urgent');else s.setProperty('border-radius',clear?'':'24px',mode==='invalid-priority'?'urgent':priority);
 if(s.borderRadius!==(clear?'':'24px')||s.getPropertyValue('border-radius')!==s.borderRadius||s.getPropertyPriority('border-radius')!==priority)throw 'whole radius readback';
 for(var corner of ['top-left','top-right','bottom-right','bottom-left'])if(t.getAttribute('style').indexOf('border-'+corner+'-radius:')>=0||s.getPropertyPriority('border-'+corner+'-radius')!==priority)throw 'stale corner or priority';
 if(s.getPropertyValue('--Tone').trim()!=='MiXeD'||s.getPropertyValue('--tone').trim()!=='blue'||s.opacity!=='0.5'||t.getAttribute('style').indexOf('--unrelated:raw')<0)throw 'unrelated source';
 var records=o.takeRecords();if(records.length!==1||records[0].oldValue!==raw)throw 'single oldValue';
 var before=t.getAttribute('style');s.setProperty('border-radius',clear?'':'24px',priority);if(t.getAttribute('style')!==before||o.takeRecords().length)throw 'repeat no-op';o.disconnect();
}
"#);
}

#[test]
fn css_radius_native_whole_supported_tokens_conversion_and_detached() {
    let(mut d,mut f,mut p)=fixture();positive(&mut d,&mut f,&mut p);
    run(&mut d,&mut f,&mut p,r#"
for(var value of ['0','24px','1px 2px 3px 4px','8px / 4px','50%','1em / 16px','calc(8px / 2)','initial','inherit','unset','revert','revert-layer','var(--Missing)','var(--Missing,8px)']){
 t.setAttribute('style','border-top-left-radius:54px!important;opacity:0.5');s.setProperty('border-radius',value,'important');if(s.borderRadius!==value||s.getPropertyPriority('border-radius')!=='important'||t.getAttribute('style').indexOf('border-top-left-radius:')>=0)throw 'supported whole token';s.borderRadius='';if(s.borderRadius!==''||s.getPropertyPriority('border-top-left-radius')!==''||s.opacity!=='0.5')throw 'clear whole token';
}
var raw='border-top-left-radius:54px!important;opacity:0.5';t.setAttribute('style',raw);var o=new MutationObserver(function(){});o.observe(t,{attributes:true});
for(var value of ['bogus','-1px','1_px','calc()','unknown(8px)','8px / / 8px','1px 2px 3px 4px 5px',' ']){s.borderRadius=value;s.setProperty('border-radius',value,'important');}s.setProperty('border-radius','8px','urgent');if(t.getAttribute('style')!==raw||o.takeRecords().length)throw 'invalid altered state';
var order='',marker={},caught=false;try{s.setProperty({toString:function(){order+='n';return 'border-radius';}},{toString:function(){order+='v';return '';}},{toString:function(){order+='p';throw marker;}});}catch(e){caught=e===marker;}
if(!caught||order!=='nvp'||t.getAttribute('style')!==raw||o.takeRecords().length)throw 'abrupt conversion';
order='';s.setProperty({toString:function(){order+='n';return 'border-radius';}},{toString:function(){order+='v';return '';}},{toString:function(){order+='p';return 'urgent';}});if(order!=='nvp'||s.getPropertyValue('border-top-left-radius')!==''||o.takeRecords().length!==1)throw 'empty before priority';o.disconnect();
t.setAttribute('style',raw);t.remove();s.borderRadius='24px';if(s.borderRadius!=='24px'||s.getPropertyPriority('border-top-left-radius')!=='')throw 'detached update';s.borderRadius='';document.body.appendChild(t);if(s.borderRadius!==''||s.getPropertyValue('border-top-left-radius')!=='')throw 'reattached clear';
"#);
}

#[test]
fn css_radius_native_whole_preserves_raw_families_and_logical_order() {
    let mut d=crate::html::parse(r#"<!doctype html><html><body><div id=target style='--quoted:"a;b";/* remove */BoRdEr-RaDiUs /**/:var(--Corner)!important;BORDER-TOP-LEFT-RADIUS:54px!important;border-bottom-right-radius:44px;border:3px solid blue;border-width:4px;border-image-source:none;border-spacing:2px;margin:4px;padding:6px;/* keep */unrelated:raw;border-start-start-radius:7px;--border-radius:kept;opacity:0.5'></div></body></html>"#);
    d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);
    run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style,raw=t.getAttribute('style');var o=new MutationObserver(function(){});o.observe(t,{attributes:true,attributeOldValue:true});s.borderRadius='';
if(t.getAttribute('style')!=='--quoted:"a;b";border:3px solid blue;border-width:4px;border-image-source:none;border-spacing:2px;margin:4px;padding:6px;/* keep */unrelated:raw;border-start-start-radius:7px;--border-radius:kept;opacity:0.5'||s.border!=='4px solid blue'||s.borderWidth!=='4px'||s.borderSpacing!=='2px'||s.margin!=='4px'||s.padding!=='6px')throw 'unrelated parsed source';
var records=o.takeRecords();if(records.length!==1||records[0].oldValue!==raw)throw 'parsed clear record';o.disconnect();
"#);
    // Preserve logical declarations and their ordering without extending CSSOM authority.
    for logical in ["start-start","start-end","end-start","end-end"] {
        let raw=format!("border-radius:24px;border-{logical}-radius:initial;--keep:value");p.begin_job();
        let changed=replace(&raw,"border-radius","24px","",usize::MAX,&mut p.state).unwrap().unwrap();
        assert_eq!(changed,format!("border-{logical}-radius:initial;--keep:value;border-radius:24px;"));
        p.begin_job();assert_eq!(replace(&changed,"border-radius","24px","",usize::MAX,&mut p.state).unwrap(),None);
        p.begin_job();assert_eq!(replace(&changed,"border-radius","","",usize::MAX,&mut p.state).unwrap(),Some(format!("border-{logical}-radius:initial;--keep:value;")));
    }
}

#[test]
fn css_radius_native_whole_exact_budgets_output_limit_and_recovery() {
    let(mut d,mut f,mut p)=fixture();positive(&mut d,&mut f,&mut p);
    let n=node(&d,"target");const FUNDS:usize=usize::MAX/4;
    for value in ["24px",""] {
        let raw="border-radius:33px;border-top-left-radius:54px!important;border-bottom-right-radius:44px!important;opacity:0.5;--Tone:red";
        let reset=format!("t.setAttribute('style','{raw}');");
        for copies in [false,true] {
            run(&mut d,&mut f,&mut p,&reset);p.begin_job();p.state.host_work=FUNDS;p.state.copy_work=FUNDS;
            let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};b.set_style(n,"border-radius",value,"").unwrap();
            let needed=FUNDS-if copies{b.state.copy_work}else{b.state.host_work};assert!(needed>1);drop(b);
            for budget in [0,needed-1,needed] {
                run(&mut d,&mut f,&mut p,&reset);p.begin_job();p.state.host_work=FUNDS;p.state.copy_work=FUNDS;
                if copies{p.state.copy_work=budget;}else{p.state.host_work=budget;}
                let commits=p.state.dom_commits;let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};let result=b.set_style(n,"border-radius",value,"");
                if budget<needed{assert!(result.is_err(),"value={value} copies={copies} budget={budget}");assert_eq!(b.doc.attr(n,"style"),Some(raw));assert_eq!(b.state.dom_commits,commits);}
                else{assert!(result.is_ok());assert_ne!(b.doc.attr(n,"style"),Some(raw));assert_eq!(b.state.dom_commits,commits.and_then(|v|v.checked_add(1)));}
            }
        }
        run(&mut d,&mut f,&mut p,&reset);p.begin_job();let output=replace(raw,"border-radius",value,"",usize::MAX,&mut p.state).unwrap().unwrap();
        p.begin_job();assert!(replace(raw,"border-radius",value,"",output.len()-1,&mut p.state).is_err());assert_eq!(d.attr(n,"style"),Some(raw));
        p.begin_job();assert_eq!(replace(raw,"border-radius",value,"",output.len(),&mut p.state).unwrap(),Some(output));
    }
    p.begin_job();p.state.copy_work=0;assert_eq!(replace("opacity:0.5;--border-radius:kept","border-radius","","",0,&mut p.state).unwrap(),None);
    run(&mut d,&mut f,&mut p,"s.borderRadius='24px';s.borderRadius='';if(s.borderRadius!==''||s.opacity!=='0.5')throw 'funded recovery';");
}

#[test]
fn css_radius_native_corner_readbacks_expand_both_axes_without_mutation() {
    let(mut d,mut f,mut p)=fixture();positive(&mut d,&mut f,&mut p);
    run(&mut d,&mut f,&mut p,r#"
var corners=['top-left','top-right','bottom-right','bottom-left'],camel=['TopLeft','TopRight','BottomRight','BottomLeft'];
var rows=[['1px','1px','1px','1px','1px'],['1px 2px','1px','2px','1px','2px'],['1px 2px 3px','1px','2px','3px','2px'],['1px 2px 3px 4px','1px','2px','3px','4px']];
for(var horizontal of rows)for(var vertical of rows){
 t.setAttribute('style','border-radius:'+horizontal[0]+' / '+vertical[0]+'!important;opacity:0.5;--Tone:red');
 var before=t.getAttribute('style'),count=s.length,first=s[0],o=new MutationObserver(function(){});o.observe(t,{attributes:true});
 for(var i=0;i<4;i++){var x=horizontal[i+1],y=vertical[i+1],expected=x===y?x:x+' '+y,name='border-'+corners[i]+'-radius';if(s.getPropertyValue(name)!==expected||s['border'+camel[i]+'Radius']!==expected||s.getPropertyPriority(name)!=='important')throw 'radius axes component';}
 if(t.getAttribute('style')!==before||s.length!==count||s[0]!==first||o.takeRecords().length)throw 'readback mutation';o.disconnect();
}
for(var value of ['0','initial','inherit','unset','revert','revert-layer']){t.setAttribute('style','border-radius:'+value);for(var corner of corners)if(s.getPropertyValue('border-'+corner+'-radius')!==value)throw 'radius single/wide';}
t.setAttribute('style','BORDER-RADIUS:/* var(--Ignored) */calc(16px / 2)/**/12px / 4px/**/6px !/**/important');if(s.borderTopLeftRadius!=='calc(16px / 2) 4px'||s.borderTopRightRadius!=='12px 6px'||s.borderBottomRightRadius!=='calc(16px / 2) 4px'||s.borderBottomLeftRadius!=='12px 6px')throw 'comments and nested division';
for(var value of ['var(--Corner)','var(--Corner,8px)','calc(var(--Corner) + 1px) / 4px','8px / var(--Corner)']){t.setAttribute('style','border-top-left-radius:99px;border-radius:'+value+'!important');if(s.borderRadius!==value)throw 'pending raw';for(var corner of corners)if(s.getPropertyValue('border-'+corner+'-radius')!==''||s.getPropertyPriority('border-'+corner+'-radius')!=='important')throw 'pending radius component';}
"#);
}

#[test]
fn css_radius_native_corner_readbacks_priority_source_and_raw_updates() {
    let(mut d,mut f,mut p)=fixture();positive(&mut d,&mut f,&mut p);
    run(&mut d,&mut f,&mut p,r#"
for(var corner of ['top-left','top-right','bottom-right','bottom-left']){
 var name='border-'+corner+'-radius';
 for(var row of [[name+':9px;border-radius:2px','2px'],['border-radius:2px;'+name+':9px','9px'],[name+':9px!important;border-radius:2px','9px'],['border-radius:2px!important;'+name+':9px','2px'],[name+':9px!important;border-radius:2px!important','2px'],['border-radius:2px!important;'+name+':9px!important','9px'],[name+':9px;border-radius:bogus','9px'],['border-radius:2px;'+name+':-1px','2px']]){t.setAttribute('style',row[0]);if(s.getPropertyValue(name)!==row[1])throw 'radius winner';}
}
t.setAttribute('style','border-radius:8px 12px;opacity:0.5;--Tone:red');var held=t.getAttributeNode('style');s.borderTopLeftRadius='6px 3px';if(s.borderRadius!=='6px 12px 8px / 3px 12px 8px'||s.borderTopLeftRadius!=='6px 3px'||s.borderTopRightRadius!=='12px'||s.borderBottomRightRadius!=='8px'||s.borderBottomLeftRadius!=='12px'||held!==t.getAttributeNode('style'))throw 'raw corner update';
var before=t.getAttribute('style'),o=new MutationObserver(function(){});o.observe(t,{attributes:true});s.borderTopRightRadius='-1px';s.borderRadius='bogus';if(t.getAttribute('style')!==before||o.takeRecords().length)throw 'invalid radius mutation';o.disconnect();
t.remove();if(s.borderBottomRightRadius!=='8px')throw 'detached component';s.borderRadius='10px / 4px';if(s.borderTopLeftRadius!=='10px 4px'||s.borderBottomLeftRadius!=='10px 4px')throw 'detached whole';document.body.appendChild(t);if(s.borderTopRightRadius!=='10px 4px'||s.opacity!=='0.5'||s.getPropertyValue('--Tone').trim()!=='red')throw 'reattached component';s.borderRadius='';if(s.borderTopLeftRadius!==''||s.borderBottomRightRadius!=='')throw 'whole clearing';
"#);
}

#[test]
fn css_radius_native_corner_readbacks_exact_work_copy_refusal_and_recovery() {
    let(d,_f,mut p)=fixture();
    let source="border-radius:/* var(--Ignored) */calc(16px / 2) 12px 16px 20px / 4px 6px 8px 10px!important;border-top-left-radius:99px;opacity:0.5";
    for(corner,value)in ["top-left","top-right","bottom-right","bottom-left"].into_iter().zip(["calc(16px / 2) 4px","12px 6px","16px 8px","20px 10px"]) {
        let name=format!("border-{corner}-radius");p.begin_job();let work=p.state.host_work;let copies=p.state.copy_work;
        assert_eq!(super::radius_shorthand_component(source,&name,&mut p.state).unwrap().as_deref(),Some(value));
        let used_work=work-p.state.host_work;let used_copies=copies-p.state.copy_work;assert!(used_work>1&&used_copies>1);
        for copy_budget in [false,true] {for budget in [0,if copy_budget{used_copies-1}else{used_work-1},if copy_budget{used_copies}else{used_work}] {
            p.begin_job();p.state.host_work=used_work;p.state.copy_work=used_copies;
            if copy_budget{p.state.copy_work=budget;}else{p.state.host_work=budget;}
            let commits=p.state.dom_commits;let nodes=d.nodes.len();let result=super::radius_shorthand_component(source,&name,&mut p.state);
            assert_eq!(result.is_ok(),budget==if copy_budget{used_copies}else{used_work});
            if let Ok(value_read)=result{assert_eq!(value_read.as_deref(),Some(value));}
            assert_eq!(p.state.dom_commits,commits);assert_eq!(d.nodes.len(),nodes);
        }}
        p.begin_job();assert_eq!(super::radius_shorthand_component(source,&name,&mut p.state).unwrap().as_deref(),Some(value));
    }
}
