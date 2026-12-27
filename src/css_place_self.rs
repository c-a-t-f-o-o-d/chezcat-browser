//! Paired subject alignment at one ordered cascade position.
//! https://www.w3.org/TR/css-align-3/#place-self-property
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Align { Known(Option<FlexAlign>), Unavailable }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pair { align: Align, justify: Justify }
fn align_value(value: &str) -> Option<Align> {
    if value == "auto" { return Some(Align::Known(None)); }
    if let Some(value) = flex_self_align(value) { return Some(Align::Known(Some(value))); }
    let mut words = value.split_ascii_whitespace();
    matches!((words.next(), words.next(), words.next()),
        (Some("last"), Some("baseline"), None) | (Some("baseline"), Some("last"), None)).then_some(Align::Unavailable)
}
fn values(value: &str) -> Option<Pair> {
    let count = value.split_ascii_whitespace().take(5).count();
    if count == 0 || count > 4 { return None; }
    let pair = |first: &str, second: &str| Some(Pair {
        align: align_value(first)?, justify: grid_alignment::self_value(second)?,
    });
    // Section 6.3 copies even baseline and auto when the second value is omitted.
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
    sheet_align: &mut Option<FlexAlign>, sheet_grid: &mut (Justify, Justify),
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
    let initial = (None, Justify::Auto);
    let pair = match value.as_str() {
        "inherit" if has_element_parent => Some((parent.align_self, parent.justify_self)),
        "inherit" | "initial" | "unset" | "revert" => Some(initial),
        "revert-layer" => Some(if inline { (*sheet_align, sheet_grid.1) } else { initial }),
        _ => match values(&value) {
            Some(Pair { align: Align::Unavailable, .. }) => return Err(()),
            Some(Pair { align: Align::Known(align), justify }) => Some((align, justify)),
            None if substituted => Some(initial),
            None => None,
        },
    };
    if let Some((align, justify)) = pair {
        style.align_self = align;
        style.justify_self = justify;
        if !inline { *sheet_align = align; sheet_grid.1 = justify; }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
 use super::*;
 const PROPERTIES:[&str;3]=["align-self","justify-self","place-self"];
 fn document(sheet:&str,body:&str)->Document{crate::html::parse(&format!("<!doctype html><html><head><style>{sheet}</style></head><body>{body}</body></html>"))}
 fn node(d:&Document,id:&str)->usize{(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(id)).unwrap()}
 fn target(decl:&str,inline:&str)->Style{let d=document(&format!("#parent{{align-self:end;justify-self:right;align-items:start;justify-items:start}}#target{{{decl}}}"),&format!("<div id=parent><div id=target style='{inline}'></div><div id=ordinary></div></div>"));let s=compute(&d,&HashMap::new());assert_eq!((s[node(&d,"ordinary")].align_self,s[node(&d,"ordinary")].justify_self),(None,Justify::Auto));s[node(&d,"target")].clone()}
 #[test]
 fn place_self_complete_components_auto_normal_and_baseline_copy(){
  for(value,first,second)in[("center","center","center"),("auto","auto","auto"),("auto right","auto","right"),("center auto","center","auto"),("auto center","auto","center"),("normal","normal","normal"),("safe normal","safe normal","safe normal"),("unsafe normal","unsafe normal","unsafe normal"),("stretch","stretch","stretch"),("end right","end","right"),("safe center unsafe self-end","safe center","unsafe self-end"),("unsafe flex-start safe flex-end","unsafe flex-start","safe flex-end"),("first baseline","first baseline","first baseline"),("baseline first","baseline first","baseline first")]{for variable in [false,true]{let decl=if variable{format!("--self:{};place-self:var(--self)",value.to_ascii_uppercase())}else{format!("place-self:{value}")};let s=target(&decl,"");assert_eq!(Align::Known(s.align_self),align_value(first).unwrap(),"{value}");assert_eq!(s.justify_self,grid_alignment::self_value(second).unwrap(),"{value}");assert_eq!((s.align_items,s.justify_items),(FlexAlign::Stretch,Justify::Normal));}}
  assert_eq!(values("first baseline").unwrap().justify,Justify::Unavailable);assert_eq!(values("last baseline center").unwrap().align,Align::Unavailable);assert_eq!(values("baseline last").unwrap().align,Align::Unavailable);
 }
 #[test]
 fn place_self_css_wide_independent_inheritance_resets_and_rollback(){
  for word in ["inherit","initial","unset","revert"]{for variable in [false,true]{let value=if variable{format!("var(--missing,{word})")}else{word.into()};let s=target(&format!("place-self:center;place-self:{value}"),"");assert_eq!((s.align_self,s.justify_self),if word=="inherit"{(Some(FlexAlign::LogicalEnd),Justify::Right)}else{(None,Justify::Auto)});}}
  let s=target("place-self:end right","place-self:center;place-self:revert-layer");assert_eq!((s.align_self,s.justify_self),(Some(FlexAlign::LogicalEnd),Justify::Right));
  let s=target("place-self:center;align-self:end;justify-self:unsafe self-end","place-self:start;place-self:var(--missing,revert-layer)");assert_eq!((s.align_self,s.justify_self),(Some(FlexAlign::LogicalEnd),Justify::Unsafe(grid_alignment::JustifyPosition::SelfEnd)));
 }
 #[test]
 fn place_self_cascade_importance_order_and_dynamic_inline(){
  for(decl,align,justify)in[("place-self:center;justify-self:right",FlexAlign::Center,Justify::Right),("place-self:center;align-self:end",FlexAlign::LogicalEnd,Justify::Center),("align-self:end!important;place-self:center",FlexAlign::LogicalEnd,Justify::Center),("justify-self:right!important;place-self:center",FlexAlign::Center,Justify::Right),("place-self:center!important;justify-self:right;align-self:end",FlexAlign::Center,Justify::Center)]{let s=target(decl,"");assert_eq!((s.align_self,s.justify_self),(Some(align),justify),"{decl}");}
  let mut d=document("#target{place-self:center}","<div id=target style='place-self:end right'></div>");let n=node(&d,"target");let before=compute(&d,&HashMap::new());assert_eq!(before[n].justify_self,Justify::Right);let crate::html::NodeKind::Element{attrs,..}=&mut d.nodes[n].kind else{unreachable!()};attrs.iter_mut().find(|a|a.name.html_is("style")).unwrap().value="--self:auto;place-self:var(--self)".into();let s=compute(&d,&HashMap::new());assert_eq!((s[n].align_self,s[n].justify_self),(None,Justify::Auto));
 }
 #[test]
 fn place_self_malformed_transaction_and_invalid_variable_reset(){
  for value in ["left","right center","legacy","center legacy right","safe auto","unsafe auto","safe stretch","safe baseline","center safe","center inherit","center right extra","safe safe center"]{let s=target(&format!("place-self:end right;place-self:{value}"),"");assert_eq!((s.align_self,s.justify_self),(Some(FlexAlign::LogicalEnd),Justify::Right),"{value}");assert!(!valid(value));}
  for value in ["var(--missing)","var(--bad)","var(--cycle)"]{let s=target(&format!("--bad:left;--cycle:var(--cycle);place-self:end right;place-self:{value}"),"");assert_eq!((s.align_self,s.justify_self),(None,Justify::Auto));}
 }
 #[test]
 fn place_self_substitution_refusal_atomic_snapshot_recovery(){
  for(work,copies)in[(0,100000),(100000,0)]{let d=Declaration{name:"place-self".into(),value:"var(--missing,center right)".into(),important:false,stylesheet:None};let mut s=Style::default();s.align_self=Some(FlexAlign::LogicalEnd);s.justify_self=Justify::SelfStart;s.width=Length::Px(23.0);let mut align=s.align_self;let mut grid=(Justify::Right,s.justify_self);assert!(apply(&mut s,&Style::default(),&d,false,&mut align,&mut grid,&custom_properties::Variables::default(),&mut custom_properties::Budget::with_remaining(work,copies),true).is_err());assert_eq!((s.align_self,s.justify_self,align,grid.0,grid.1,s.width),(Some(FlexAlign::LogicalEnd),Justify::SelfStart,Some(FlexAlign::LogicalEnd),Justify::Right,Justify::SelfStart,Length::Px(23.0)));assert!(apply(&mut s,&Style::default(),&d,false,&mut align,&mut grid,&custom_properties::Variables::default(),&mut custom_properties::Budget::default(),true).is_ok());assert_eq!((s.align_self,s.justify_self,align,grid.0,grid.1),(Some(FlexAlign::Center),Justify::Right,Some(FlexAlign::Center),Justify::Right,Justify::Right));}
 }
 #[test]
 fn place_self_unavailable_first_declines_both_metered_routes(){
  let d=document("#target{place-self:last baseline center}","<div id=target></div>");for transform in [false,true]{let(mut work,mut copies)=(usize::MAX,usize::MAX);let mut budget=CssBudget::new(&mut work,&mut copies);let result=if transform{compute_with_environment_and_properties_transform_budgeted_cached(&d,&HashMap::new(),None,None,&mut budget,None)}else{compute_with_environment_and_properties_budgeted_cached(&d,&HashMap::new(),None,None,&mut budget,None)};assert!(result.is_err());}
 }
 #[test]
 fn place_self_indexed_text_complete_grammar_order_and_refusal(){
  for(source,names)in[("place-self:center",vec!["align-self","justify-self"]),("align-self:end!important;place-self:center;justify-self:right",vec!["align-self","justify-self"]),("place-self:center;align-self:end",vec!["justify-self","align-self"]),("place-self:center;place-self:left",vec!["align-self","justify-self"])]{assert_eq!(inline_declaration_names(source,&PROPERTIES,None).unwrap(),names);}
  for value in ["auto","safe normal","center auto","safe center unsafe right","first baseline","inherit","var(--missing,center)"]{let source=format!("place-self:{value}");let(mut work,mut copies)=(usize::MAX,usize::MAX);assert_eq!(inline_text_declarations(&source,&PROPERTIES,&mut CssBudget::new(&mut work,&mut copies)).unwrap(),vec![("place-self".into(),value.into(),false)]);}
  for name_api in [false,true]{for(mut work,mut copies)in[(0,usize::MAX),(usize::MAX,0)]{let mut budget=CssBudget::new(&mut work,&mut copies);assert!(if name_api{inline_declaration_names("place-self:center",&PROPERTIES,Some(&mut budget)).is_err()}else{inline_text_declarations("place-self:center",&PROPERTIES,&mut budget).is_err()});}}
 }
 #[test]
 fn place_self_warm_cached_substitution_is_metered_on_both_routes(){
  let sheet=format!("html{{--empty:;--small:center;--large:var(--empty){}center}}.small{{place-self:var(--small)}}.large{{place-self:var(--large)}}"," ".repeat(80));let mut d=document(&sheet,"<div id=target class=small style='width:23px;color:#123456'></div>");let n=node(&d,"target");let prior=compute_with_environment_and_properties_cached(&d,&HashMap::new(),None,None,None);
  for transform in [false,true]{if let crate::html::NodeKind::Element{attrs,..}=&mut d.nodes[n].kind{attrs.iter_mut().find(|a|a.name.html_is("class")).unwrap().value="small".into();}let run=|d:&Document,budget:&mut CssBudget<'_>|if transform{compute_with_environment_and_properties_transform_budgeted_cached(d,&HashMap::new(),None,None,budget,prior.stylesheet_cache.as_ref())}else{compute_with_environment_and_properties_budgeted_cached(d,&HashMap::new(),None,None,budget,prior.stylesheet_cache.as_ref())};let(mut work,mut copies)=(usize::MAX,usize::MAX);let control=run(&d,&mut CssBudget::new(&mut work,&mut copies)).unwrap();assert!(prior.stylesheet_cache.as_ref().unwrap().shares_rules(control.stylesheet_cache.as_ref().unwrap()));let short=control.computed_properties.read(n,"--small").unwrap().unwrap();let large=control.computed_properties.read(n,"--large").unwrap().unwrap();assert_eq!((short.trim(),large.trim()),("center","center"));assert!(large.len()>short.len()+64);let admitted=usize::MAX-copies;if let crate::html::NodeKind::Element{attrs,..}=&mut d.nodes[n].kind{attrs.iter_mut().find(|a|a.name.html_is("class")).unwrap().value="large".into();}let before=format!("{:?}",d.nodes);let(mut work,mut copies)=(usize::MAX,admitted+64);assert!(run(&d,&mut CssBudget::new(&mut work,&mut copies)).is_err());assert_eq!(format!("{:?}",d.nodes),before);let(mut work,mut copies)=(usize::MAX,usize::MAX);let recovered=run(&d,&mut CssBudget::new(&mut work,&mut copies)).unwrap();assert_eq!((recovered.styles[n].align_self,recovered.styles[n].justify_self,recovered.styles[n].width,recovered.styles[n].color),(Some(FlexAlign::Center),Justify::Center,Length::Px(23.0),0x123456));assert_eq!(format!("{:?}",d.nodes),before);}
 }
}
