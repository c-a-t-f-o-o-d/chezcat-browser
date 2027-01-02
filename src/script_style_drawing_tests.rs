//! Properties of drawings in the style object.
//! https://www.w3.org/TR/SVG2/styling.html#PresentationAttributes
use super::*;

const VALUES: &[(&str, &[&str], &str)] = &[
    ("clip-rule", &["evenodd", "nonzero"], "odd"), ("color-interpolation", &["linearRGB", "sRGB"], "rgb"), ("color-interpolation-filters", &["sRGB"], "rgb"),
    ("cx", &["3px", "calc(1px + 2%)", "-4%"], "red"), ("cy", &["3px"], "red"), ("d", &["path(\"M0 0L9 9z\")", "none"], "M0 0"),
    ("fill-opacity", &["0.5", "20%"], "half"), ("fill-rule", &["evenodd"], "odd"), ("flood-color", &["red", "rgb(1 2 3)"], "redd"), ("flood-opacity", &["0.5"], "x"),
    ("lighting-color", &["blue"], "1"), ("marker", &["url(#m)", "none"], "m"), ("marker-end", &["url(\"#m\")"], "m"), ("marker-mid", &["none"], "m"), ("marker-start", &["url(#m)"], "m"),
    ("paint-order", &["stroke fill", "normal"], "stroke stroke"), ("r", &["3px", "5%"], "red"), ("rx", &["3px", "auto"], "red"), ("ry", &["3px"], "red"),
    ("stop-color", &["lime", "currentcolor"], "limee"), ("stop-opacity", &["1"], "x"), ("stroke-dasharray", &["1px 2px", "none", "3, 4"], "red"), ("stroke-dashoffset", &["2px"], "red"),
    ("stroke-linecap", &["round", "square"], "bevel"), ("stroke-linejoin", &["bevel"], "butt"), ("stroke-miterlimit", &["8"], "x"), ("stroke-opacity", &["0.3"], "x"),
    ("stroke-width", &["4px", "4"], "wide"), ("text-anchor", &["middle", "end"], "center"), ("vector-effect", &["non-scaling-stroke"], "x"), ("x", &["3px"], "red"), ("y", &["3px"], "red"),
];

fn page(markup: &str, script: &str) -> Document {
    let mut doc = crate::html::parse(markup);
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
    page.set_geometry(crate::script_geometry::Geometry::new(640, 480, 1.0, &HashMap::new(), HashMap::new(), &crate::fonts::Book::empty()));
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    let result = page.console_eval(&mut doc, &mut forms, &["try{var e=document.getElementById('e'),s=e.style;
function same(found,wanted,what){if(found!==wanted)throw (what||'')+' found '+found+', wanted '+wanted;}\n", script, "\ndocument.title='done';}catch(error){document.title=String(error);}"].concat());
    assert_eq!((result.errors, doc.title.as_str()), (0, "done"), "{}", page.report());
    doc
}

#[test]
fn every_property_of_drawings_can_be_set() {
    let missing: Vec<_> = PROPERTIES.iter().filter(|name| crate::css::supports::of_drawings(name) && !VALUES.iter().any(|(own, ..)| own == *name)).collect();
    assert!(missing.is_empty(), "{missing:?}");
    assert!(PROPERTIES.windows(2).all(|two| two[0].as_bytes() < two[1].as_bytes()));
    for (name, good, bad) in VALUES {
        for value in *good {
            let value = value.replace('"', "\\\"");
            page("<body><svg><path id=e /></svg></body>", &format!(r#"
var name='{name}',value="{value}",bad='{bad}',member=name.replace(/-./g,function(two){{return two[1].toUpperCase();}});
same(CSS.supports(name,value),true,name+' '+value);same(CSS.supports(name,bad),false,name+' '+bad);
var ways=[function(){{s.setProperty(name,value);}},function(){{s[member]=value;}},function(){{s.cssText=name+':'+value+';color:red';}},function(){{e.setAttribute('style',name+':'+value);}}];
for(var way of ways){{
  e.removeAttribute('style');way();same(s.getPropertyValue(name),value,name);same(s[member],value,member);
  s[member]=bad;s.setProperty(name,bad);same(s[member],value,bad);
  s.setProperty(name,value,'important');same(s.getPropertyPriority(name),'important',name);
  same(s.removeProperty(name),value);same(s.getPropertyValue(name),'');same(s.getPropertyPriority(name),'');
}}
s.cssText=name+':'+bad;same(s.length,0,bad);e.setAttribute('style',name+':'+bad);same(s.length,0,bad);same(s[member],'');
same(member in s,true);same(name in s,true);
for(var word of ['inherit','initial','unset','revert-layer','var(--x)']){{s[member]=word;same(s[member],word);}}"#));
        }
    }
}

#[test]
fn a_marker_sets_its_three_parts() {
    page("<body><svg><path id=e /></svg></body>", r#"
s.marker='url(#m)';same(s.markerStart+s.markerMid+s.markerEnd,'url(#m)url(#m)url(#m)');
s.markerMid='none';same(s.marker,'');same(s.markerEnd,'url(#m)');s.markerMid='url(#m)';same(s.marker,'url(#m)');
s.markerStart='';same(s.markerStart,'');same(s.markerEnd,'url(#m)');"#);
}
