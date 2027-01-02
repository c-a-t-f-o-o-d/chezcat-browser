use super::*;

const READ: &str = "function told(list){if(!Array.isArray(list))throw 'no array';return list.map(function(s){if(Object.keys(s).join()!=='type,values'||!Array.isArray(s.values))throw 'segment';return s.type+s.values.join(' ')}).join('|')}
    function same(a,b){if(a!==b)throw a+' is not '+b}";

fn fixture(markup: &str) -> Fixture { let mut page = Fixture::new(markup, 1.); page.run(READ); page }

#[test]
fn a_path_tells_its_segments() {
    let mut page = fixture("<svg id=svg><path id=a d='m1 2 3 4a5 6 30 0110 20s1 2 3 4z'></path><path id=b d='M1 2L3 4 x L5 6'></path><path id=c></path><path id=e d='L1 1'></path><path id=n d='M0 0h10v10z'></path><rect id=r width=5 height=5></rect></svg>");
    page.run("same(told($('a').getPathData()),'m1 2|l3 4|a5 6 30 0 1 10 20|s1 2 3 4|z');same(told($('b').getPathData()),'M1 2|L3 4');same(told($('c').getPathData()),'');same(told($('e').getPathData()),'');
        same(told(make('path').getPathData()),'');same(told($('n').getPathData({normalize:true})),'M0 0|L10 0|L10 10|Z');same(told($('n').getPathData({normalize:0})),'M0 0|h10|v10|z');same(told($('n').getPathData(null)),'M0 0|h10|v10|z');
        $('a').getPathData({normalize:true}).forEach(function(s){if('MLCZ'.indexOf(s.type)<0)throw s.type});
        refused('TypeError',function(){$('n').getPathData(1)});if('getPathData' in $('r'))throw 'a rectangle';
        var P=SVGPathElement.prototype;[['getPathData',0],['setPathData',1],['getPathSegmentAtLength',1]].forEach(function(m){var d=Object.getOwnPropertyDescriptor(P,m[0]);if(!d||!d.enumerable||!d.writable||!d.configurable||d.value.name!==m[0]||d.value.length!==m[1])throw m[0];
            refused('TypeError',function(){P[m[0]].call($('r'),[])});refused('TypeError',function(){P[m[0]].call({},[])})});
        refused('TypeError',function(){P.setPathData.call($('n'))});refused('TypeError',function(){$('n').getPathSegmentAtLength()})");
}

#[test]
fn a_list_of_segments_becomes_the_path() {
    let mut page = fixture("<svg id=svg><path id=a d='M0 0h10'></path><path id=b d='M0 0l3 4'></path></svg>");
    page.run("var a=$('a'),list=a.getPathData();list[1].values[0]=40;list.push({type:'V',values:[30]});same(a.getAttribute('d'),'M0 0h10');near(a.getTotalLength(),10);
        if(a.setPathData(list)!==undefined)throw 'a result';same(a.getAttribute('d'),'M 0 0 h 40 V 30');near(a.getTotalLength(),70);same(told(a.getPathData()),'M0 0|h40|V30');
        a.setPathData($('b').getPathData());same(a.getAttribute('d'),'M 0 0 l 3 4');a.setPathData(new Set([{type:'M',values:new Float32Array([0.1,'2'])}]));same(a.getAttribute('d'),'M 0.1 2');
        a.setPathData([{type:'M',values:[1,1]},{type:'L',values:[1]},{type:'L',values:[5,5]}]);same(a.getAttribute('d'),'M 1 1');
        a.setPathData([]);same(a.getAttribute('d'),'');near(a.getTotalLength(),0);same(told(a.getPathData()),'')");
    page.run("var a=$('b'),log='';[1,null,{},[1],[{}],[{type:'M'}],[{type:'M',values:1}],[{type:'M',values:[NaN,1]}],[{type:'M',values:[1e39,1]}]].forEach(function(bad){refused('TypeError',function(){a.setPathData(bad)})});same(a.getAttribute('d'),'M0 0l3 4');
        var mark={};try{a.setPathData([{type:'M',get values(){throw mark}}])}catch(error){if(error!==mark)throw error}
        a.setPathData([{get values(){log+='values ';return [{valueOf:function(){log+='number ';return 7}},8]},get type(){log+='type ';return {toString:function(){log+='text ';return 'M'}}}}]);same(log,'type text values number ');same(a.getAttribute('d'),'M 7 8')");
}

#[test]
fn a_distance_along_a_path_tells_the_segment() {
    let mut page = fixture("<svg id=svg><path id=a d='M0 0h10v10h-10z'></path><path id=c></path></svg>");
    page.run("var a=$('a');function at(d){return told([a.getPathSegmentAtLength(d)])}same(at(-5),'M0 0');same(at(5),'h10');same(at('15'),'v10');same(at(1000),'z');if($('c').getPathSegmentAtLength(0)!==null||make('path').getPathSegmentAtLength(3)!==null)throw 'no path';
        refused('TypeError',function(){a.getPathSegmentAtLength(NaN)});a.getPathSegmentAtLength(5).values[0]=99;same(at(5),'h10')");
}
