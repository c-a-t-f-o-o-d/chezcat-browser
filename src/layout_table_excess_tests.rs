use super::*;

fn page(cells:&str,extra:&str)->(Document,Layout){
    let d=crate::html::parse(&format!("<style>html,body{{margin:0}}table,.table{{display:table;width:400px;border-spacing:0;padding:0;border:0}}td,.cell{{display:table-cell;padding:0;border:0;margin:0;font-size:16px;line-height:20px}}.row{{display:table-row}}{extra}</style><table id=t><tr>{cells}</tr></table>"));
    let p=build_viewport(&d,800,600,1.0,&HashMap::new(),&HashMap::new());(d,p)
}
fn rect(d:&Document,p:&Layout,id:&str)->BorderRect{let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(id)).unwrap();p.border_rects[n].unwrap()}

#[test]
fn table_auto_excess_keeps_specified_label_and_grows_auto_content(){
    let(d,p)=page("<td id=a style='width:100px'>Label</td><td id=b>Content</td>","");
    println!("auto excess observed specified={:?} automatic={:?}",rect(&d,&p,"a"),rect(&d,&p,"b"));
    assert_eq!(rect(&d,&p,"a").width,100);assert_eq!(rect(&d,&p,"b").width,300);
}
#[test]
fn table_auto_excess_positive_widths_use_proportional_denominator(){
    for fixed in [false,true]{
        let cells=if fixed{"<td id=a style='width:100px'>A</td><td id=b style='width:300px'>BBB</td>"}else{"<td id=a>A</td><td id=b>AAA</td>"};
        let(d,p)=page(cells,"table{width:600px}");let a=rect(&d,&p,"a");let b=rect(&d,&p,"b");
        println!("proportional fixed={fixed} a={a:?} b={b:?}");assert_eq!(a.width+b.width,600);assert!((b.width-3*a.width).abs()<=3);
    }
}
#[test]
fn table_auto_excess_empty_automatic_column_precedes_constrained(){
    let(d,p)=page("<td id=a style='width:100px'>Label</td><td id=b></td>","");
    assert_eq!(rect(&d,&p,"a").width,100);assert_eq!(rect(&d,&p,"b").width,300);
}
#[test]
fn table_auto_excess_percentage_fallback_keeps_relative_weights(){
    let(d,p)=page("<td id=a style='width:10%'></td><td id=b style='width:30%'></td>","");
    let a=rect(&d,&p,"a");let b=rect(&d,&p,"b");println!("percentage excess a={a:?} b={b:?}");
    assert_eq!(a.width+b.width,400);assert!((b.width-3*a.width).abs()<=3);
}
#[test]
fn table_auto_excess_zero_hidden_and_nested_css_tables_keep_scope(){
    let(d,p)=page("<td id=a style='width:0'></td><td id=b style='width:0'></td><td style='display:none;width:900px'>Hidden</td>","");
    assert_eq!(rect(&d,&p,"a").width,200);assert_eq!(rect(&d,&p,"b").width,200);
    let d=crate::html::parse("<style>.table{display:table;width:400px;border-spacing:0;padding:0;border:0}.row{display:table-row}.cell{display:table-cell;padding:0;border:0;margin:0}.inner{width:100px}</style><div class=table id=t><div class=row><div class=cell id=a style='width:200px'><div class='table inner' id=inner><div class=row><div class=cell id=inside></div></div></div></div><div class=cell id=b style='width:200px'></div></div></div>");
    let p=build_viewport(&d,800,600,1.0,&HashMap::new(),&HashMap::new());
    assert_eq!(rect(&d,&p,"a").width,200);assert_eq!(rect(&d,&p,"b").width,200);assert_eq!(rect(&d,&p,"inner").width,100);assert_eq!(rect(&d,&p,"inside").width,100);
}
