//! Paired item alignment at one ordered cascade position.
//! https://www.w3.org/TR/css-align-3/#place-items-property
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pair { align: Option<FlexAlign>, justify: Justify }

fn align_value(value: &str) -> Option<Option<FlexAlign>> {
    if let Some(value) = flex_align(value) { return Some(Some(value)); }
    let mut words = value.split_ascii_whitespace();
    matches!((words.next(), words.next(), words.next()),
        (Some("last"), Some("baseline"), None) | (Some("baseline"), Some("last"), None)).then_some(None)
}

fn values(value: &str) -> Option<Pair> {
    let count = value.split_ascii_whitespace().take(5).count();
    if count == 0 || count > 4 { return None; }
    let pair = |first: &str, second: &str| Some(Pair {
        align: align_value(first)?, justify: grid_alignment::items_value(second)?,
    });
    // Section 7.3 copies even a baseline value when justification is omitted.
    if let Some(value) = pair(value, value) { return Some(value); }
    for (index, ch) in value.char_indices() {
        if !ch.is_ascii_whitespace() || index > 0 && value.as_bytes()[index - 1].is_ascii_whitespace() { continue; }
        if let Some(pair) = pair(value[..index].trim_ascii(), value[index..].trim_ascii()) { return Some(pair); }
    }
    None
}

pub(super) fn valid(value: &str) -> bool { values(value).is_some() }

pub(super) fn apply(
    style: &mut Style, parent: &Style, declaration: &Declaration, inline: bool,
    sheet_align: &mut FlexAlign, sheet_grid: &mut (Justify, Justify),
    variables: &custom_properties::Variables, budget: &mut custom_properties::Budget,
    has_element_parent: bool,
) -> Result<(), ()> {
    let substituted = custom_properties::has_var(&declaration.value);
    let text;
    let source = if substituted {
        text = variables.substitute(&declaration.value, budget)?;
        text.as_deref().unwrap_or("unset")
    } else { declaration.value.as_str() };
    let value = source.trim().to_ascii_lowercase();
    let initial = (FlexAlign::Stretch, Justify::Normal);
    let pair = match value.as_str() {
        "inherit" if has_element_parent => Some((parent.align_items, parent.justify_items)),
        "inherit" | "initial" | "unset" | "revert" => Some(initial),
        "revert-layer" => Some(if inline { (*sheet_align, sheet_grid.0) } else { initial }),
        _ => match values(&value) {
            // A valid but unavailable first producer declines completeness;
            // neither half may be committed as a successful shorthand.
            Some(Pair { align: None, .. }) => return Err(()),
            Some(Pair { align: Some(align), justify }) => Some((align, justify)),
            None if substituted => Some(initial),
            None => None,
        },
    };
    if let Some((align, justify)) = pair {
        style.align_items = align;
        style.justify_items = justify;
        if !inline { *sheet_align = align; sheet_grid.0 = justify; }
    }
    Ok(())
}


