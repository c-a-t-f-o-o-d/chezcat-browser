//! Elements without a box on a page that scripts change and a pointer uses.
use super::*;

const PAGE: &str = "<!doctype html><html><head><title>-</title><style>body{margin:0}#o{display:flex}#c{display:contents;margin:50px;color:#010203}\
    #b{display:block;box-sizing:border-box;width:60px;height:30px;margin:0;padding:0}#d{width:20px;height:30px}</style></head><body>\
    <div id=o><div id=c><button id=b type=button>x</button></div><div id=d></div></div><script>\
    var at=function(id){return document.getElementById(id)},c=at('c'),steps=0,seen=0;\
    function show(word){var r=c.getBoundingClientRect(),d=at('d').getBoundingClientRect(),b=at('b').getBoundingClientRect();\
      document.title=word+' '+[getComputedStyle(c).display,r.width,r.height,c.getClientRects().length,c.offsetWidth,c.offsetParent===null,b.left,b.width,d.left,getComputedStyle(at('b')).color,at('b').offsetParent===document.body,seen]}\
    c.addEventListener('click',function(){seen++});\
    at('b').addEventListener('click',function(){steps++;setTimeout(function(){\
      if(steps==1)c.style.display='block';\
      if(steps==2)c.style.display='none';\
      if(steps==2)c.style.display='';\
      if(steps==3)c.style.display='flow-root';\
      show('step '+steps)},0)});\
    window.onload=function(){show('widths')}</script></body></html>";

#[test]
fn a_page_uses_elements_without_a_box() {
    in_both(|app| {
        let server = Server::new(|path, port| match path { "/page" => html("", PAGE), _ => small(path, port) });
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)), "widths contents,0,0,0,0,true,0,60,60,rgb(1, 2, 3),true,0");
        for (x, y, wanted) in [
            (10, 10, "step 1 block,60,30,1,60,false,50,60,160,rgb(1, 2, 3),true,1"),
            (60, 60, "step 2 contents,0,0,0,0,true,0,60,60,rgb(1, 2, 3),true,2"),
            (10, 10, "step 3 flow-root,60,30,1,60,false,50,60,160,rgb(1, 2, 3),true,3"),
        ] {
            app.draw();
            let top = app.content_top();
            app.pointer_down(x, top + y, false); app.pointer_up(x, top + y);
            wait(app, |app| app.document.title == wanted);
        }
    });
}
