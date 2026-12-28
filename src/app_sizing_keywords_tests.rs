//! Boxes with sizes by their content on a page that scripts change.
use super::*;

const PAGE: &str = "<!doctype html><html><head><title>-</title><style>body{margin:0}#o{width:300px;height:200px}#t{width:fit-content;height:min-content;padding:0 7px;box-sizing:border-box}\
    #i{display:inline-block;width:40px;height:10px}#b{display:block;width:60px;height:30px;margin:0;padding:0;box-sizing:border-box}</style></head><body>\
    <button id=b type=button>x</button><div id=o><div id=t><span id=i></span></div></div><script>\
    var at=function(id){return document.getElementById(id)},t=at('t'),steps=0;\
    function show(word){var r=t.getBoundingClientRect();document.title=word+' '+[r.width,t.offsetWidth,r.height>=10&&r.height<60]}\
    at('b').addEventListener('click',function(){steps++;setTimeout(function(){\
      if(steps==1)at('i').style.width='90px';\
      if(steps==2)t.style.width='stretch';\
      if(steps==3){t.style.width='500px';t.style.maxWidth='max-content'}\
      if(steps==4){t.style.width='3px';t.style.minWidth='min-content';t.style.height='stretch'}\
      show('step '+steps)},0)});\
    window.onload=function(){show('widths')}</script></body></html>";

#[test]
fn a_page_changes_sizes_by_content() {
    in_both(|app| {
        let server = Server::new(|path, port| match path { "/page" => html("", PAGE), _ => small(path, port) });
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)), "widths 54,54,true");
        for wanted in ["step 1 104,104,true", "step 2 300,300,true", "step 3 104,104,true", "step 4 104,104,false"] {
            app.draw();
            let top = app.content_top();
            app.pointer_down(10, top + 10, false); app.pointer_up(10, top + 10);
            wait(app, |app| app.document.title == wanted);
        }
    });
}
