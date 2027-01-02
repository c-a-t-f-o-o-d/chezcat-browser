use super::*;

fn page(markup: &str) -> (Document, Forms, Page) {
    let mut doc = crate::html::parse(markup);
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::new();
    page.set_location(&crate::navigation::Location::home());
    page.start(&mut doc, &mut forms, &[]);
    (doc, forms, page)
}

fn run(markup: &str, source: &str) {
    let (mut doc, mut forms, mut page) = page(markup);
    let help = "var p=document.getElementById('p'),style=p.style;function is(a,b,what){if(a!==b)throw what+': '+String(a)+' instead of '+String(b);}";
    let outcome = page.console_eval(&mut doc, &mut forms, &format!("{help}{source}"));
    assert_eq!(outcome.errors, 0, "{}", page.report());
}

/// A property, a value that is set first, values of its grammar and others.
const VALUES: &str = r##"var list=[
['vertical-align','sub',['baseline','super','text-top','text-bottom','middle','top','bottom','3px','-20%','0','calc(1px + 2%)','inherit','revert','var(--a)','MIDDLE'],['3','red','auto','middle middle','1px 2px','1s','calc(1px + 1s)','none']],
['dominant-baseline','middle',['auto','hanging','text-top','CENTRAL','text-before-edge','inherit','var(--a)'],['baseline','sub','3px','middle central','use-script']],
['fill','#010203',['red','none','currentcolor','rgb(0 0 0 / 50%)','url(#a)','url("#a")','url(#a) none','url(#a) rgb(1, 2, 3)','URL(#a) red','context-fill','context-stroke','unset','revert-layer','var(--a)'],['red blue','3','1px','auto','url(#a) 1','url(#a) red blue','url(a.svg#b)','url(https://example.test/#a)','url(#)','url("#a\\")','none none']],
['stroke','#010203',['blue','none','url(#a) blue'],['blue 1px','1px','solid']],
['background','red',['none','blue','rgb(0 0 0 / 50%)','url(a.png) no-repeat','url(a.png), url(b.png) blue','linear-gradient(red, blue)','center / cover url(a.png)','inherit','revert','var(--a) b'],['nonsense','red blue','red, url(a.png)','3','1px 2px 3px 4px 5px','cover','url(a b)','inherit inherit']],
['text-decoration','underline',['none','line-through','underline wavy red 2px','underline overline','rgb(0 0 0 / 50%) underline','inherit','var(--a) b'],['nonsense','underline underline','none underline','red blue','1px 2px','3']],
['text-decoration-line','underline',['none','overline','underline line-through','revert'],['nonsense','red','none underline','underline underline','underline wavy']],
['white-space','pre',['nowrap','revert','REVERT-LAYER'],['nonsense','revert revert']],
['tab-size','4',['8','2px','revert'],['nonsense','1 2']],
['grid-column','1 / 3',['2','span 2','auto / span 3','inherit','var(--a)'],['nonsense 7','1px 2px 3px','%%','1 / 2 / 3','0']],
['grid-column-start','2',['auto','span 3','-1','unset'],['1px','2 / 3','%%']],
['math-depth','1',['auto-add','add(2)','-3','inherit','var(--a)'],['1px','add(x)','%%','auto-add 2']],
['math-style','compact',['normal','initial'],['1','%%','normal compact']],
['math-shift','compact',['normal','revert'],['auto','%%']],
['font','15px Arial',['italic 700 20px/2 Arial, serif','inherit','var(--a) Arial'],['nonsense','15px','%%']],
['opacity','0.5',['1','calc(0.5)','revert'],['calc(1px + 1%)','calc(1px)','calc(1px + 1s)','1px']],
['background-image','none',['url("a.png")','revert','revert-layer'],['red','revert url(a.png)']]];"##;