#[cfg(test)]
mod tests {
 use super::*;
 const PROPERTIES:[&str;3]=["align-items","justify-items","place-items"];
 fn document(sheet:&str,body:&str)->Document{crate::html::parse(&format!("<!doctype html><html><head><style>{sheet}</style></head><body>{body}</body></html>"))}
 fn node(d:&Document,id:&str)->usize{(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(id)).unwrap()}
 fn target(decl:&str,inline:&str)->Style{let d=document(&format!("#parent{{align-items:end;justify-items:right}}#target{{{decl}}}"),&format!("<div id=parent><div id=target style='{inline}'></div><div id=ordinary></div></div>"));let s=compute(&d,&HashMap::new());assert_eq!((s[node(&d,"ordinary")].align_items,s[node(&d,"ordinary")].justify_items),(FlexAlign::Stretch,Justify::Normal));s[node(&d,"target")].clone()}
 #[test]
 fn place_items_one_two_multiword_components_and_baseline_copy(){
  for(value,first,second)in[("center","center","center"),("normal","normal","normal"),("stretch","stretch","stretch"),("end right","end","right"),("safe center unsafe self-end","safe center","unsafe self-end"),("unsafe flex-start safe flex-end","unsafe flex-start","safe flex-end"),("safe   center    right","safe   center","right"),("first baseline","first baseline","first baseline"),("baseline first","baseline first","baseline first"),("center legacy right","center","legacy right")]{for variable in [false,true]{let decl=if variable{format!("--items:{};place-items:var(--items)",value.to_ascii_uppercase())}else{format!("place-items:{value}")};let s=target(&decl,"");assert_eq!(s.align_items,flex_align(first).unwrap(),"{value}");assert_eq!(s.justify_items,grid_alignment::items_value(second).unwrap(),"{value}");}}
  assert_eq!(values("first baseline").unwrap().justify,Justify::Unavailable);
  assert_eq!(values("last baseline center").unwrap().align,None);
  assert_eq!(values("baseline last").unwrap().align,None);
 }
 #[test]
 fn place_items_css_wide_copies_and_resets_both_independently(){
  for word in ["inherit","initial","unset","revert"]{for variable in [false,true]{let value=if variable{format!("var(--missing,{word})")}else{word.into()};let s=target(&format!("place-items:center;place-items:{value}"),"");assert_eq!((s.align_items,s.justify_items),if word=="inherit"{(FlexAlign::LogicalEnd,Justify::Right)}else{(FlexAlign::Stretch,Justify::Normal)});}}
  let s=target("place-items:end right","place-items:center;place-items:revert-layer");assert_eq!((s.align_items,s.justify_items),(FlexAlign::LogicalEnd,Justify::Right));
  let s=target("place-items:center;align-items:end;justify-items:unsafe self-end","place-items:start;place-items:var(--missing,revert-layer)");assert_eq!((s.align_items,s.justify_items),(FlexAlign::LogicalEnd,Justify::Unsafe(grid_alignment::JustifyPosition::SelfEnd)));
 }
 #[test]
 fn place_items_cascade_importance_order_and_dynamic_inline_values(){
  for(decl,align,justify)in[("place-items:center;justify-items:right",FlexAlign::Center,Justify::Right),("place-items:center;align-items:end",FlexAlign::LogicalEnd,Justify::Center),("align-items:end!important;place-items:center",FlexAlign::LogicalEnd,Justify::Center),("justify-items:right!important;place-items:center",FlexAlign::Center,Justify::Right),("place-items:center!important;justify-items:right;align-items:end",FlexAlign::Center,Justify::Center)]{let s=target(decl,"");assert_eq!((s.align_items,s.justify_items),(align,justify),"{decl}");}
  let mut d=document("#target{place-items:center}","<div id=target style='place-items:end right'></div>");let n=node(&d,"target");let s=compute(&d,&HashMap::new());assert_eq!((s[n].align_items,s[n].justify_items),(FlexAlign::LogicalEnd,Justify::Right));let crate::html::NodeKind::Element{attrs,..}=&mut d.nodes[n].kind else{unreachable!()};attrs.iter_mut().find(|a|a.name.html_is("style")).unwrap().value="--items:safe center unsafe self-end;place-items:var(--items)".into();let s=compute(&d,&HashMap::new());assert_eq!((s[n].align_items,s[n].justify_items),(flex_align("safe center").unwrap(),Justify::Unsafe(grid_alignment::JustifyPosition::SelfEnd)));
 }
 #[test]
 fn place_items_malformed_transaction_and_invalid_variable_reset(){
  for value in ["left","right center","auto","center auto","safe normal","unsafe stretch","safe baseline","center safe","center inherit","center right extra","safe safe center"]{let s=target(&format!("place-items:end right;place-items:{value}"),"");assert_eq!((s.align_items,s.justify_items),(FlexAlign::LogicalEnd,Justify::Right),"{value}");assert!(!valid(value));}
  for value in ["var(--missing)","var(--bad)","var(--cycle)"]{let s=target(&format!("--bad:left;--cycle:var(--cycle);place-items:end right;place-items:{value}"),"");assert_eq!((s.align_items,s.justify_items),(FlexAlign::Stretch,Justify::Normal),"{value}");}
 }
 #[test]
 fn place_items_substitution_refusal_is_atomic_and_recovers(){
  for(work,copies)in[(0,100000),(100000,0)]{let d=Declaration{name:"place-items".into(),value:"var(--missing,center right)".into(),important:false,stylesheet:None};let mut s=Style::default();s.align_items=FlexAlign::LogicalEnd;s.justify_items=Justify::SelfStart;s.width=Length::Px(23.0);let mut align=s.align_items;let mut grid=(s.justify_items,Justify::Auto);assert!(apply(&mut s,&Style::default(),&d,false,&mut align,&mut grid,&custom_properties::Variables::default(),&mut custom_properties::Budget::with_remaining(work,copies),true).is_err());assert_eq!((s.align_items,s.justify_items,align,grid.0,s.width),(FlexAlign::LogicalEnd,Justify::SelfStart,FlexAlign::LogicalEnd,Justify::SelfStart,Length::Px(23.0)));assert!(apply(&mut s,&Style::default(),&d,false,&mut align,&mut grid,&custom_properties::Variables::default(),&mut custom_properties::Budget::default(),true).is_ok());assert_eq!((s.align_items,s.justify_items,align,grid.0),(FlexAlign::Center,Justify::Right,FlexAlign::Center,Justify::Right));}
  let d=document("#target{place-items:last baseline center}","<div id=target></div>");for transform in [false,true]{let(mut work,mut copies)=(usize::MAX,usize::MAX);let mut budget=CssBudget::new(&mut work,&mut copies);let result=if transform{compute_with_environment_and_properties_transform_budgeted_cached(&d,&HashMap::new(),None,None,&mut budget,None)}else{compute_with_environment_and_properties_budgeted_cached(&d,&HashMap::new(),None,None,&mut budget,None)};assert!(result.is_err());}
 }
 #[test]
 fn place_items_indexed_and_text_admission_share_complete_grammar(){
  for(source,names)in[("place-items:center",vec!["align-items","justify-items"]),("align-items:end!important;place-items:center;justify-items:right",vec!["align-items","justify-items"]),("place-items:center;align-items:end",vec!["justify-items","align-items"]),("place-items:center;place-items:left",vec!["align-items","justify-items"])]{assert_eq!(inline_declaration_names(source,&PROPERTIES,None).unwrap(),names);}
  for value in ["center","safe center unsafe right","first baseline","inherit","var(--missing,center)"]{let source=format!("place-items:{value}");let(mut work,mut copies)=(usize::MAX,usize::MAX);let declarations=inline_text_declarations(&source,&PROPERTIES,&mut CssBudget::new(&mut work,&mut copies)).unwrap();assert_eq!(declarations,vec![("place-items".into(),value.into(),false)]);}
  for name_api in [false,true]{for(mut work,mut copies)in[(0,usize::MAX),(usize::MAX,0)]{let mut budget=CssBudget::new(&mut work,&mut copies);assert!(if name_api{inline_declaration_names("place-items:center",&PROPERTIES,Some(&mut budget)).is_err()}else{inline_text_declarations("place-items:center",&PROPERTIES,&mut budget).is_err()});}}
 }
 #[test]
 fn place_items_warm_cached_substitution_is_metered_on_both_routes(){
  let sheet=format!("html{{--empty:;--small:center;--large:var(--empty){}center}}.small{{place-items:var(--small)}}.large{{place-items:var(--large)}}"," ".repeat(80));let mut d=document(&sheet,"<div id=target class=small style='width:23px;color:#123456'></div>");let n=node(&d,"target");let prior=compute_with_environment_and_properties_cached(&d,&HashMap::new(),None,None,None);
  for transform in [false,true]{if let crate::html::NodeKind::Element{attrs,..}=&mut d.nodes[n].kind{attrs.iter_mut().find(|a|a.name.html_is("class")).unwrap().value="small".into();}let run=|d:&Document,budget:&mut CssBudget<'_>|if transform{compute_with_environment_and_properties_transform_budgeted_cached(d,&HashMap::new(),None,None,budget,prior.stylesheet_cache.as_ref())}else{compute_with_environment_and_properties_budgeted_cached(d,&HashMap::new(),None,None,budget,prior.stylesheet_cache.as_ref())};let(mut work,mut copies)=(usize::MAX,usize::MAX);let control=run(&d,&mut CssBudget::new(&mut work,&mut copies)).unwrap();assert!(prior.stylesheet_cache.as_ref().unwrap().shares_rules(control.stylesheet_cache.as_ref().unwrap()));let short=control.computed_properties.read(n,"--small").unwrap().unwrap();let large=control.computed_properties.read(n,"--large").unwrap().unwrap();assert_eq!((short.trim(),large.trim()),("center","center"));assert!(large.len()>short.len()+64);let admitted=usize::MAX-copies;if let crate::html::NodeKind::Element{attrs,..}=&mut d.nodes[n].kind{attrs.iter_mut().find(|a|a.name.html_is("class")).unwrap().value="large".into();}let before=format!("{:?}",d.nodes);let(mut work,mut copies)=(usize::MAX,admitted+64);assert!(run(&d,&mut CssBudget::new(&mut work,&mut copies)).is_err());assert_eq!(format!("{:?}",d.nodes),before);let(mut work,mut copies)=(usize::MAX,usize::MAX);let recovered=run(&d,&mut CssBudget::new(&mut work,&mut copies)).unwrap();assert_eq!((recovered.styles[n].align_items,recovered.styles[n].justify_items,recovered.styles[n].width,recovered.styles[n].color),(FlexAlign::Center,Justify::Center,Length::Px(23.0),0x123456));assert_eq!(format!("{:?}",d.nodes),before);}
 }
}
