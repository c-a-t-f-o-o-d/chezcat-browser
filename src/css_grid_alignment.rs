//! Finite grid item inline alignment in the ordinary ordered cascade.
//! https://www.w3.org/TR/css-align-3/#justify-self-property
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Justify {
    Auto,
    Normal,
    Stretch,
    Start,
    Center,
    End,
    Left,
    Right,
    SelfStart,
    SelfEnd,
    FlexStart,
    FlexEnd,
    Safe(JustifyPosition),
    Unsafe(JustifyPosition),
    /// A recognized unsupported winner or refused bounded substitution.
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JustifyPosition { Normal, Start, Center, End, Left, Right, SelfStart, SelfEnd, FlexStart, FlexEnd }

impl Justify {
    /// Computed keywords retain explicit overflow and self/physical distinctions.
    /// Unsupported winners have no trustworthy serialization.
    pub(crate) fn as_css(self) -> Option<&'static str> {
        Some(match self {
            Self::Auto => "auto",
            Self::Normal => "normal",
            Self::Stretch => "stretch",
            Self::Start => "start",
            Self::Center => "center",
            Self::End => "end",
            Self::Left => "left",
            Self::Right => "right",
            Self::SelfStart => "self-start",
            Self::SelfEnd => "self-end",
            Self::FlexStart => "flex-start",
            Self::FlexEnd => "flex-end",
            Self::Safe(JustifyPosition::Normal) => "safe normal",
            Self::Safe(JustifyPosition::Start) => "safe start",
            Self::Safe(JustifyPosition::Center) => "safe center",
            Self::Safe(JustifyPosition::End) => "safe end",
            Self::Safe(JustifyPosition::Left) => "safe left",
            Self::Safe(JustifyPosition::Right) => "safe right",
            Self::Safe(JustifyPosition::SelfStart) => "safe self-start",
            Self::Safe(JustifyPosition::SelfEnd) => "safe self-end",
            Self::Safe(JustifyPosition::FlexStart) => "safe flex-start",
            Self::Safe(JustifyPosition::FlexEnd) => "safe flex-end",
            Self::Unsafe(JustifyPosition::Normal) => "unsafe normal",
            Self::Unsafe(JustifyPosition::Start) => "unsafe start",
            Self::Unsafe(JustifyPosition::Center) => "unsafe center",
            Self::Unsafe(JustifyPosition::End) => "unsafe end",
            Self::Unsafe(JustifyPosition::Left) => "unsafe left",
            Self::Unsafe(JustifyPosition::Right) => "unsafe right",
            Self::Unsafe(JustifyPosition::SelfStart) => "unsafe self-start",
            Self::Unsafe(JustifyPosition::SelfEnd) => "unsafe self-end",
            Self::Unsafe(JustifyPosition::FlexStart) => "unsafe flex-start",
            Self::Unsafe(JustifyPosition::FlexEnd) => "unsafe flex-end",
            Self::Unavailable => return None,
        })
    }

    /// Sizing retains the base keyword, independently of explicit overflow policy.
    pub(crate) fn base(self) -> Self {
        match self {
            Self::Safe(position) | Self::Unsafe(position) => match position {
                JustifyPosition::Normal => Self::Normal,
                JustifyPosition::Start => Self::Start,
                JustifyPosition::Center => Self::Center,
                JustifyPosition::End => Self::End,
                JustifyPosition::Left => Self::Left,
                JustifyPosition::Right => Self::Right,
                JustifyPosition::SelfStart => Self::SelfStart,
                JustifyPosition::SelfEnd => Self::SelfEnd,
                JustifyPosition::FlexStart => Self::FlexStart,
                JustifyPosition::FlexEnd => Self::FlexEnd,
            },
            value => value,
        }
    }

    /// The distance of a margin box from the left side of its grid area, after
    /// auto margins. `container` and `own` say whether the grid and the item
    /// are written from right to left.
    pub(crate) fn offset(self, spare: i32, container: bool, own: bool) -> i32 {
        let at_right = match self.base() {
            _ if spare < 0 && matches!(self, Self::Safe(_)) => container,
            Self::Center => return (f64::from(spare) / 2.0).round() as i32,
            Self::Left => false,
            Self::Right => true,
            Self::SelfStart => own,
            Self::SelfEnd => !own,
            Self::End | Self::FlexEnd => !container,
            _ => container,
        };
        if at_right { spare } else { 0 }
    }
}