#[test]
fn a_value_that_is_not_valid_changes_nothing() {
    run("<body><p id=p>", &(VALUES.to_owned() + r#"
list.forEach(function(row){
    var name=row[0],member=name.replace(/-(.)/g,function(all,letter){return letter.toUpperCase();});
    row[2].forEach(function(value){
        p.removeAttribute('style');style.setProperty(name,value);
        if(style.length<1||style.getPropertyValue(name).toLowerCase()!==value.toLowerCase())throw name+' takes '+value+' and has '+style.getPropertyValue(name);
        p.removeAttribute('style');style.cssText=name+':'+value;if(style.length<1)throw 'cssText takes '+name+':'+value;
        if(p.getAttribute('style')===null)throw 'the attribute has '+value;
    });
    row[3].forEach(function(value){
        p.removeAttribute('style');style.setProperty(name,row[1]);
        var before=p.getAttribute('style'),length=style.length;
        style.setProperty(name,value);style[member]=value;style.setProperty(name,value,'important');
        is(p.getAttribute('style'),before,name+' refuses '+value);is(style.length,length,'the length with '+value);
        style.cssText=name+':'+row[1]+';'+name+':'+value;is(style.length,length,'the length of cssText with '+value);
        is(style.getPropertyValue(name),row[1],'cssText leaves out '+value);
    });
});
"#));
}

#[test]
fn a_style_attribute_is_read_without_its_invalid_values() {
    run("<body><p id=p>", &(VALUES.to_owned() + r#"
list.forEach(function(row){row[3].forEach(function(value){
    var source=row[0]+':'+row[1]+';'+row[0]+':'+value+' !important';p.setAttribute('style',source);
    is(style.getPropertyValue(row[0]),row[1],row[0]+' without '+value);if(row[0]!=='white-space')is(style.getPropertyPriority(row[0]),'','the priority without '+value);is(p.getAttribute('style'),source,'the text stays');
    p.setAttribute('style',row[0]+':'+value);is(style.getPropertyValue(row[0]),'',row[0]+' alone with '+value);is(style.length,0,'nothing is listed with '+row[0]+':'+value);
});});
p.setAttribute('style','color:red;fill:red blue;stroke:blue !important;vertical-align:3');
is(style.length,2,'two are left');is(style[0]+' '+style[1],'color stroke','their names');is(style.getPropertyPriority('stroke'),'important','a valid one has its priority');
style.fill='green';is(style.fill,'green','a valid value counts');is(style.length,3,'three');
"#));
}

#[test]
fn values_have_comments_escapes_and_an_open_end() {
    run("<body><p id=p>", r#"
style.verticalAlign='/**/mid\\64le/**/';is(style.verticalAlign,'middle','escape');style.fill='url(#a';is(style.fill,'url(#a)','open end');
style.fill=' red ';is(style.fill,'red','spaces');style.fill='';is(style.fill,'','removed');is(style.length,3,'the other one stays');
p.setAttribute('style','fill:r\\65 d;vertical-align:/**/top');is(style.length,4,'both are read');
"#);
}

/// No property has these values. Only names of fonts are free text.
#[test]
fn no_property_takes_a_value_that_none_has() {
    let names: Vec<String> = script_inline_style::PROPERTIES.iter().map(|name| format!("'{name}'")).collect();
    run("<body><p id=p>", &format!("var names=[{}],taken=[];", names.join(",")).chars().chain(r#"
names.forEach(function(name){['%%','1px 2px 3px 4px 5px 6px','nonsense 7','1px,,2px'].forEach(function(value){
    // Every name is one of a counter.
    if(name.indexOf('counter-')===0&&value==='nonsense 7')return;
    // Six lengths are six columns.
    if(name==='grid-template-columns'&&value[0]==='1'&&value[3]===' ')return;
    // They are also six lengths of dashes and gaps.
    if(name==='stroke-dasharray'&&value[0]==='1'&&value[3]===' ')return;
    p.removeAttribute('style');style.setProperty(name,value);
    if(style.length||p.getAttribute('style'))taken.push(name+': '+value);
    p.setAttribute('style',name+':'+value);if(style.length||style.getPropertyValue(name))taken.push('attribute '+name+': '+value);
})});
if(taken.length)throw taken.length+' taken: '+taken.join('; ');"#.chars()).collect::<String>());
}
