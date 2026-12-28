//! The names of the properties in `element.style`.
//! https://drafts.csswg.org/cssom/#dom-cssstyleproperties-cssfloat
use super::*;

fn run(markup: &str, script: &str) {
    let mut doc = crate::html::parse(markup);
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::for_test();
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    let outcome = page.console_eval(&mut doc, &mut forms, script);
    assert_eq!(outcome.errors, 0, "{}", page.report());
}

#[test]
fn css_float_is_the_property_float() {
    run("<body><p id=a style='float:left;color:red'>1</p>", "
        var element=document.getElementById('a'),style=element.style;
        function is(seen,wanted,what){if(seen!==wanted)throw Error(what+': '+seen+', not '+wanted);}
        is(style.cssFloat,'left','read');is(style.float,'left','by its own name');is('cssFloat' in style,true,'in');
        style.cssFloat='right';is(/^float: ?right; ?color: ?red;?$/.test(element.getAttribute('style')),true,'written');is(style.getPropertyValue('float'),'right','as float');
        style.cssFloat='sideways';is(style.cssFloat,'right','no value');
        style.setProperty('float','left','important');is(style.cssFloat,'left','important');
        style.cssFloat='none';is(style.getPropertyPriority('float'),'','the priority goes');
        style.cssFloat='left';style.cssFloat=undefined;is(style.cssFloat,'left','undefined is a text');style.cssFloat=null;is(style.cssFloat,'','null');is(style.length,1,'gone');
        style.cssFloat='left';style.float='';is(style.cssFloat,'','the other name');
        is(style.getPropertyValue('cssFloat'),'','no name of CSS');style.setProperty('cssFloat','left');is(style.length,1,'not set');is(style.removeProperty('cssFloat'),'','not removed');
        is(style.CssFloat,undefined,'capitals');is(style['css-float'],undefined,'dashes');is('css-float' in style,false,'dashes in');
        var seen=0;for(var name in style)if(name==='cssFloat')seen++;is(seen,1,'listed once');is(Object.keys(style).indexOf('cssFloat'),-1,'inherited');");
}

#[test]
fn every_property_has_the_names_of_the_standard() {
    let names = PROPERTIES.iter().map(|name| format!("'{name}'")).collect::<Vec<_>>().join(",");
    for names in names.split(',').collect::<Vec<_>>().chunks(40) {
        run("<body><p id=a>1</p>", &format!("var names=[{}];{}", names.join(","), "
            var style=document.getElementById('a').style,listed={},wrong=[];
            for(var name in style)listed[name]=(listed[name]||0)+1;
            names.forEach(function(name){
                var camel='',upper=false,i,c;
                for(i=0;i<name.length;i++){c=name[i];if(c==='-')upper=true;else{camel+=upper?c.toUpperCase():c;upper=false;}}
                if(!(name in style)||!(camel in style)||listed[name]!==1||listed[camel]!==1)wrong.push(name+' is not listed');
                style.cssText='';style.setProperty(name,'inherit');var value=style.getPropertyValue(name);
                if(value!=='inherit')wrong.push(name+' is '+value);
                [camel,name].forEach(function(key){
                    if(style[key]!==value)wrong.push(key+' reads '+style[key]);
                    style[key]=null;if(style[key]!==''||style.length!==0)wrong.push(key+' stays after null');
                    style[key]='inherit';if(style.getPropertyValue(name)!==value)wrong.push(key+' does not write');
                });
            });
            if(wrong.length)throw Error(wrong.join('; '));"));
    }
}

#[test]
fn rules_and_unknown_names_are_no_properties() {
    run("<body><p id=a>1</p>", "
        var style=document.getElementById('a').style;
        ['_camel_cased_attribute','camel_cased_attribute','_webkit_cased_attribute','_dashed_attribute','dashed_attribute','no-such-property','noSuchProperty','font-Size','Color','FontSize','-font-size','webkitFontSize','WebkitFontSize','-webkit-font-size'].forEach(function(name){
            if(name in style||style[name]!==undefined)throw Error(name+' is there');
            for(var key in style)if(key===name)throw Error(name+' is listed');
            style[name]='1px';if(style.length!==0||style.cssText!=='')throw Error(name+' is written');});");
}

#[test]
fn all_takes_the_words_that_every_property_has() {
    run("<body><p id=a style='color:red'>1</p>", "
        var style=document.getElementById('a').style;
        function is(seen,wanted,what){if(seen!==wanted)throw Error(what+': '+seen+', not '+wanted);}
        ['unset','initial','inherit','revert','revert-layer','var(--x)'].forEach(function(value){style.all='';style.all=value;is(style.all,value,'word');});
        ['undefined','red','1px','unset unset'].forEach(function(value){style.all=value;is(style.all,'var(--x)',value);});
        style.setProperty('all','none','important');is(style.getPropertyPriority('all'),'','priority');
        style.cssText='color:blue;all:none';is(style.getPropertyValue('all'),'','as text');is(style.color,'blue','the rest');
        style.cssText='all:unset';is(style.all,'unset','as text');");
}