fn keyword(value: &str, item: bool) -> Option<Justify> {
    let mut words = value.split_ascii_whitespace();
    if let (Some(mode @ ("safe" | "unsafe")), Some(position), None) = (words.next(), words.next(), words.next()) {
        let position = match position {
            "normal" if item => JustifyPosition::Normal,
            "start" => JustifyPosition::Start,
            "center" => JustifyPosition::Center,
            "end" => JustifyPosition::End,
            "left" => JustifyPosition::Left,
            "right" => JustifyPosition::Right,
            "self-start" => JustifyPosition::SelfStart,
            "self-end" => JustifyPosition::SelfEnd,
            "flex-start" => JustifyPosition::FlexStart,
            "flex-end" => JustifyPosition::FlexEnd,
            _ => return None,
        };
        return Some(if mode == "safe" { Justify::Safe(position) } else { Justify::Unsafe(position) });
    }
    Some(match value {
        "auto" if item => Justify::Auto,
        "normal" => Justify::Normal,
        "stretch" => Justify::Stretch,
        "start" => Justify::Start,
        "center" => Justify::Center,
        "end" => Justify::End,
        "left" => Justify::Left,
        "right" => Justify::Right,
        "self-start" => Justify::SelfStart,
        "self-end" => Justify::SelfEnd,
        "flex-start" => Justify::FlexStart,
        "flex-end" => Justify::FlexEnd,
        _ => return None,
    })
}

fn unsupported(value: &str, item: bool) -> bool {
    let position = |word| {
        matches!(
            word,
            "start"
                | "center"
                | "end"
                | "self-start"
                | "self-end"
                | "flex-start"
                | "flex-end"
                | "left"
                | "right"
        )
    };
    let mut words = value.split_ascii_whitespace();
    let (Some(first), second, third) = (words.next(), words.next(), words.next()) else {
        return false;
    };
    if third.is_some() {
        return false;
    }
    if second.is_none()
        && matches!(
            first,
            "baseline"
        )
        || matches!(first, "first" | "last") && second == Some("baseline")
        || first == "baseline" && second.is_some_and(|word| matches!(word, "first" | "last"))
    {
        return true;
    }
    if matches!(first, "safe" | "unsafe") {
        return second.is_some_and(|word| position(word) || item && word == "normal");
    }
    !item
        && (first == "legacy"
            && second.is_none_or(|word| matches!(word, "left" | "right" | "center"))
            || matches!(first, "left" | "right" | "center") && second == Some("legacy"))
}

pub(super) fn specified(name: &str, source: &str) -> Option<String> {
    let clean = super::without_comments(source);
    let value = clean.trim_matches([' ', '\t', '\r', '\n', '\u{c}']);
    if value.is_empty() { return None; }
    // Keep custom property spelling and uncomputed tokens intact.
    if custom_properties::has_var(value) { return Some(value.to_owned()); }
    let lower = value.to_ascii_lowercase();
    let mut value = String::new();
    for word in lower.split_ascii_whitespace() {
        if !value.is_empty() { value.push(' '); }
        value.push_str(word);
    }
    if matches!(value.as_str(), "inherit" | "initial" | "unset" | "revert" | "revert-layer") {
        return Some(value);
    }
    let parsed = match name { "justify-items" => items_value(&value), "justify-self" => self_value(&value), _ => None };
    parsed.map(|_| value)
}

pub(super) fn self_value(value: &str) -> Option<Justify> {
    keyword(value, true).or_else(|| unsupported(value, true).then_some(Justify::Unavailable))
}

pub(super) fn items_value(value: &str) -> Option<Justify> {
    keyword(value, false).or_else(|| unsupported(value, false).then_some(Justify::Unavailable))
}

