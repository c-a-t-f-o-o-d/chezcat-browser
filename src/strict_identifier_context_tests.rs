//! Original strict-only future reserved identifier and property-name witnesses.
use super::*;
const NAMES: [&str; 7] = ["implements", "interface", "package", "private", "protected", "public", "static"];
struct EvalHost;
impl Host for EvalHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("identifier native read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("identifier native write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("identifier native call") }
    fn allow_eval(&mut self) -> Result<bool, String> { Ok(true) }
}
fn check(source: &str) {
    let mut runtime=Runtime::for_capacity_test();runtime.execute(source,&mut EvalHost).unwrap();
    assert!(runtime.transient_registration_is_empty());assert_eq!(runtime.call_depth,0);assert_eq!(runtime.eval_depth,0);
}
fn rejects(body: &str) {
    check(&format!("var caught=false;try{{Function({body:?});}}catch(e){{caught=e instanceof SyntaxError;}}if(!caught)throw 'strict reserved SyntaxError';"));
}
fn escaped(name: &str)->String {format!("\\u{:04x}{}",name.as_bytes()[0],&name[1..])}
#[test]
fn strict_identifier_context_sloppy_bindings_references_and_escaped_spellings() {
    for name in NAMES {let raw=escaped(name);
        check(&format!("var {raw}=2;if({name}!==2)throw 'escaped binding';{name}=3;if({raw}!==3)throw 'escaped reference';var o={{{raw}}};if(o.{name}!==3)throw 'sloppy shorthand';var {{{raw}:x}}=o;if(x!==3)throw 'property key';"));
        check(&format!("function f({raw}){{return {name};}}if(f(7)!==7)throw 'sloppy parameter';var f2=({raw})=>{name};if(f2(8)!==8)throw 'sloppy arrow';function {raw}(){{return 9;}}if({name}()!==9)throw 'sloppy function name';"));
        check(&format!("var {{{raw}}}={{{name}:4}};if({name}!==4)throw 'binding shorthand';var [{raw}]=[5];if({name}!==5)throw 'array binding';"));
    }
}
#[test]
fn strict_identifier_context_strict_early_errors_all_binding_reference_and_label_forms() {
    for name in NAMES {for spelling in [name.to_owned(),escaped(name)] {
        for body in [
            format!("'use strict';var {spelling}=1;"),format!("'use strict';{spelling};"),
            format!("'use strict';({{{spelling}}});"),format!("'use strict';var {{{spelling}}}={{}};"),
            format!("'use strict';{spelling}:{{}}"),
            format!("function unused({spelling}){{'use strict';}}"),
            format!("function {spelling}(){{'use strict';}}"),
            format!("'use strict';function unused(){{return {spelling};}}"),
            format!("({spelling})=>{{'use strict';}};"),
            format!("class {spelling}{{}}"),format!("class C extends {spelling}{{}}"),
            format!("class C{{m({spelling}){{}}}}"),
        ] { rejects(&body); }
    }}
}
#[test]
fn strict_identifier_context_property_identifier_names_remain_legal_in_strict_code() {
    for name in NAMES {let raw=escaped(name);
        check(&format!("'use strict';var o={{{raw}:7}};var {{{raw}:x}}=o;if(x!==7||o.{raw}!==7||o['{name}']!==7)throw 'property IdentifierName';var m={{{raw}(){{return 8;}}}};class C{{{raw}(){{return 9;}}}}if(m.{name}()!==8||new C().{name}()!==9)throw 'method IdentifierName';"));
    }
    check("'use strict';var o={eval:1,arguments:2};var evalValue=eval;if(o.eval!==1||o.arguments!==2||typeof evalValue!=='function')throw 'binding versus reference policy';");
}
#[test]
fn strict_identifier_context_labels_and_regex_goals_keep_control_flow() {
    for name in NAMES {let raw=escaped(name);
        check(&format!("var count=0;{raw}:while(true){{count++;break {name};}}if(count!==1)throw 'label break';var matched=0;{name}:{{break {raw};}}/x/.test('x')&&(matched=1);if(matched!==1)throw 'regex directly after label';"));
        rejects(&format!("'use strict';while(true){{break {raw};}}"));
    }
}
#[test]
fn strict_identifier_context_dynamic_function_eval_inheritance_and_scope_restore() {
    for name in NAMES {let code=format!("var {name}=6;{name};");let reference=format!("{name};");
        check(&format!("if(eval({code:?})!==6)throw 'sloppy eval';if(Function({name:?},{:?})(7)!==7)throw 'sloppy dynamic parameter';",format!("return {name};")));
        check(&format!("'use strict';var caught=false;try{{eval({reference:?});}}catch(e){{caught=e instanceof SyntaxError;}}if(!caught)throw 'inherited strict eval';if(Function({:?})()!==8)throw 'Function independent context';",format!("var {name}=8;return {name};")));
        check(&format!("var {name}=3;function f(){{'use strict';return 4;}}if(f()!==4||{name}!==3)throw 'strict scope restore';"));
    }
}
#[test]
fn strict_identifier_context_error_before_effect_and_fresh_job_recovery() {
    let mut runtime=Runtime::for_capacity_test();runtime.execute("var effect=0;",&mut EvalHost).unwrap();
    for name in NAMES {
        for source in [format!("'use strict';effect=1;{name};"),format!("effect=1;function unused({name}){{'use strict';}}"),format!("effect=1;class C{{m({name}){{}}}}")]{
            assert!(runtime.execute(&source,&mut EvalHost).is_err());
            assert!(matches!(runtime.execute("effect;",&mut EvalHost).unwrap(),Value::Number(n) if n==0.0));
            assert!(runtime.transient_registration_is_empty());
        }
        runtime.execute(&format!("var {name}=9;if({name}!==9)throw 'fresh sloppy';"),&mut EvalHost).unwrap();
    }
    for keyword in ["class","return","enum"] {rejects(&format!("var {}=1;",escaped(keyword)));}
}

#[test]
fn strict_identifier_context_embedder_registration_policy_is_unchanged() {
    let mut runtime=Runtime::for_capacity_test();
    for name in NAMES {assert!(runtime.define_global(name,Value::Number(1.0)).is_err());}
    runtime.define_global("trustedName",Value::Number(2.0)).unwrap();
    assert!(matches!(runtime.execute("trustedName;",&mut EvalHost).unwrap(),Value::Number(n) if n==2.0));
    runtime.execute("var public=3;if(public!==3)throw 'Script binding remains distinct';",&mut EvalHost).unwrap();
}
