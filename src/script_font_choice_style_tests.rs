//! Width, slant and synthesis of fonts and the direction of text in scripts.
use super::*;

fn run(source: &str) {
    let mut doc = crate::html::parse("<!doctype html><style>#parent{font-stretch:condensed;direction:rtl}.wide{font-width:112.5%;font-style:oblique 20deg}</style><body><div id=parent><p id=target>x</p></div><p id=other>x</p></body>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
    page.set_geometry(crate::script_geometry::Geometry::new(640, 480, 1.0, &HashMap::new(), HashMap::new(), &crate::fonts::Book::empty()));
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    let source = format!("var target=document.getElementById('target'),parent=document.getElementById('parent'),other=document.getElementById('other'),s=other.style,c=getComputedStyle(other);
function same(found,wanted,what){{if(found!==wanted)throw what+': '+JSON.stringify(found)+' for '+JSON.stringify(wanted);}}{source}");
    assert_eq!(page.console_eval(&mut doc, &mut forms, &source).errors, 0, "{}", page.report());
}

#[test]
fn font_width_has_its_older_name_too() {
    run(r#"
same(c.fontWidth,'100%','usual');same(c.fontStretch,'100%','usual');same(c.getPropertyValue('FONT-STRETCH'),'100%','name in CSS');
same(getComputedStyle(target).fontStretch,'75%','inherited');
s.fontStretch='Expanded';same(s.fontStretch,'expanded','older');same(s.fontWidth,'expanded','newer');same(c.fontWidth,'125%','computed');
same(s.cssText,'font-width: expanded;','block');same(s.length,1,'length');same(s[0],'font-width','item');
s.fontWidth='62.5%';same(s.fontStretch,'62.5%','percentage');same(c.fontStretch,'62.5%','percentage');
s.fontWidth='-1%';s.fontWidth='wide';s.fontWidth='10px';same(s.fontWidth,'62.5%','values that are not valid');
s.setProperty('font-stretch','condensed','important');same(s.getPropertyPriority('font-width'),'important','priority');
same(s.getPropertyPriority('font-stretch'),'important','priority of the older name');
same(s.removeProperty('font-stretch'),'condensed','removed');same(s.length,0,'empty');same(c.fontWidth,'100%','reset');
other.setAttribute('style','font-stretch:calc(50% + 25%)');same(c.fontWidth,'75%','calculation in markup');same(s[0],'font-width','name in markup');
other.setAttribute('style','--w:75%;font-width:var(--w)');same(s.fontStretch,'var(--w)','variable');same(c.fontWidth,'75%','variable');
other.className='wide';s.cssText='';same(c.fontWidth,'112.5%','rule');
if(!('fontWidth' in s)||!('font-stretch' in s)||!('fontStretch' in c)||!('font-width' in c)||'FontWidth' in s)throw 'names';
"#);
}

#[test]
fn the_font_shorthand_sets_the_width() {
    run(r#"
s.fontWidth='expanded';s.font='italic condensed 20px serif';
same(s.fontWidth,'condensed','part');same(s.fontStretch,'condensed','part');same(c.fontWidth,'75%','computed');same(c.fontStyle,'italic','style');
s.fontSize='10px';same(s.fontWidth,'condensed','kept');
s.fontWidth='';same(c.fontWidth,'100%','removed');same(s.fontStyle,'italic','the others stay');same(s.fontSize,'10px','the others stay');
s.font='20px serif';same(s.fontWidth,'normal','reset');s.fontWidth='expanded';same(c.fontWidth,'125%','after it');
s.setProperty('font','20px serif','important');s.fontWidth='expanded';same(s.fontWidth,'expanded','replaces an important one');same(c.fontWidth,'125%','replaces an important one');
s.font='';same(s.cssText,'','all');
"#);
}

#[test]
fn computed_slants_have_their_angle() {
    run(r#"
for(var pair of [['normal','normal'],['italic','italic'],['oblique','oblique'],['oblique 14deg','oblique'],['oblique 10deg','oblique 10deg'],['oblique -12.5deg','oblique -12.5deg'],['oblique 0.25turn','oblique 90deg'],['oblique 0deg','normal']]){
s.fontStyle=pair[0];same(c.fontStyle,pair[1],pair[0]);same(c.getPropertyValue('font-style'),pair[1],pair[0]);}
s.fontStyle='oblique 100deg';same(c.fontStyle,'normal','an angle that is not valid');
s.cssText='';other.className='wide';same(c.fontStyle,'oblique 20deg','rule');
"#);
}

#[test]
fn font_synthesis_is_read_from_its_parts() {
    run(r#"
same(c.fontSynthesis,'weight style small-caps position','usual');same(c.fontSynthesisStyle,'auto','usual');same(s.fontSynthesis,'','none is set');
s.fontSynthesis='style Weight';same(s.fontSynthesis,'weight style','order of the words');
same([s.fontSynthesisWeight,s.fontSynthesisStyle,s.fontSynthesisSmallCaps,s.fontSynthesisPosition].join(),'auto,auto,none,none','parts');
same(c.fontSynthesis,'weight style','computed');same(c.fontSynthesisPosition,'none','computed');
same(s.cssText,'font-synthesis: weight style;','block');same(s.length,4,'longhands');
s.fontSynthesisWeight='none';same(s.fontSynthesis,'style','one part');same(c.fontSynthesis,'style','one part');same(s.length,4,'longhands');
s.fontSynthesisStyle='oblique-only';same(s.fontSynthesis,'','no word for it');same(c.fontSynthesis,'','no word for it');same(c.fontSynthesisStyle,'oblique-only','no word for it');
same(s.removeProperty('font-synthesis-style'),'oblique-only','removed');same(s.fontSynthesis,'','incomplete');same(s.length,3,'incomplete');same(c.fontSynthesisStyle,'auto','incomplete');
s.fontSynthesis='none';same(s.fontSynthesis,'none','whole');same(c.fontSynthesis,'none','whole');
s.fontSynthesis='weight weight';s.fontSynthesis='auto';s.fontSynthesisWeight='oblique-only';same(s.fontSynthesis,'none','values that are not valid');
s.setProperty('font-synthesis-weight','auto','important');same(s.fontSynthesis,'','mixed priorities');same(s.getPropertyPriority('font-synthesis-weight'),'important','own priority');same(s.getPropertyPriority('font-synthesis'),'','mixed priorities');
s.setProperty('font-synthesis','position','important');same(s.getPropertyPriority('font-synthesis'),'important','whole priority');
s.fontSynthesis='inherit';same(s.fontSynthesisStyle,'inherit','wide');same(s.fontSynthesis,'inherit','wide');
s.fontSynthesis='';same(s.length,0,'removed');
other.setAttribute('style','color:red;--v:none;font-synthesis:var(--v)');same(s.fontSynthesis,'var(--v)','variable');same(s.fontSynthesisWeight,'','variable');same(c.fontSynthesis,'none','variable');
s.fontSynthesisWeight='auto';same(c.fontSynthesis,'weight','after a variable');same(s.color,'red','the others stay');same(s.fontSynthesis,'','after a variable');
other.setAttribute('style','font-synthesis-small-caps:none;font-synthesis:/* all */weight style small-caps position;color:red');same(s.fontSynthesis,'weight style small-caps position','markup');
"#);
}

#[test]
fn direction_and_isolation_are_read_and_set() {
    run(r#"
var t=getComputedStyle(target);
same([c.direction,c.unicodeBidi,c.textAlign].join(),'ltr,normal,start','usual');same([t.direction,t.unicodeBidi,t.textAlign].join(),'rtl,normal,start','inherited');
s.direction='RTL';s.unicodeBidi='isolate-override';s.textAlign='end';
same([s.direction,s.unicodeBidi,s.textAlign].join(),'rtl,isolate-override,end','set');same([c.direction,c.unicodeBidi,c.textAlign].join(),'rtl,isolate-override,end','computed');
s.direction='up';s.unicodeBidi='all';same([s.direction,s.unicodeBidi].join(),'rtl,isolate-override','values that are not valid');
for(var value of ['normal','embed','isolate','bidi-override','plaintext']){s.unicodeBidi=value;same(c.unicodeBidi,value,value);}
same(s.removeProperty('direction'),'rtl','removed');same(c.direction,'ltr','removed');
other.dir='rtl';s.unicodeBidi='';same([c.direction,c.unicodeBidi].join(),'rtl,isolate','attribute');
for(var value of ['left','right','center','start']){s.textAlign=value;same(c.textAlign,value,value);}
s.cssText='direction: ltr; unicode-bidi: embed;';same(s.cssText,'direction: ltr; unicode-bidi: embed;','block');same(c.direction,'ltr','block');
if(!('unicodeBidi' in s)||!('direction' in c)||!('unicode-bidi' in c))throw 'names';
"#);
}

#[test]
fn settings_of_fonts_are_read_and_set() {
    run(r#"
same([c.fontFeatureSettings,c.fontVariationSettings,s.fontFeatureSettings].join(),'normal,normal,','usual');
other.setAttribute('style',"font-feature-settings:'smcp' on, 'liga' off,'smcp' 2;font-variation-settings:'wght' 625.5, 'XHGT' -1");
same(c.fontFeatureSettings,'"liga" 0, "smcp" 2','computed');same(c.getPropertyValue('font-variation-settings'),'"XHGT" -1, "wght" 625.5','computed');same([s[0],s[1],s.length].join(),'font-feature-settings,font-variation-settings,2','names in the block');
s.fontFeatureSettings='smcp';s.fontVariationSettings='wght 1';same(c.fontFeatureSettings+c.fontVariationSettings,'"liga" 0, "smcp" 2"XHGT" -1, "wght" 625.5','values that are not valid');
s.fontLanguageOverride="'SRB '";same([s.fontLanguageOverride,c.fontLanguageOverride,c.getPropertyValue('font-language-override')].join(),'"SRB","SRB","SRB"','language');s.fontLanguageOverride='SRB';same(s.fontLanguageOverride,'"SRB"','kept');
s.font='20px serif';same(c.fontFeatureSettings+c.fontVariationSettings+c.fontLanguageOverride,'normalnormalnormal','reset');
s.fontFeatureSettings='NORMAL';same(s.fontFeatureSettings,'normal','word');same(s.removeProperty('font-feature-settings'),'normal','removed');
other.setAttribute('style','--n:3;font-feature-settings:"Case" var(--n)');same(c.fontFeatureSettings,'"Case" 3','variable');
parent.setAttribute('style','font-feature-settings:"dlig"');same(getComputedStyle(target).fontFeatureSettings,'"dlig"','inherited');
other.removeAttribute('style');s.fontFeatureSettings="'smcp' on,'liga' off";same(s.fontFeatureSettings,'"smcp", "liga" 0','quoted names');same(c.fontFeatureSettings,'"liga" 0, "smcp"','quoted names');
s.setProperty('font-variation-settings','"wght" 625.50','important');same(s.fontVariationSettings+s.getPropertyPriority('font-variation-settings'),'"wght" 625.5important','setProperty');same(c.fontVariationSettings,'"wght" 625.5','setProperty');
same(s.cssText,'font-feature-settings: "smcp", "liga" 0; font-variation-settings: "wght" 625.5 !important;','block');
s.cssText="font-feature-settings:'a;b!' 2;color:red;font-variation-settings:'{@}:' 1";same([c.fontFeatureSettings,c.color,c.fontVariationSettings,s.length].join('|'),'"a;b!" 2|rgb(255, 0, 0)|"{@}:" 1|3','names with signs of CSS');
s.fontFeatureSettings='"url("';same(c.fontFeatureSettings,'"url("','a name that looks like an address');s.fontFeatureSettings="'\\\"bcd' 3";same(c.fontFeatureSettings,'"\\"bcd" 3','an escaped sign');same(c.color,'rgb(255, 0, 0)','the others stay');
var kept=other.getAttribute('style');for(var bad of ["'smc","'smcp\\'","'smcp' 1;color:blue","'smcp'}","'smcp' !important","'smcp' 'liga'","'sm\ncp'","'smcp' url(a)","@'smcp'","'abc'","'a\u000bcd'"]){s.fontFeatureSettings=bad;s.setProperty('font-feature-settings',bad);same(other.getAttribute('style'),kept,'refused '+bad);}
s.fontFeatureSettings='';same(c.fontFeatureSettings+s.length,'normal2','emptied');
s.fontFamily='"One; Two!", serif';same(s.fontFamily,'"One; Two!", serif','a family with signs of CSS');s.fontFamily='"a\u0001b"';same(s.fontFamily,'"One; Two!", serif','a control character');same(c.color,'rgb(255, 0, 0)','the others stay');
if(!('fontFeatureSettings' in s)||!('font-variation-settings' in c))throw 'names';
"#);
}

#[test]
fn variants_are_read_from_their_parts() {
    run(r#"
same([c.fontVariant,c.fontVariantCaps,c.fontKerning].join(),'normal,normal,auto','usual');same(s.fontVariant,'','none is set');
s.fontVariant='Ruby small-caps';same(s.fontVariant,'small-caps ruby','order of the words');same(c.fontVariant,'small-caps ruby','computed');
same([s.fontVariantLigatures,s.fontVariantCaps,s.fontVariantAlternates,s.fontVariantNumeric,s.fontVariantEastAsian,s.fontVariantPosition].join(),'normal,small-caps,normal,normal,ruby,normal','parts');
same(s.cssText,'font-variant: small-caps ruby;','block');same(s.length,6,'longhands');
s.fontVariantNumeric='ordinal lining-nums';same(s.fontVariant,'small-caps lining-nums ordinal ruby','one part');same(c.fontVariantNumeric,'lining-nums ordinal','one part');same(c.getPropertyValue('font-variant-numeric'),'lining-nums ordinal','by its name');
s.fontVariantLigatures='none';same(s.fontVariant,'','no value for it');same(c.fontVariant,'','no value for it');
same(s.removeProperty('font-variant-ligatures'),'none','removed');same(s.fontVariant,'','incomplete');same(s.length,5,'incomplete');
s.fontVariant='none';same(s.fontVariant,'none','whole');same(c.fontVariantLigatures,'none','whole');same(c.fontVariantCaps,'normal','whole');
s.fontVariant='small-caps unicase';s.fontVariantCaps='bold';same(s.fontVariant,'none','values that are not valid');
s.setProperty('font-variant-caps','unicase','important');same(s.fontVariant,'','mixed priorities');same(s.getPropertyPriority('font-variant-caps'),'important','own priority');
s.fontVariant='inherit';s.setProperty('font-variant','inherit','important');same(s.fontVariantCaps,'inherit','wide');same(s.fontVariant,'inherit','wide');
s.fontVariant='';same(s.length,0,'removed');
s.fontVariantAlternates='swash(Flowing)';same(s.fontVariantAlternates,'swash(Flowing)','names have a case');same(c.fontVariantAlternates,'swash(Flowing)','names have a case');
s.cssText='';s.font='small-caps 20px serif';same([s.fontVariant,s.fontVariantCaps,c.fontVariantCaps].join(),'small-caps,small-caps,small-caps','the font shorthand');
s.fontVariantCaps='unicase';same([s.fontVariantCaps,c.fontVariantCaps,s.fontSize].join(),'unicase,unicase,20px','after the font shorthand');
s.font='20px serif';same([s.fontVariantCaps,c.fontVariantCaps].join(),'normal,normal','reset');
s.cssText='';other.setAttribute('style','color:red;--v:unicase;font-variant:var(--v)');same(s.fontVariant,'var(--v)','variable');same(s.fontVariantCaps,'','variable');same(c.fontVariantCaps,'unicase','variable');
s.cssText='';s.fontKerning='None';same([s.fontKerning,c.fontKerning].join(),'none,none','kerning');s.fontKerning='sometimes';same(s.fontKerning,'none','kerning');s.fontVariant='normal';same(c.fontKerning,'none','kerning stays');
if(!('fontVariantEastAsian' in s)||!('font-variant-position' in c)||!('fontKerning' in c))throw 'names';
"#);
}