pub(super) fn apply(
    style: &mut Style,
    parent: &Style,
    declaration: &Declaration,
    inline: bool,
    sheet: &mut (Justify, Justify),
    variables: &custom_properties::Variables,
    budget: &mut custom_properties::Budget,
) -> bool {
    let item = match declaration.name.as_str() {
        "justify-items" => false,
        "justify-self" => true,
        _ => return false,
    };
    let initial = if item { Justify::Auto } else { Justify::Normal };
    let substituted = custom_properties::has_var(&declaration.value);
    let text;
    let source = if substituted {
        match variables.substitute(&declaration.value, budget) {
            Ok(Some(value)) => {
                text = value;
                text.as_str()
            }
            Ok(None) => "unset",
            Err(()) => {
                let target = if item {
                    &mut style.justify_self
                } else {
                    &mut style.justify_items
                };
                *target = Justify::Unavailable;
                if !inline {
                    if item {
                        sheet.1 = Justify::Unavailable;
                    } else {
                        sheet.0 = Justify::Unavailable;
                    }
                }
                return true;
            }
        }
    } else {
        declaration.value.as_str()
    };
    let value = source.trim().to_ascii_lowercase();
    let computed = match value.as_str() {
        "inherit" => Some(if item {
            parent.justify_self
        } else {
            parent.justify_items
        }),
        "initial" | "unset" | "revert" => Some(initial),
        "revert-layer" => Some(if inline {
            if item {
                sheet.1
            } else {
                sheet.0
            }
        } else {
            initial
        }),
        _ => keyword(&value, item)
            .or_else(|| unsupported(&value, item).then_some(Justify::Unavailable))
            .or_else(|| substituted.then_some(initial)),
    };
    if let Some(value) = computed {
        if item {
            style.justify_self = value;
        } else {
            style.justify_items = value;
        }
        if !inline {
            if item {
                sheet.1 = value;
            } else {
                sheet.0 = value;
            }
        }
    }
    true
}

#[cfg(test)]
mod physical_tests {
 use super::*;
 fn computed(sheet:&str)->(crate::html::Document,Vec<Style>){let d=crate::html::parse(&format!("<style>{sheet}</style><div id=parent><div id=target></div><div id=ordinary></div></div>"));let styles=compute(&d,&HashMap::new());(d,styles)}
 fn target<'a>(d:&crate::html::Document,s:&'a[Style],id:&str)->&'a Style{&s[(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(id)).unwrap()]}
 #[test]
 fn grid_physical_inline_computed_literal_variable_and_case_states(){
  assert_ne!(Justify::Left,Justify::Start);assert_ne!(Justify::Right,Justify::End);
  for property in ["justify-items","justify-self"]{for(value,expected)in[("left",Justify::Left),("right",Justify::Right),("LEFT",Justify::Left),("RIGHT",Justify::Right)]{for variable in[false,true]{let decl=if variable{format!("--side:{value};{property}:var(--side)")}else{format!("{property}:{value}")};let(d,s)=computed(&format!("#target{{{decl}}}"));let t=target(&d,&s,"target");assert_eq!(if property=="justify-items"{t.justify_items}else{t.justify_self},expected,"{decl}");}}}
 }
 #[test]
 fn grid_physical_inline_css_wide_independent_inheritance_and_rollback(){
  for property in["justify-items","justify-self"]{for keyword in["inherit","initial","unset","revert"]{for variable in[false,true]{let decl=if variable{format!("{property}:var(--missing,{keyword})")}else{format!("{property}:{keyword}")};let(d,s)=computed(&format!("#parent{{justify-items:left;justify-self:right}}#target{{{property}:center;{decl}}}"));let t=target(&d,&s,"target");let expected=if keyword=="inherit"{if property=="justify-items"{Justify::Left}else{Justify::Right}}else if property=="justify-items"{Justify::Normal}else{Justify::Auto};assert_eq!(if property=="justify-items"{t.justify_items}else{t.justify_self},expected);let o=target(&d,&s,"ordinary");assert_eq!((o.justify_items,o.justify_self),(Justify::Normal,Justify::Auto));}}}
  let mut d=crate::html::parse("<style>#target{justify-items:left;justify-self:right}</style><div id=target style='justify-items:center;justify-items:revert-layer;justify-self:center;justify-self:revert-layer'></div>");let s=compute(&d,&HashMap::new());assert_eq!((target(&d,&s,"target").justify_items,target(&d,&s,"target").justify_self),(Justify::Left,Justify::Right));let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let crate::html::NodeKind::Element{attrs,..}=&mut d.nodes[n].kind else{unreachable!()};attrs.iter_mut().find(|a|a.name.html_is("style")).unwrap().value="justify-items:right;justify-self:left".into();let s=compute(&d,&HashMap::new());assert_eq!((s[n].justify_items,s[n].justify_self),(Justify::Right,Justify::Left));
 }
 #[test]
 fn grid_physical_inline_invalid_and_recognized_unsupported_winners_remain_distinct(){
  for property in["justify-items","justify-self"]{for(value,expected)in[("left right",Justify::Right),("right extra",Justify::Right),("first baseline",Justify::Unavailable),("last baseline",Justify::Unavailable),("var(--missing)",if property=="justify-items"{Justify::Normal}else{Justify::Auto}),("var(--missing,left)",Justify::Left)]{let(d,s)=computed(&format!("#target{{{property}:right;{property}:{value}}}"));let t=target(&d,&s,"target");assert_eq!(if property=="justify-items"{t.justify_items}else{t.justify_self},expected,"{property}:{value}");}}
 }
 #[test]
 fn grid_physical_inline_budget_refusal_and_recovery_preserve_unrelated_state(){
  for property in["justify-items","justify-self"]{for(work,copies)in[(0,100000),(100000,0)]{let declaration=Declaration{name:property.into(),value:"var(--missing,right)".into(),important:false,stylesheet:None};let mut s=Style::default();s.width=Length::Px(23.0);let mut sheet=(Justify::Normal,Justify::Auto);assert!(apply(&mut s,&Style::default(),&declaration,false,&mut sheet,&custom_properties::Variables::default(),&mut custom_properties::Budget::with_remaining(work,copies)));assert_eq!(if property=="justify-items"{s.justify_items}else{s.justify_self},Justify::Unavailable);assert_eq!(s.width,Length::Px(23.0));assert!(apply(&mut s,&Style::default(),&declaration,false,&mut sheet,&custom_properties::Variables::default(),&mut custom_properties::Budget::default()));assert_eq!(if property=="justify-items"{s.justify_items}else{s.justify_self},Justify::Right);}}
 }
}


