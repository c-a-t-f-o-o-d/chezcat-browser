//! Floats on a page that scripts change and a pointer uses.
use super::*;

const PAGE: &str = "<!doctype html><html><head><title>-</title><style>body{margin:0}#f{display:block;float:left;box-sizing:border-box;width:100px;height:40px;margin:0}\
    #b{height:20px;background:#040506}#t{display:inline-block;width:50px;height:10px}#c{clear:left;height:10px}</style></head><body>\
    <button id=f type=button>x</button><div id=b><span id=t></span></div><div id=c></div><script>\
    var at=function(id){return document.getElementById(id)},all=document.body.getBoundingClientRect().width,steps=0;\
    function show(word){var f=at('f').getBoundingClientRect(),read=getComputedStyle(at('f'));\
      document.title=word+' '+[f.left,all-f.right,at('t').getBoundingClientRect().left,at('c').getBoundingClientRect().top,read.cssFloat,read.getPropertyValue('float'),getComputedStyle(at('c')).clear]}\
    at('f').onclick=function(){steps++;\
      if(steps==1)at('f').style.setProperty('float','right');\
      if(steps==2)at('c').style.setProperty('clear','both');\
      if(steps==3)at('f').setAttribute('style','float:none');\
      show('step '+steps)};\
    window.onload=function(){show('widths')}</script></body></html>";

#[test]
fn a_page_follows_scripts_that_change_floats() {
    in_both(|app| {
        let server = Server::new(|path, port| match path { "/page" => html("", PAGE), _ => small(path, port) });
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)), "widths 0,528,100,40,left,left,left");
        // The pointer meets the button and not the block that goes on under it.
        for (x, wanted) in [(10, "step 1 528,0,0,20,right,right,left"), (580, "step 2 528,0,0,40,right,right,both"), (580, "step 3 0,528,0,60,none,none,both"), (10, "step 4 0,528,0,60,none,none,both")] {
            app.draw();
            let top = app.content_top();
            app.pointer_down(x, top + 10, false); app.pointer_up(x, top + 10);
            wait(app, |app| app.document.title == wanted);
        }
    });
}
