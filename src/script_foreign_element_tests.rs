use super::*;

const HELP: &str = "var MATH='http://www.w3.org/1998/Math/MathML',SVG='http://www.w3.org/2000/svg';function $(id){return document.getElementById(id)}
    function refused(name,run){try{run()}catch(error){if(error.name!==name)throw 'refused with '+error.name+' '+error.message;return}throw 'not refused: '+name}
    function same(value,wanted,what){if(!Object.is(value,wanted))throw (what||'value')+' '+String(value)+' is not '+String(wanted)}";

struct Fixture { doc: Document, forms: Forms, page: Page }

impl Fixture {
    fn new(body: &str) -> Self {
        let mut doc = crate::html::parse(&format!("<!DOCTYPE html><title>t</title><body>{body}"));
        doc.scripting_enabled = true;
        let forms = Forms::new(&doc);
        let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
        page.set_geometry(crate::script_geometry::Geometry::new(640, 480, 1.0, &HashMap::new(), HashMap::new(), &crate::fonts::Book::empty()));
        let mut fixture = Self { doc, forms, page };
        assert_eq!(fixture.page.start(&mut fixture.doc, &mut fixture.forms, &[]).errors, 0);
        fixture.run(HELP);
        fixture
    }
    fn run(&mut self, source: &str) {
        let errors = self.page.console_eval(&mut self.doc, &mut self.forms, source).errors;
        assert_eq!(errors, 0, "{}\n{source}", self.page.report());
    }
}

const BOTH: &str = "<math id=m data-kind=sum><mi id=i>x</mi><a id=ma>y</a></math><svg id=s data-kind=chart><a id=sa></a><rect id=r /></svg><p id=p>text</p>";