#[cfg(test)]
mod overflow_tests {
    use super::*;
    fn target(sheet:&str, inline:&str)->Style {
        let d=crate::html::parse(&format!("<style>#parent{{justify-items:safe right;justify-self:unsafe center}}{sheet}</style><div id=parent><div id=target style='{inline}'></div></div>"));
        let s=compute(&d,&HashMap::new());s[(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap()].clone()
    }
    #[test]
    fn grid_overflow_mode_computed_grammar_preserves_explicit_identity(){
        for property in ["justify-items","justify-self"] {for (word,pos) in [("start",JustifyPosition::Start),("center",JustifyPosition::Center),("end",JustifyPosition::End),("left",JustifyPosition::Left),("right",JustifyPosition::Right)] {for safe in [true,false] {
            let mode=if safe{"safe"}else{"unsafe"};let s=target(&format!("#target{{{property}:{}   {word}}}",mode.to_ascii_uppercase()),"");
            assert_eq!(if property=="justify-items"{s.justify_items}else{s.justify_self},if safe{Justify::Safe(pos)}else{Justify::Unsafe(pos)});
        }}}
        for mode in ["safe","unsafe"] {let s=target(&format!("#target{{justify-self:{mode} normal;justify-items:right;justify-items:{mode} normal}}"),"");assert_eq!(s.justify_self.base(),Justify::Normal);assert_eq!(s.justify_items,Justify::Right);}
        for value in ["safe","unsafe","center safe","safe safe center","safe center extra","safe auto","unsafe stretch","safe baseline"] {let s=target(&format!("#target{{justify-items:right;justify-self:left;justify-items:{value};justify-self:{value}}}"),"");assert_eq!((s.justify_items,s.justify_self),(Justify::Right,Justify::Left),"{value}");}
        let s=target("#target{justify-items:first baseline;justify-self:last baseline}","");assert_eq!((s.justify_items,s.justify_self),(Justify::Unavailable,Justify::Unavailable));
    }
    #[test]
    fn grid_overflow_mode_css_wide_variables_and_inline_rollback(){
        for variable in [false,true] {for word in ["inherit","initial","unset","revert"] {
            let value=if variable{format!("var(--missing,{word})")}else{word.into()};let s=target(&format!("#target{{justify-items:center;justify-self:end;justify-items:{value};justify-self:{value}}}"),"");
            let expected=if word=="inherit"{(Justify::Safe(JustifyPosition::Right),Justify::Unsafe(JustifyPosition::Center))}else{(Justify::Normal,Justify::Auto)};assert_eq!((s.justify_items,s.justify_self),expected);
        }}
        let s=target("#target{--side:safe right;justify-items:var(--side);justify-self:unsafe center}","justify-items:left;justify-items:revert-layer;justify-self:right;justify-self:revert-layer");assert_eq!((s.justify_items,s.justify_self),(Justify::Safe(JustifyPosition::Right),Justify::Unsafe(JustifyPosition::Center)));
        let s=target("#target{justify-items:safe right;justify-self:unsafe center;justify-items:var(--missing);justify-self:var(--missing)}","");assert_eq!((s.justify_items,s.justify_self),(Justify::Normal,Justify::Auto));
        let s=target("#target{justify-self:safe right}","--side:unsafe center;justify-self:var(--side)");assert_eq!(s.justify_self,Justify::Unsafe(JustifyPosition::Center));
    }
    #[test]
    fn grid_overflow_mode_refused_substitution_and_recovery(){
        for property in ["justify-items","justify-self"] {for(work,copies)in[(0,100000),(100000,0)] {
            let d=Declaration{name:property.into(),value:"var(--missing,safe right)".into(),important:false,stylesheet:None};let mut s=Style::default();s.width=Length::Px(29.0);let mut sheet=(Justify::Normal,Justify::Auto);
            assert!(apply(&mut s,&Style::default(),&d,false,&mut sheet,&custom_properties::Variables::default(),&mut custom_properties::Budget::with_remaining(work,copies)));assert_eq!(if property=="justify-items"{s.justify_items}else{s.justify_self},Justify::Unavailable);assert_eq!(s.width,Length::Px(29.0));
            assert!(apply(&mut s,&Style::default(),&d,false,&mut sheet,&custom_properties::Variables::default(),&mut custom_properties::Budget::default()));assert_eq!(if property=="justify-items"{s.justify_items}else{s.justify_self},Justify::Safe(JustifyPosition::Right));
        }}
    }
    #[test]
    fn grid_overflow_mode_offsets_preserve_default_and_signed_modes(){
        for spare in [-40,0,40] {assert_eq!(Justify::Safe(JustifyPosition::Right).offset(spare,false,false),spare.max(0));assert_eq!(Justify::Unsafe(JustifyPosition::Right).offset(spare,false,false),spare);assert_eq!(Justify::Safe(JustifyPosition::Center).offset(spare,false,false),if spare<0{0}else{spare/2});assert_eq!(Justify::Unsafe(JustifyPosition::Center).offset(spare,false,false),spare/2);}
        assert_ne!(Justify::Safe(JustifyPosition::Right),Justify::Unsafe(JustifyPosition::Right));assert_ne!(Justify::Unsafe(JustifyPosition::Right),Justify::Right);
    }
}


#[cfg(test)]
mod flow_tests {
 use super::*;
 fn target(decl:&str,inline:&str)->Style{let d=crate::html::parse(&format!("<style>#parent{{justify-items:safe self-end;justify-self:unsafe flex-start}}#target{{{decl}}}</style><div id=parent><div id=target style='{inline}'></div></div>"));let s=compute(&d,&HashMap::new());s[(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap()].clone()}
 #[test]
 fn grid_flow_position_computed_modes_variables_case_and_identity(){
  assert_ne!(Justify::SelfStart,Justify::Start);assert_ne!(Justify::FlexStart,Justify::Start);assert_ne!(Justify::SelfEnd,Justify::End);assert_ne!(Justify::FlexEnd,Justify::End);
  for property in ["justify-items","justify-self"]{for(word,bare,pos)in[("self-start",Justify::SelfStart,JustifyPosition::SelfStart),("self-end",Justify::SelfEnd,JustifyPosition::SelfEnd),("flex-start",Justify::FlexStart,JustifyPosition::FlexStart),("flex-end",Justify::FlexEnd,JustifyPosition::FlexEnd)]{for mode in ["","safe ","unsafe "]{for variable in [false,true]{let value=format!("{mode}{word}").to_ascii_uppercase();let decl=if variable{format!("--side:{value};{property}:var(--side)")}else{format!("{property}:{value}")};let s=target(&decl,"");assert_eq!(if property=="justify-items"{s.justify_items}else{s.justify_self},match mode{"safe "=>Justify::Safe(pos),"unsafe "=>Justify::Unsafe(pos),_=>bare});}}}}
 }
 #[test]
 fn grid_flow_position_css_wide_independent_copies_and_inline_dynamic_rollback(){
  for word in ["inherit","initial","unset","revert"]{for variable in [false,true]{let value=if variable{format!("var(--missing,{word})")}else{word.into()};let s=target(&format!("justify-items:flex-start;justify-self:self-end;justify-items:{value};justify-self:{value}"),"");assert_eq!((s.justify_items,s.justify_self),if word=="inherit"{(Justify::Safe(JustifyPosition::SelfEnd),Justify::Unsafe(JustifyPosition::FlexStart))}else{(Justify::Normal,Justify::Auto)});}}
  let s=target("justify-items:self-end;justify-self:unsafe flex-end","justify-items:flex-start;justify-items:revert-layer;justify-self:self-start;justify-self:revert-layer");assert_eq!((s.justify_items,s.justify_self),(Justify::SelfEnd,Justify::Unsafe(JustifyPosition::FlexEnd)));
  let mut d=crate::html::parse("<div id=target style='justify-items:self-start;justify-self:safe flex-end'></div>");let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let s=compute(&d,&HashMap::new());assert_eq!((s[n].justify_items,s[n].justify_self),(Justify::SelfStart,Justify::Safe(JustifyPosition::FlexEnd)));let crate::html::NodeKind::Element{attrs,..}=&mut d.nodes[n].kind else{unreachable!()};attrs.iter_mut().find(|a|a.name.html_is("style")).unwrap().value="--side:unsafe self-end;justify-items:var(--side);justify-self:flex-start".into();let s=compute(&d,&HashMap::new());assert_eq!((s[n].justify_items,s[n].justify_self),(Justify::Unsafe(JustifyPosition::SelfEnd),Justify::FlexStart));
 }
 #[test]
 fn grid_flow_position_invalid_order_unsupported_baseline_and_invalid_variables(){
  for value in ["self-end safe","safe safe self-end","unsafe flex-end extra","self-start self-end","safe auto","unsafe stretch","safe baseline"]{let s=target(&format!("justify-items:flex-end;justify-self:self-start;justify-items:{value};justify-self:{value}"),"");assert_eq!((s.justify_items,s.justify_self),(Justify::FlexEnd,Justify::SelfStart),"{value}");}
  let s=target("justify-items:self-end;justify-self:flex-start;justify-items:first baseline;justify-self:last baseline","");assert_eq!((s.justify_items,s.justify_self),(Justify::Unavailable,Justify::Unavailable));
  let s=target("justify-items:self-end;justify-self:flex-end;justify-items:var(--missing);justify-self:var(--missing)","");assert_eq!((s.justify_items,s.justify_self),(Justify::Normal,Justify::Auto));
  let s=target("justify-items:self-end;justify-items:safe normal;justify-self:unsafe normal","");assert_eq!(s.justify_items,Justify::SelfEnd);assert_eq!(s.justify_self,Justify::Unsafe(JustifyPosition::Normal));
 }
 #[test]
 fn grid_flow_position_refused_substitution_and_recovery(){
  for property in ["justify-items","justify-self"]{for(work,copies)in[(0,100000),(100000,0)]{let d=Declaration{name:property.into(),value:"var(--missing,safe self-end)".into(),important:false,stylesheet:None};let mut s=Style::default();s.width=Length::Px(37.0);let mut sheet=(Justify::Normal,Justify::Auto);assert!(apply(&mut s,&Style::default(),&d,false,&mut sheet,&custom_properties::Variables::default(),&mut custom_properties::Budget::with_remaining(work,copies)));assert_eq!(if property=="justify-items"{s.justify_items}else{s.justify_self},Justify::Unavailable);assert_eq!(s.width,Length::Px(37.0));assert!(apply(&mut s,&Style::default(),&d,false,&mut sheet,&custom_properties::Variables::default(),&mut custom_properties::Budget::default()));assert_eq!(if property=="justify-items"{s.justify_items}else{s.justify_self},Justify::Safe(JustifyPosition::SelfEnd));}}
 }
}
