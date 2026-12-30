//! Math.random as a page gets it: from the random source of the system.
use super::*;

fn page() -> (Page, Document, Forms) {
    let mut doc = crate::html::parse("<!doctype html><body></body>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
    let result = page.start(&mut doc, &mut forms, &[]);
    assert_eq!(result.errors, 0, "{}", page.report());
    (page, doc, forms)
}

#[test]
fn the_results_of_math_random_in_a_page_spread_evenly_from_zero_to_below_one() {
    let (mut page, mut doc, mut forms) = page();
    // 20,000 values in ten equal parts: each part expects 2,000, and one that
    // is 500 away is more than eleven standard deviations out.
    let result = page.console_eval(&mut doc, &mut forms, r#"
var parts=[0,0,0,0,0,0,0,0,0,0],low=1,high=0,sum=0,repeats=0,last=-1;
for(var i=0;i<20000;i++){
  var value=Math.random();
  if(typeof value!=='number'||!(value>=0&&value<1))throw Error('range '+value);
  parts[Math.floor(value*10)]++;
  if(value<low)low=value;if(value>high)high=value;
  if(value===last)repeats++;
  last=value;sum+=value;
}
for(var part=0;part<10;part++)if(parts[part]<1500||parts[part]>2500)throw Error('part '+part+' holds '+parts[part]);
if(low>0.01||high<0.99)throw Error('ends '+low+' '+high);
if(sum/20000<0.47||sum/20000>0.53)throw Error('mean '+sum/20000);
if(repeats)throw Error('repeats '+repeats);
"#);
    assert_eq!(result.errors, 0, "{}", page.report());
}
