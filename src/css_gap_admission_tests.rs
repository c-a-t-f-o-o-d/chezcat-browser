use super::*;
#[test]
fn gap_admission_css_text_rejects_none_without_losing_valid_longhands(){
 let(mut work,mut copies)=(100_000,100_000);let mut meter=CssBudget::new(&mut work,&mut copies);
 let declarations=inline_text_declarations("row-gap:12px;row-gap:none;column-gap:15px;column-gap:none;gap:-1px",&["column-gap","gap","row-gap"],&mut meter).unwrap();
 assert_eq!(declarations,vec![("row-gap".to_owned(),"12px".to_owned(),false),("column-gap".to_owned(),"15px".to_owned(),false)]);
}
#[test]
fn gap_admission_shared_grammar_keeps_existing_layout_and_normal_defaults(){
 for (tail,expected) in [("",[Length::Px(12.0),Length::Px(15.0)]),("row-gap:normal",[Length::Px(0.0),Length::Px(15.0)])]{
  let doc=crate::html::parse(&format!("<style>#target{{gap:5px 7px;row-gap:12px;column-gap:15px;row-gap:none;column-gap:none;{tail}}}</style><div id=target></div>"));let node=(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("target")).unwrap();let styles=compute(&doc,&HashMap::new());assert_eq!(styles[node].gap,expected);
 }
}