#[test]
fn formula_elements_have_their_interface() {
    Fixture::new(BOTH).run("var M=MathMLElement,P=M.prototype,d=Object.getOwnPropertyDescriptor(window,'MathMLElement');
        if(M.name!=='MathMLElement'||M.length||Object.getPrototypeOf(M)!==Element||Object.getPrototypeOf(P)!==Element.prototype||d.enumerable||!d.writable||!d.configurable)throw 'ancestry';
        refused('TypeError',function(){new M});refused('TypeError',function(){M()});
        ['math','mi','mfrac','unknown'].forEach(function(name){var made=document.createElementNS(MATH,name),copy=made.cloneNode(true);
            [made,copy].forEach(function(e){if(Object.getPrototypeOf(e)!==P||!(e instanceof Element)||e instanceof SVGElement||e instanceof HTMLElement)throw name;
                same(Object.prototype.toString.call(e),'[object MathMLElement]');same(e.localName,name);e.textContent='1';same($('m').appendChild(e).isConnected,true);e.remove()})});
        if(!($('m') instanceof M)||!($('i') instanceof M)||$('s') instanceof M||$('p') instanceof M||document.createElement('math') instanceof M)throw 'kinds';
        if(document.createElementNS('urn:other','math') instanceof M)throw 'other namespace';");
}

#[test]
fn accessors_belong_to_their_prototypes() {
    Fixture::new(BOTH).run("var M=MathMLElement.prototype,S=SVGElement.prototype;
        [[M,['style','dataset','autofocus','tabIndex'],$('m'),$('s')],[S,['autofocus','tabIndex'],$('s'),$('m')]].forEach(function(part){part[1].forEach(function(name){
            var d=Object.getOwnPropertyDescriptor(part[0],name);if(!d||!d.get||!d.enumerable||!d.configurable||!d.set!==(name==='dataset'))throw name;
            if(!(name in part[2]))throw 'missing '+name;same(d.get.call(part[2]),part[2][name],name);
            [part[3],$('p'),part[0],{},document].forEach(function(other){refused('TypeError',function(){d.get.call(other)});if(d.set)refused('TypeError',function(){d.set.call(other,1)})})})
            ;['focus','blur'].forEach(function(name){same(part[0][name].length,0);same(part[0][name].name,name);same(part[2][name](),undefined);refused('TypeError',function(){part[0][name].call(part[3])})})});
        same($('p').tabIndex,-1);same(document.createElementNS('urn:other','x').tabIndex,undefined);same(document.createElementNS('urn:other','x').style,undefined)");
}

#[test]
fn formula_elements_have_inline_style_and_data() {
    Fixture::new(BOTH).run("var m=$('m');same(m.style,m.style);same(m.style.length,0);m.style.color='rgb(1, 2, 3)';same(getComputedStyle($('i')).color,'rgb(1, 2, 3)');
        m.style='color: rgb(4, 5, 6)';same(m.style.color,'rgb(4, 5, 6)');same(getComputedStyle(m).color,'rgb(4, 5, 6)');m.style.removeProperty('color');same(m.style.cssText,'');
        same(m.dataset,m.dataset);same(m.dataset.kind,'sum');m.dataset.itemCount=2;same(m.getAttribute('data-item-count'),'2');delete m.dataset.kind;same(m.hasAttribute('data-kind'),false);
        m.dataset=1;same(typeof m.dataset,'object');refused('TypeError',function(){'use strict';m.dataset=1});
        var made=document.createElementNS(MATH,'mi');made.style.color='rgb(7, 8, 9)';made.dataset.a='b';m.appendChild(made);same(getComputedStyle(made).color,'rgb(7, 8, 9)');same(made.getAttribute('data-a'),'b')");
}

#[test]
fn tab_order_and_autofocus_reflect_their_attributes() {
    Fixture::new(BOTH).run("['m','s'].forEach(function(id){var e=$(id);same(e.tabIndex,-1);e.tabIndex=3;same(e.getAttribute('tabindex'),'3');same(e.tabIndex,3);
            [[' 7x',7],['-2',-2],['x',-1],['2147483648',-1],['',-1]].forEach(function(pair){e.setAttribute('tabindex',pair[0]);same(e.tabIndex,pair[1],pair[0])});
            var order='';e.tabIndex={valueOf:function(){order+='v';return '4.9'}};same(order,'v');same(e.getAttribute('tabindex'),'4');e.tabIndex=4294967295;same(e.tabIndex,-1);e.tabIndex=NaN;same(e.tabIndex,0);
            refused('TypeError',function(){e.tabIndex=Symbol()});refused('TypeError',function(){e.tabIndex=1n});same(e.getAttribute('tabindex'),'0');
            same(e.autofocus,false);e.autofocus='yes';same(e.getAttribute('autofocus'),'');same(e.autofocus,true);e.autofocus=0;same(e.hasAttribute('autofocus'),false)});
        same($('ma').tabIndex,0);same($('sa').tabIndex,0);same($('r').tabIndex,-1);$('sa').setAttribute('tabindex','-1');same($('sa').tabIndex,-1)");
}

#[test]
fn elements_of_parsed_documents_keep_their_interface() {
    Fixture::new("").run("var doc=new DOMParser().parseFromString('<math tabindex=5 data-a=1><mi>x</mi></math><svg autofocus></svg>','text/html'),m=doc.querySelector('math'),s=doc.querySelector('svg');
        if(!(m instanceof MathMLElement)||!(m.firstChild instanceof MathMLElement)||!(s instanceof SVGElement))throw 'interfaces';
        same(m.tabIndex,5);m.tabIndex=6;same(m.getAttribute('tabindex'),'6');same(s.autofocus,true);same(s.tabIndex,-1);same(m.focus(),undefined);
        refused('NotSupportedError',function(){m.style});refused('NotSupportedError',function(){m.dataset})");
}

#[test]
fn pages_can_add_their_own_properties_to_formula_elements() {
    Fixture::new(BOTH).run("var m=$('m'),state={node:m};m.binding=state;same($('m').binding,state);same(Object.keys(m).join(),'binding');MathMLElement.prototype.shared=function(){return this.localName};
        same($('i').shared(),'mi');same($('s').shared,undefined);delete m.binding;same(m.binding,undefined)");
}
