//! Native transform declaration-name trivia through real parsed HTML.
use super::*;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body><div id=target style='opacity:0.5;font-size:20px;--Tone:red;--tone:blue'></div><div id=raw style='/* Before */TRANSFORM/**/:translateX(7px)'></div></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn css_transform_trivia_original_attribute(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var positive=document.getElementById('target').style;positive.transform='translateX(3px)';if(positive.transform!=='translateX(3px)')throw 'native transform positive';var s=document.getElementById('raw').style;if(s.transform!=='translateX(7px)')throw 'commented transform attribute missing';");}
#[test]
fn css_transform_trivia_original_method(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var positive=document.getElementById('target').style;positive.transform='translateX(3px)';if(positive.transform!=='translateX(3px)')throw 'native transform positive';var s=document.getElementById('raw').style;if(s.getPropertyValue('TRANSFORM')!=='translateX(7px)')throw 'commented transform method missing';");}
#[test]
fn css_transform_trivia_original_removal(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var positive=document.getElementById('target').style;positive.transform='translateX(3px)';if(positive.transform!=='translateX(3px)')throw 'native transform positive';var s=document.getElementById('raw').style;if(s.removeProperty('transform')!=='translateX(7px)')throw 'commented transform removal missing';if(s.transform!=='')throw 'commented transform removal retained value';");}

fn raw_fixture(style:&str)->(Document,Forms,Page){let mut d=crate::html::parse(&format!(r#"<!doctype html><html><body><div id=positive style='transform:translateX(3px)'></div><div id=target style='{style}'></div></body></html>"#));d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
#[test]
fn css_transform_trivia_raw_name_matrix_keeps_priority_indices_conversion_and_observation(){
 for style in ["/* Before */transform:translateX(7px)!important;transform:translateY(9px)","\t/**/TRANSFORM /* Name */ :translateX(7px)!important;transform:translateY(9px)","/* ; : transform */ /* Next */transform/**/:translateX(7px)!important;transform:banana!important;transform:translateY(9px)"]{
  let(mut d,mut f,mut p)=raw_fixture(style);run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style,before=t.getAttribute('style'),observer=new MutationObserver(function(){});observer.observe(t,{attributes:true});
if(document.getElementById('positive').style.transform!=='translateX(3px)'||s.transform!=='translateX(7px)'||s.getPropertyPriority('transform')!=='important'||s.length!==1||s[0]!=='transform')throw 'commented transform native matrix';
var hits=0,key={toString:function(){hits++;return 'TRANSFORM';}};if(s.getPropertyValue(key)!=='translateX(7px)'||hits!==1)throw 'commented transform name conversion';
var failed=false;try{s.getPropertyValue(Symbol('name'));}catch(e){failed=e instanceof TypeError;}if(!failed||t.getAttribute('style')!==before||observer.takeRecords().length)throw 'commented transform read mutation';
if(s.removeProperty('transform')!=='translateX(7px)'||s.transform!==''||s.length!==0||observer.takeRecords().length!==1)throw 'commented transform removal transaction';
"#);
 }
}
#[test]
fn css_transform_trivia_duplicate_priority_invalid_literals_and_css_whitespace_boundaries(){
 for (style,expected) in [("transform:translateX(2px);/**/transform/**/:translateY(9px)","translateY(9px)"),("transform:translateX(2px)!important;/**/transform/**/:translateY(9px)!important","translateY(9px)"),("/*a*/transform:translateX(7px);/**/transform:banana!important","translateX(7px)"),("/**/transform:banana",""),("\u{a0}transform:translateX(7px)",""),("transform\u{a0}:translateX(7px)","")]{
  let(mut d,mut f,mut p)=raw_fixture(style);run(&mut d,&mut f,&mut p,&format!("var s=document.getElementById('target').style;if(s.transform!=={expected:?}||s.getPropertyValue('transform')!=={expected:?})throw 'transform trivia duplicate or nonCSS whitespace';"));
 }
}
#[test]
fn css_transform_trivia_commented_unsupported_values_keep_fatal_refusal_and_fresh_recovery(){
 for style in ["/*a*/transform:rotateX(10deg)","/*a*/transform:translateX(3px);/**/transform:scale(2)!important"]{
  let(mut d,mut f,mut p)=raw_fixture(style);run(&mut d,&mut f,&mut p,"if(document.getElementById('positive').style.transform!=='translateX(3px)')throw 'native unsupported control';");let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let before=d.attr(n,"style").unwrap().to_owned();let commits=p.state.dom_commits;
  for operation in ["document.getElementById('target').style.transform;","document.getElementById('target').style.removeProperty('transform');"]{let out=p.console_eval(&mut d,&mut f,operation);assert_eq!(out.errors,1,"{operation}\n{}",p.report());assert!(p.runtime.invocation_failed_fatally());assert_eq!(d.attr(n,"style"),Some(before.as_str()));assert_eq!(p.state.dom_commits,commits);run(&mut d,&mut f,&mut p,"if(document.getElementById('positive').style.transform!=='translateX(3px)')throw 'transform fresh refusal recovery';");}
 }
}
#[test]
fn css_transform_single_rotate_round_trips_without_aborting_script(){
 assert!(finite_plain_rotate("rotate(180deg)"));
 assert!(!finite_plain_rotate("rotate(1e999deg)"));
 let(mut d,mut f,mut p)=fixture();
 run(&mut d,&mut f,&mut p,r#"var t=document.getElementById('target'),s=t.style;
 s.transform='rotate(180deg)';
 if(s.transform!=='rotate(180deg)'||s.getPropertyValue('transform')!=='rotate(180deg)'||!t.getAttribute('style').includes('rotate(180deg)'))throw 'rotate write/read';
 s.transform='rotate(bad)';if(s.transform!=='rotate(180deg)')throw 'invalid rotation changed style';
 if(s.removeProperty('transform')!=='rotate(180deg)'||s.transform!=='')throw 'rotate removal';
 s.transform='scale(1)';if(s.transform!=='scale(1)'||s.getPropertyValue('transform')!=='scale(1)')throw 'identity scale write/read';
 if(s.removeProperty('transform')!=='scale(1)'||s.transform!=='')throw 'identity scale removal';
 s.transform='scaleX(0)';if(s.transform!=='scaleX(0)'||s.getPropertyValue('transform')!=='scaleX(0)'||!t.getAttribute('style').includes('scaleX(0)'))throw 'zero horizontal scale write/read';
 if(s.removeProperty('transform')!=='scaleX(0)'||s.transform!=='')throw 'zero horizontal scale removal';"#);
}
#[test]
fn css_transform_trivia_actual_normalization_work_copy_refusal_and_recovery(){
 let(mut d,mut f,mut p)=raw_fixture("/**/transform/**/:translateX(7px)");let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let before=d.attr(n,"style").unwrap().to_owned();
 for copies in [false,true]{p.begin_job();if copies{p.state.copy_work=0}else{p.state.host_work=0}let commits=p.state.dom_commits;assert!(declaration(&before,&mut p.state).is_err());assert_eq!(d.attr(n,"style"),Some(before.as_str()));assert_eq!(p.state.dom_commits,commits);}
 run(&mut d,&mut f,&mut p,"var s=document.getElementById('target').style;if(s.transform!=='translateX(7px)')throw 'transform funded fresh read';s.transform='translateY(4px)';if(s.transform!=='translateY(4px)')throw 'transform funded fresh mutation';");
}

#[test]
fn css_transform_fractional_horizontal_scale_keeps_pending_reactions() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, r#"
        var target = document.getElementById('target');
        var style = target.style, complete;
        var response = new Promise(function (resolve) { complete = resolve; });
        response.then(function (text) { target.textContent = JSON.parse(text).result; });
        requestAnimationFrame(function () {
            style.transform = 'scaleX(0.01)';
            if (style.transform !== 'scaleX(0.01)') throw 'fractional scale assignment';
            style.setProperty('transform', 'SCALEX(-2.5e-1)', 'important');
            if (style.getPropertyValue('transform') !== 'SCALEX(-2.5e-1)' ||
                style.getPropertyPriority('transform') !== 'important') throw 'horizontal scale readback';
            style.transform = 'scaleX(1, 2)';
            if (style.removeProperty('transform') !== 'SCALEX(-2.5e-1)') throw 'invalid scale mutation';
        });
    "#);

    let due = page.state.animation_due.unwrap();
    let outcome = page.poll_timer_at(&mut doc, &mut forms, due).unwrap();
    assert_eq!(outcome.errors, 0, "{}", page.report());
    run(&mut doc, &mut forms, &mut page, r#"complete('{"result":"loaded"}');"#);
    run(&mut doc, &mut forms, &mut page,
        "if (target.textContent !== 'loaded') throw 'pending response reaction lost';");
}
