use super::*;

struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { Err("Unexpected native read".into()) }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { Err("Unexpected native write".into()) }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { Err("Unexpected native call".into()) }
}
fn succeeds(source: &str) {
    assert_eq!(Runtime::for_test().execute(source, &mut NoHost).unwrap().to_text(), "ok");
}

#[test]
fn utf16_classic_regexp_call_accepts_a_quoted_range_and_returns_an_exact_half() {
    succeeds(r#"
var mark=RegExp("^[^\ud918\ud919]*[\ud918-\ud919]");
var result=mark.exec("ab\ud919\udc21");
if(!result || result.index!==0 || result[0].length!==3 ||
   result[0].charCodeAt(2)!==0xd919 || mark.exec("abc")!==null)throw 'classic range';
'ok';
"#);
}

#[test]
fn utf16_regexp_constructor_independent_class_units_preserve_ranges_and_last_index() {
    succeeds(r#"
var part='\uda80\uda83-\udab8\udabb-\udbff';
var actual=new RegExp('['+part+']','g');
var escaped=new RegExp('[\\uda80\\uda83-\\udab8\\udabb-\\udbff]','g');
for(var r of [actual,escaped]){
 if(!r.test('\uda83\udc00')||r.lastIndex!==1)throw 'positive high unit';
 r.lastIndex=0;
 if(r.test('\udab9\udc00')||r.lastIndex!==0)throw 'excluded high unit';
 r.lastIndex=0;
 if(!r.test('\uda80')||r.lastIndex!==1)throw 'adjacent singleton';
 r.lastIndex=0;
 if(!r.test('\udbff')||r.lastIndex!==1)throw 'upper range';
}
'ok';
"#);
}

#[test]
fn utf16_regexp_exec_real_capture_input_named_groups_and_sticky_positions() {
    succeeds(r#"
var input='a\uda83\udc00b',r=new RegExp('(?<unit>[\uda83-\udab8])','gy');
r.lastIndex=1;var m=r.exec(input);
if(m.index!==1||m[0].length!==1||m[0].charCodeAt(0)!==55939||m[1]!==m[0]||m.groups.unit!==m[0])throw 'capture unit';
if(m.input!==input||m.input.length!==4||r.lastIndex!==2)throw 'real input and end';
if(r.exec(input)!==null||r.lastIndex!==0)throw 'sticky failure reset';
var low=new RegExp('(\udc00)','g'),n=low.exec(input);
if(n.index!==2||n[1].charCodeAt(0)!==56320||low.lastIndex!==3)throw 'low capture';
var pair=/../.exec('\uda83\udc00');
if(pair[0]!=='\uda83\udc00'||pair[0].length!==2)throw 'paired canonical capture';
var empty=new RegExp('','g');empty.lastIndex=1;var e=empty.exec('\uda83');
if(e.index!==1||e[0]!==''||empty.lastIndex!==1)throw 'empty exec does not advance';
'ok';
"#);
}

#[test]
fn utf16_regexp_source_clone_and_to_string_preserve_actual_units() {
    succeeds(r#"
var source='[\uda80\uda83-\udab8\udabb-\udbff]',r=new RegExp(source,'g');
if(r.source!==source||r.source.charCodeAt(1)!==55936)throw 'raw source';
var clone=new RegExp(r);
if(clone===r||clone.source!==source||clone.flags!=='g'||!clone.test('\uda83'))throw 'clone';
if(RegExp(r)!==r||r.toString()!=='/'+source+'/g')throw 'identity or serialization';
var escaped=new RegExp('/\uda80\n');
if(escaped.source!=='\\/\uda80\\n'||escaped.toString()!=='/\\/\uda80\\n/')throw 'source escaping';
'ok';
"#);
}

#[test]
fn utf16_regexp_match_search_return_actual_units_and_convert_before_state() {
    succeeds(r#"
var text='x\uda80\uda83',r=new RegExp('[\uda80\uda83]','g');
var matches=text.match(r);
if(matches.length!==2||matches[0].charCodeAt(0)!==55936||matches[1].charCodeAt(0)!==55939||r.lastIndex!==0)throw 'global units';
if(text.search(new RegExp('\uda83'))!==2)throw 'unit search';
var scalar='\uda83\udc00'.match(/./g);
if(scalar.length!==2||scalar[0].charCodeAt(0)!==55939||scalar[1].charCodeAt(0)!==56320)throw 'scalar halves';
var count=0,live=new RegExp('\uda83','g'),value={toString:function(){count++;live.lastIndex=1;return 'x\uda83';}};
var found=live.exec(value);
if(count!==1||found.index!==1||found[0].charCodeAt(0)!==55939||live.lastIndex!==2)throw 'conversion before state';
'ok';
"#);
}

#[test]
fn legacy_regexp_class_escape_range_uses_both_atoms_and_literal_hyphen() {
    succeeds(r#"
var patterns = [/^[\d-\s]$/, new RegExp('^[\\d-\\s]$'),
                /^[\d-q]$/, new RegExp('^[q-\\d]$')];
for (var i = 0; i < patterns.length; i++) {
    var re = patterns[i];
    if (!re.test('-') || !re.test('5') || re.test('!') ||
        re.test(' ') !== (i < 2) || re.test('q') !== (i >= 2))
        throw 'legacy character class ' + i;
}
if (/^[^\d-\s]$/.test('-') || !/^[a-c]$/.test('b'))
    throw 'class controls';
var error;
try { new RegExp('[c-a]'); } catch (e) { error = e; }
if (!(error instanceof SyntaxError)) throw 'descending range';
'ok';
"#);
}

#[test]
fn unicode_regexp_bmp_classes_keep_utf16_positions_and_surrogate_boundaries() {
    succeeds(r#"
var re = /(?:[\u0400-\u040f]\u00b7)*[\u0410-\u042f][\u0430-\u044f]*/gu;
var text = '😀\u0400\u00b7\u0410\u0430😀\u0411';
re.lastIndex = 1;
var found = re.exec(text);
if (!re.unicode || re.flags !== 'gu' || found.index !== 2 ||
    found[0] !== '\u0400\u00b7\u0410\u0430' || re.lastIndex !== 6 ||
    re.exec(text).index !== 8 || re.exec(text) !== null || re.lastIndex !== 0)
    throw 'Unicode search positions';
var sticky = new RegExp('(?:)', 'uy');
sticky.lastIndex = 1;
if (sticky.exec('😀').index !== 0 || sticky.lastIndex !== 0)
    throw 'sticky inside a surrogate pair';
if ('😀x'.match(/(?:)/gu).length !== 3 ||
    '😀x'.replace(/(?:)/gu, '-') !== '-😀-x-' ||
    '😀x'.split(/(?:)/u).join('|') !== '😀|x')
    throw 'zero-width Unicode progress';
'ok';
"#);
}

#[test]
fn unicode_regexp_supplementary_ranges_consume_whole_code_points() {
    succeeds(r#"
var re = /([A\u{1f680}-\u{1f683}]+)A$/u;
var found = re.exec('!🚀A🚂A');
if (found.index !== 1 || found[1] !== '🚀A🚂' || found[0].length !== 6)
    throw 'mixed-width repetition or backtracking';
var sticky = new RegExp('[\\u{1f680}-\\u{1f683}]', 'uy');
sticky.lastIndex = 1;
if (sticky.exec('🚀').index !== 0 || sticky.lastIndex !== 2 || sticky.test('x'))
    throw 'supplementary sticky match';
if (!/\u{000041}/u.test('A') || !/🚀/u.test('🚀') || /[\u{1f680}-\u{1f683}]/u.test('😀'))
    throw 'supplementary literals or endpoints';
for (var invalid of ['\\u{}', '\\u{110000}', '\\u{1z}', '\\u{12']) {
    var error = null;
    try { new RegExp(invalid, 'u'); } catch (e) { error = e; }
    if (!(error instanceof SyntaxError)) throw 'invalid braced escape';
}
'ok';
"#);
}

#[test]
fn utf16_regexp_genuine_class_escape_and_flag_errors_remain_syntax_errors() {
    succeeds(r#"
var errors=0;
for(var pattern of ['[\udab8-\uda83]','[\\u12xz]','[\\x0z]','[\\c1]']){
 try{new RegExp(pattern);}catch(e){if(e instanceof SyntaxError)errors++;else throw e;}
}
for(var flags of ['gg','q','\uda80']){
 try{new RegExp('\uda80',flags);}catch(e){if(e instanceof SyntaxError)errors++;else throw e;}
}
if(errors!==7||!new RegExp('[\uda83-\udab8]').test('\uda83'))throw 'syntax controls';
'ok';
"#);
}

#[test]
fn utf16_regexp_raw_compilation_limits_remain_fatal_and_do_not_publish_regex() {
    let mut runtime = Runtime::for_test();
    runtime.execute("var pattern='[\\uda80]',finished=false;", &mut NoHost).unwrap();
    let retained = runtime.retained_regexp;
    runtime.regexp_work = 0;
    let error = runtime.execute("try{new RegExp(pattern);}catch(e){finished=true;}finally{finished=true;}", &mut NoHost).unwrap_err();
    assert!(error.contains("Regular-expression work limit"), "{error}");
    assert_eq!(runtime.retained_regexp, retained);
    assert_eq!(runtime.regexp_work, 0);
    runtime.begin_job();
    assert_eq!(runtime.execute("!finished&&new RegExp(pattern).test('\\uda80');", &mut NoHost).unwrap().to_text(), "true");
}

#[test]
fn utf16_regexp_scalar_result_input_keeps_the_original_copy_budget() {
    let text = "x".repeat(4096);
    for (method, pattern, input_charges) in [("exec", "/x/g", 7), ("match", "/x/", 4)] {
        let mut runtime = Runtime::for_test();
        let expression = runtime.execute(pattern, &mut NoHost).unwrap();
        let Value::Object(regex) = expression else { panic!("expected RegExp") };
        runtime.begin_job();
        // Three lengths for matching input and one for the retained property.
        // RegExp.exec additionally snapshots its argument before conversion.
        // Its checked UTF-16 staging adds two bytes per scalar code unit;
        // moving the original input into the result still adds no copy.
        runtime.copy_bytes = text.len() * input_charges + 128;
        let value = if method == "exec" {
            runtime.regexp_method(regex, method, &[Value::String(text.clone())], &mut NoHost)
        } else {
            runtime.regexp_string_method(&text, method, &[expression], &mut NoHost)
        }.unwrap();
        let Value::Object(result) = value else { panic!("expected a match result") };
        runtime.begin_job();
        assert!(matches!(runtime.own_property(result, "input").unwrap(), Value::String(input) if input == text));
        assert!(matches!(runtime.own_property(result, "0").unwrap(), Value::String(first) if first == "x"));
        assert!(matches!(runtime.own_property(regex, "lastIndex").unwrap(), Value::Number(last)
            if last == (if method == "exec" { 1.0 } else { 0.0 })));
    }
}

#[test]
fn unicode_character_sets_native_exec_keeps_exact_units_and_sticky_offsets() {
    succeeds(r#"
var text='😀A\ud800\n🚀', re=/./gu, found=re.exec(text);
if(found[0]!=='😀'||found.index!==0||re.lastIndex!==2)throw 'paired dot';
found=re.exec(text);if(found[0]!=='A'||found.index!==2||re.lastIndex!==3)throw 'BMP dot';
found=re.exec(text);if(found[0].length!==1||found[0].charCodeAt(0)!==0xd800||re.lastIndex!==4)throw 'unpaired dot';
found=re.exec(text);if(found[0]!=='🚀'||found.index!==5||re.lastIndex!==7)throw 'skip newline';
if(re.exec(text)!==null||re.lastIndex!==0)throw 'end reset';
var sticky=new RegExp('[^!]','uy');sticky.lastIndex=1;
if(sticky.exec('😀')[0]!=='😀'||sticky.lastIndex!==2)throw 'interior sticky';
sticky.lastIndex=2;if(sticky.exec('😀')!==null||sticky.lastIndex!==0)throw 'sticky end';
if(!/^.$/su.test('\n')||/^.$/u.test('\u2029')||!/^.$/su.test('\u2029'))throw 'dotAll';
'ok';
"#);
}

#[test]
fn unicode_character_sets_native_string_consumers_keep_captures_and_progress() {
    succeeds(r#"
var text='😀A🚀', list=text.match(/\D/gu);
if(list.length!==3||list[0]!=='😀'||list[2]!=='🚀')throw 'global match';
if(text.search(/[^A]/u)!==0||'A😀'.search(/\W/u)!==1)throw 'search offsets';
if(text.replace(/([^!]+?)A/u,'<$1>')!=='<😀>🚀')throw 'capture replacement';
var seen='';var result=text.replace(/./gu,function(value,index,input){
 seen=seen+index+':'+value.length+';';if(input!==text)throw 'real input';return '['+value+']';
});
if(seen!=='0:2;2:1;3:2;'||result!=='[😀][A][🚀]')throw 'callback units and offsets';
if('a😀b🚀c'.split(/\W/u).join('|')!=='a|b|c')throw 'split code points';
if('😀A'.match(/[^!]*?/gu).length!==3||'😀A'.replace(/[^!]*?/gu,'-')!=='-😀-A-')throw 'empty progress';
if(!/^[^\D]+$/u.test('59')||/^[^\D]+$/u.test('😀')||!/^\W+$/u.test('😀🚀'))throw 'complement union';
'ok';
"#);
}

#[test]
fn unicode_surrogate_pattern_native_source_captures_and_consumers_are_exact() {
    succeeds(r#"
var raw=new RegExp('\ud800','gu'), escaped=new RegExp('\\uD800','gu');
if(raw.source!=='\ud800'||raw.toString()!=='/\ud800/gu')throw 'raw source';
for(var re of [raw,escaped]){
 var m=re.exec('😀\ud800x');if(m.index!==2||m[0].charCodeAt(0)!==0xd800||re.lastIndex!==3)throw 'lone match';
 re.lastIndex=0;if(re.test('😀'))throw 'paired input excluded';
}
var pair=/\uD83D\uDE00+/u, found=pair.exec('x😀😀');
if(found.index!==1||found[0].length!==4)throw 'pair quantifier';
if('😀\ud800😀'.replace(/\ud800/u,'-')!=='😀-😀')throw 'exact replacement';

if('😀\ud800'.search(/\ud800/u)!==2)throw 'search offset';
'ok';
"#);
}

#[test]
fn unicode_surrogate_pattern_native_classes_and_mixed_escapes_keep_grammar() {
    succeeds(r#"
if(!/^[\uD83D\uDE00-\uD83D\uDE03]+$/u.test('😀😃')||/^[\uD83D\uDE00-\uD83D\uDE03]+$/u.test('🚀'))throw 'paired range';
if(!/^[^\uD800-\uDFFF]+$/u.test('😀')||/^[^\uD800-\uDFFF]+$/u.test('\ud800'))throw 'surrogate range complement';
if(/\uD83D+/u.test('😀')||/\u{d83d}\u{de00}/u.test('😀')||/\uD83D\u{de00}/u.test('😀'))throw 'separate atoms';
var rawHigh='\ud83d',rawLow='\ude00';
if(new RegExp(rawHigh+'\\uDE00','u').test('😀')||new RegExp('\\uD83D'+rawLow,'u').test('😀'))throw 'raw escaped distinction';
if(!new RegExp(rawHigh+rawLow,'u').test('😀'))throw 'raw pair';
var error=null;try{new RegExp('[\\uDFFF-\\uD800]','u');}catch(e){error=e;}
if(!(error instanceof SyntaxError)||!/^\ud800$/u.test('\ud800'))throw 'syntax then recovery';
'ok';
"#);
}

#[test]
fn unicode_surrogate_pattern_split_backend_preserves_exact_units_and_native_recovery() {
    let mut runtime=Runtime::for_test();
    assert_eq!(runtime.execute(r"'a\ud800b'.split(/\ud800/u).join('|')",&mut NoHost).unwrap().to_text(),"a|b");
    assert_eq!(runtime.execute(r"/^\ud800$/u.test('\ud800') ? 'ok' : 'bad'",&mut NoHost).unwrap().to_text(),"ok");
}

#[test]
fn unicode_group_reference_native_results_named_captures_and_consumers_keep_offsets() {
    succeeds(r#"
var re=/(?<x>.)\k<x>/gu, found=re.exec('!😀😀');
if(found.index!==1||found[0]!=='😀😀'||found[1]!=='😀'||found.groups.x!=='😀'||found.input!=='!😀😀'||re.lastIndex!==5)throw 'exact named result';
if(re.exec('!😀😀')!==null||re.lastIndex!==0)throw 'global reset';
if('x😀A'.replace(/(?<=(.))A/u,'<$1>')!=='x😀<😀>')throw 'lookbehind replacement';
var pieces='😀😀!'.split(/(?<x>.)\k<x>/u);if(pieces.length!==3||pieces[0]!==''||pieces[1]!=='😀'||pieces[2]!=='!')throw 'captured split';
if('😀A'.search(/(?<=😀)A/u)!==2||'😀A'.match(/(?!😀)./u)[0]!=='A')throw 'assertion consumers';
var clone=new RegExp(re);if(clone.source!==re.source||clone.flags!=='gu'||!clone.unicode)throw 'clone metadata';
'ok';
"#);
}

#[test]
fn unicode_group_reference_native_errors_boundaries_and_fresh_state_are_preserved() {
    succeeds(r#"
for(var pattern of ['(?=a)*','(a)\\2','\\01','[\\1]','(?<x>a)\\k<y>']){
 var error=null;try{new RegExp(pattern,'u');}catch(e){error=e;}
 if(!(error instanceof SyntaxError))throw 'Unicode grammar syntax';
}
if(/(\ud800)\1/u.test('\ud800\ud800\udc00')||/(?<=\1(\udc00))A/u.test('\ud800\udc00\udc00A'))throw 'reference pair boundaries';
if(!/(\ud800)\1/u.test('\ud800\ud800')||!/(?<=\1(\udc00))A/u.test('\udc00\udc00A'))throw 'isolated reference recovery';
if(!/^\1(.)$/u.test('😀')||!/^(a|(b))\2c$/u.test('ac'))throw 'forward unmatched';
'ok';
"#);
}

#[test]
fn unicode_set_algebra_native_metadata_and_consumers_keep_code_points() {
    succeeds(r#"
var re=/[[a-z]--[aeiou]]+/gv;
if(!re.unicodeSets||re.unicode||re.flags!=='gv'||re.toString()!=='/[[a-z]--[aeiou]]+/gv')throw 'v metadata';
var m=re.exec('aBcdef');if(m.index!==2||m[0]!=='cd'||re.lastIndex!==4)throw 'v match';
var copy=new RegExp(re);if(!copy.unicodeSets||copy.unicode||copy.source!==re.source)throw 'v clone';
if('😀A'.split(/(?:)/v).join('|')!=='😀|A'||'😀'.replace(/(?:)/gv,'!')!=='!😀!')throw 'v empty progress';
if('😀A'.match(/(?:)/gv).length!==3)throw 'v global progress';
if('😀A'.search(/[[😀A]&&[^😀]]/v)!==2)throw 'v search';
var lone=new RegExp('[[\\ud800]--[a]]','v');if(!lone.test('\ud800')||lone.test('😀'))throw 'v lone units';
if(!/(?<x>[[😀A]--[A]])\k<x>/v.test('😀😀'))throw 'v shared groups';
'ok';
"#);
}

#[test]
fn unicode_set_algebra_native_invalid_syntax_and_fresh_recovery_are_exact() {
    succeeds(r#"
for(var pair of [['a','uv'],['a','vu'],['a','vv'],['[a&&b--c]','v'],['[a-z&&b]','v'],['[a-]','v'],['[!!]','v']]){
 var error=null;try{new RegExp(pair[0],pair[1]);}catch(e){error=e;}if(!(error instanceof SyntaxError))throw 'v syntax';
}
if(!/[a&&b]/u.test('&')||!/^[[a-z]&&[^aeiou]]$/v.test('b')||/^[[a-z]&&[^aeiou]]$/v.test('a'))throw 'fresh v grammar';
'ok';
"#);
}

#[test]
fn unicode_string_set_native_captures_consumers_and_progress_are_exact() {
    succeeds(r#"
var re=/(?<x>[\q{😀|😀A}])/gv, m=re.exec('!😀A');
if(m.index!==1||m[0]!=='😀A'||m.groups.x!=='😀A'||re.lastIndex!==4||!re.unicodeSets||re.unicode)throw 'q native result';
if('😀A!'.replace(/([\q{😀|😀A}])/v,'<$1>')!=='<😀A>!')throw 'q replace';
var pieces='x😀Ay'.split(/([\q{😀A}])/v);if(pieces.length!==3||pieces[0]!=='x'||pieces[1]!=='😀A'||pieces[2]!=='y')throw 'q split';
if('!😀A'.search(/[\q{😀A}]/v)!==1||'😀'.match(/[\q{}]/gv).length!==2)throw 'q search empty progress';
if('😀A'.split(/[\q{}]/v).join('|')!=='😀|A')throw 'q empty split';
if(!/(?<=([\q{😀|😀A}]))!/v.test('😀A!')||!/^([\q{😀A}])\1$/v.test('😀A😀A'))throw 'q shared assertion reference';
'ok';
"#);
}

#[test]
fn unicode_string_set_native_syntax_and_algebra_preserve_fresh_execution() {
    succeeds(r#"
for(var pattern of ['[^\\q{ab}]','[^\\q{}]','[^\\q{ab}--\\q{ab}]','[\\q{a}-z]','[\\q{a-b}]','[\\q{\\d}]']){
 var error=null;try{new RegExp(pattern,'v');}catch(e){error=e;}if(!(error instanceof SyntaxError))throw 'q syntax';
}
if(!/^[[\q{ab|a|}]--[\q{ab}]]$/v.test('a')||!/^[[\q{ab|a|}]--[\q{ab}]]$/v.test('')||/^[[\q{ab|a|}]--[\q{ab}]]$/v.test('ab'))throw 'q subtraction';
if(!/^[^[\q{ab}]&&[a]]$/v.test('😀')||!/^([\q{a|ab|abc}])bc$/v.test('abc'))throw 'q recovery';
'ok';
"#);
}

#[test]
fn unicode_property_native_results_algebra_and_string_consumers_are_exact() {
    succeeds(r#"
var re=/(?<x>\p{L}+)/gu,m=re.exec('!𐐀é');if(m.index!==1||m[0]!=='𐐀é'||m.groups.x!=='𐐀é'||re.lastIndex!==4)throw 'property result';
if('éAあ'.replace(/[\p{L}--\p{ASCII}]/gv,'!')!=='!A!')throw 'property replace';
var pieces='a😀b'.split(/(\p{Emoji})/u);if(pieces.length!==3||pieces[1]!=='😀')throw 'property split';
if('!あ'.search(/\p{sc=Hira}/u)!==1||'ー'.match(/\p{scx=Kana}/v)[0]!=='ー')throw 'property script';
if(!/^\p{gc=Cs}$/u.test('\ud800')||/^\p{gc=Cs}$/u.test('😀'))throw 'property surrogate';
'ok';
"#);
}

#[test]
fn unicode_property_native_syntax_and_fresh_jobs_preserve_real_errors() {
    succeeds(r#"
for(var pair of [['\\p{letter}','u'],['\\p{Script=latin}','v'],['\\p{Alphabetic=Yes}','u'],['\\p{Unknown_Property}','v'],['\\p{RGI_Emoji}','u'],['\\P{RGI_Emoji}','v']]){
 var error=null;try{new RegExp(pair[0],pair[1]);}catch(e){error=e;}if(!(error instanceof SyntaxError))throw 'property syntax';
}
if(!/^\p{Alphabetic}$/u.test('é')||!/^\P{ASCII}$/v.test('😀')||/^\P{ASCII}$/v.test('A'))throw 'property fresh recovery';
'ok';
"#);
}
#[test]
fn unicode_emoji_properties_native_results_and_string_consumers_are_exact() {
    // The full source contains several independent expanded RGI expressions.
    // Exercise shipping defaults without changing the small regression profile.
    assert_eq!(Runtime::new().execute(r#"
var re=/(?<x>\p{RGI_Emoji})/gv,m=re.exec('!👩‍💻');if(m.index!==1||m[0]!=='👩‍💻'||m.groups.x!=='👩‍💻'||re.lastIndex!==6||!re.unicodeSets||re.unicode)throw 'emoji result';
if('a👩‍💻b'.replace(/\p{RGI_Emoji}/gv,'!')!=='a!b')throw 'emoji replace';
var pieces='a👩‍💻b'.split(/(\p{RGI_Emoji})/v);if(pieces.length!==3||pieces[1]!=='👩‍💻'||pieces[2]!=='b')throw 'emoji split';
if('!🇺🇸'.search(/\p{RGI_Emoji_Flag_Sequence}/v)!==1||'👍🏽'.match(/\p{RGI_Emoji_Modifier_Sequence}/v)[0]!=='👍🏽')throw 'emoji consumers';
if('😀A'.replace(/[\p{RGI_Emoji}&&\q{😀|}]/gv,'!')!=='!A')throw 'emoji intersection';
if('😀A'.replace(/[\p{RGI_Emoji}\q{}]/gv,'!')!=='!!A!')throw 'emoji empty progress';
'ok';
"#, &mut NoHost).unwrap().to_text(),"ok");
}

#[test]
fn unicode_emoji_properties_native_refusal_does_not_publish_and_fresh_job_recovers() {
    for work in [true,false] {
        let mut runtime=Runtime::for_test();
        runtime.execute(r"var pattern='\\p{Basic_Emoji}',finished=false;",&mut NoHost).unwrap();
        let retained=runtime.retained_regexp;
        let allowance=runtime.limits.capacity.retained_regexp;
        if work {runtime.regexp_work=0;} else {runtime.limits.capacity.retained_regexp=0;}
        let error=runtime.execute("try{new RegExp(pattern,'v');}catch(e){finished=true;}finally{finished=true;}",&mut NoHost).unwrap_err();
        assert!(error.contains(if work {"Regular-expression work limit"} else {"Retained regexp limit"}),"{error}");
        assert_eq!(runtime.retained_regexp,retained);
        runtime.limits.capacity.retained_regexp=allowance;
        runtime.begin_job();
        assert_eq!(runtime.execute("!finished&&new RegExp(pattern,'v').test('😀');",&mut NoHost).unwrap().to_text(),"true");
    }
}

#[test]
fn unicode_emoji_properties_native_syntax_and_recovery_are_exact() {
    succeeds(r#"
for(var pair of [['\\p{RGI_Emoji}','u'],['\\P{Basic_Emoji}','v'],['[^\\p{Basic_Emoji}]','v'],['\\p{basic_emoji}','v']]){
var error=null;try{new RegExp(pair[0],pair[1]);}catch(e){error=e;}if(!(error instanceof SyntaxError))throw 'emoji syntax';
}
if(!/^\p{Basic_Emoji}$/v.test('😀')||/^\p{Basic_Emoji}$/v.test('❤')||!/^\p{Basic_Emoji}$/v.test('❤️'))throw 'emoji recovery';
'ok';
"#);
}
#[test]
fn unicode_capture_names_native_dictionary_and_protected_data_are_exact() {
    succeeds(r#"
var re=/(?<猫>😀)(?<𐐨>A)?(?<__proto__>B)?/gv,m=re.exec('!😀');
if(m.index!==1||re.lastIndex!==3||m.groups.猫!=='😀'||m.groups['𐐨']!==undefined||m.groups.__proto__!==undefined||Object.getPrototypeOf(m.groups)!==null)throw 'unicode dictionary';
if(Object.keys(m.groups).join()!=='猫,𐐨,__proto__')throw 'unicode keys';
var n=/(?<__proto__>a)(?<constructor>b)(?<toString>c)/.exec('abc');
if(n.groups.__proto__!=='a'||n.groups.constructor!=='b'||n.groups.toString!=='c'||Object.getPrototypeOf(n.groups)!==null||Object.getPrototypeOf({})!==Object.prototype)throw 'protected data';
var d=Object.getOwnPropertyDescriptor(n.groups,'__proto__');if(!d.writable||!d.enumerable||!d.configurable||d.value!=='a')throw 'protected descriptor';
'ok';
"#);
}

#[test]
fn unicode_capture_names_native_templates_callbacks_and_string_consumers() {
    succeeds(r#"
if('ab'.replace(/(?<猫>a)(?<__proto__>b)/v,'$<__proto__>:$<猫>')!=='b:a')throw 'unicode template';
var called=0,out='ab'.replace(/(?<猫>a)(?<𐐨>b)/v,function(m,a,b,index,input,groups){called++;if(Object.getPrototypeOf(groups)!==null||groups.猫!==a||groups['𐐨']!==b||index!==0||input!=='ab')throw 'unicode callback';return groups['𐐨']+groups.猫;});if(out!=='ba'||called!==1)throw 'callback result';
if('!a'.match(/(?<\u732b>a)/u).groups.猫!=='a'||'!a'.search(/(?<猫>a)/v)!==1||'bab'.split(/(?<猫>a)/v).join()!=='b,a,b')throw 'unicode consumers';
if(!/^\k<𐐨>(?<\uD801\uDC28>a)$/v.test('a')||!/(?<=(?<猫>a))\k<猫>/u.test('aa'))throw 'unicode references';
'ok';
"#);
}

#[test]
fn unicode_capture_names_native_syntax_is_atomic_and_fresh_execution_works() {
    let mut runtime=Runtime::for_test();runtime.execute("var effect=false;",&mut NoHost).unwrap();
    assert!(runtime.execute(r"effect=true;/(?<é>a)(?<\u00e9>b)/v;",&mut NoHost).unwrap_err().contains("Duplicate"));
    runtime.begin_job();assert_eq!(runtime.execute("!effect&&/(?<猫>a)/v.exec('a').groups.猫==='a';",&mut NoHost).unwrap().to_text(),"true");
    runtime.execute("var pattern='(?<猫>a)',finished=false;",&mut NoHost).unwrap();
    let retained=runtime.retained_regexp;runtime.regexp_work=30;
    let error=runtime.execute("try{new RegExp(pattern,'v');}catch(e){finished=true;}finally{finished=true;}",&mut NoHost).unwrap_err();
    assert!(error.contains("Regular-expression work limit"),"{error}");assert_eq!(runtime.retained_regexp,retained);
    runtime.begin_job();assert_eq!(runtime.execute("!finished&&new RegExp(pattern,'v').exec('a').groups.猫==='a';",&mut NoHost).unwrap().to_text(),"true");
}
#[test]
fn unicode_case_folding_native_metadata_and_string_consumers_are_exact() {
    assert_eq!(Runtime::new().execute(r#"
var r=/(?<x>𐐀)/giu,m=r.exec('!𐐨');if(!r.ignoreCase||!r.unicode||r.unicodeSets||r.flags!=='giu'||m.index!==1||m.groups.x!=='𐐨'||r.lastIndex!==3)throw 'fold result';
if('Kſ'.replace(/[a-z]/giu,'!')!=='!!'||'aΣb'.split(/(σ)/iu).join()!=='a,Σ,b'||'!ς'.search(/Σ/iv)!==1)throw 'fold consumers';
if(!/\P{Lowercase_Letter}/iu.test('a')||/\P{Lowercase_Letter}/iv.test('a')||!/^\b\w\b$/iv.test('ſ')||/^\W$/iu.test('K'))throw 'fold property word';
if(!/^[\q{AB|cd}&&\q{ab}]$/iv.test('aB')||/^[^[a]]$/iv.test('A'))throw 'fold algebra';
'ok';
"#,&mut NoHost).unwrap().to_text(),"ok");
}

#[test]
fn unicode_case_folding_native_work_refusal_is_fatal_and_fresh_job_recovers() {
    let mut runtime=Runtime::for_test();runtime.execute(r"var pattern='[\\p{Lu}]',finished=false;",&mut NoHost).unwrap();let retained=runtime.retained_regexp;runtime.regexp_work=100;
    let error=runtime.execute("try{new RegExp(pattern,'iv');}catch(e){finished=true;}finally{finished=true;}",&mut NoHost).unwrap_err();assert!(error.contains("Regular-expression work limit"),"{error}");assert_eq!(runtime.retained_regexp,retained);
    runtime.begin_job();assert_eq!(runtime.execute("!finished&&new RegExp(pattern,'iv').test('K');",&mut NoHost).unwrap().to_text(),"true");
}
#[test]
fn regexp_inline_modifiers_native_metadata_and_string_consumers() {
    succeeds(r#"
var r=/(?<x>(?i:𐐀))b/gv,m=r.exec('!𐐨b');if(r.ignoreCase||r.multiline||r.dotAll||r.flags!=='gv'||m.index!==1||m.groups.x!=='𐐨'||r.lastIndex!==4)throw 'modifier result';
if(new RegExp(r).source!==r.source||!new RegExp(r).test('𐐨b'))throw 'modifier clone';
if('aAb'.replace(/(?i:a)/g,'!')!=='!!b'||'aΣb'.split(/(?i:(σ))/u).join()!=='a,Σ,b'||'!ς'.search(/(?i:Σ)/v)!==1)throw 'modifier consumers';
if('aA'.match(/(?i:a)/g).join()!=='a,A'||!/(?m:^a$)/.test('x\na\ny')||!/(?s:^.$)/.test('\n'))throw 'modifier flags';
if(/^(?i:a)b$/.test('AB')||!/(?i:a(?-i:b)c)/.test('AbC'))throw 'modifier scope';
if('😀'.replace(/(?i:)/gu,'!')!=='!😀!')throw 'modifier empty progress';
for(var p of ['(?-:a)','(?ii:a)','(?i-i:a)','(?g:a)','(?i)']){var e=null;try{new RegExp(p);}catch(x){e=x;}if(!(e instanceof SyntaxError))throw 'modifier syntax';}
'ok';
"#);
}

#[test]
fn regexp_inline_modifiers_native_refusal_is_fatal_and_fresh_job_recovers() {
    for work in [true,false] {
        let mut runtime=Runtime::for_test();runtime.execute(r"var pattern='(?i:[\\p{Lu}])',finished=false;",&mut NoHost).unwrap();
        let retained=runtime.retained_regexp;let allowance=runtime.limits.capacity.retained_regexp;
        if work {runtime.regexp_work=100;} else {runtime.limits.capacity.retained_regexp=0;}
        let error=runtime.execute("try{new RegExp(pattern,'v');}catch(e){finished=true;}finally{finished=true;}",&mut NoHost).unwrap_err();assert!(error.contains(if work {"Regular-expression work limit"} else {"Retained regexp limit"}),"{error}");assert_eq!(runtime.retained_regexp,retained);
        runtime.limits.capacity.retained_regexp=allowance;runtime.begin_job();assert_eq!(runtime.execute("!finished&&new RegExp(pattern,'v').test('K');",&mut NoHost).unwrap().to_text(),"true");
    }
}
