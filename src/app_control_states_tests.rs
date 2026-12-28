//! Rules that follow what stands in the controls of a page.
use super::*;

#[test]
fn a_page_follows_the_controls_that_its_scripts_change() {
    let page = "<!doctype html><html><head><title>-</title><style>i{display:block;width:1px}
        #a:invalid ~ #i{width:2px}#a:valid ~ #i{width:3px}#a:placeholder-shown ~ #j{width:4px}#b:indeterminate ~ #k{width:5px}#b:unchecked ~ #k{width:6px}
        #c:valid ~ #l{width:7px}body:has(option:checked + option) #m{width:8px}</style></head>
        <body><form id=f><input id=a placeholder=x required><input id=b type=checkbox><input id=c><select id=s><option>1<option>2</select><i id=i></i><i id=j></i><i id=k></i><i id=l></i><i id=m></i></form>
        <script>window.onload=function(){
            var out=[],g=function(id){return document.getElementById(id)},all='ijklm'.split('').map(g);
            function look(){out.push(all.map(function(node){return node.offsetWidth}).join('')+(g('f').matches(':invalid')?'n':'y'))}
            look();g('a').value='x';look();g('a').value='';look();g('a').required=false;look();
            g('b').indeterminate=true;look();g('b').checked=true;look();g('b').indeterminate=false;look();
            g('c').setCustomValidity('no');look();g('c').setCustomValidity('');look();g('s').selectedIndex=1;look();
            g('a').setAttribute('pattern','[a-z]+');g('a').value='1';look();g('f').reset();look();
            document.title='widths '+out.join(' ')}</script></body></html>";
    in_both(|app| {
        let server = Server::new(move |path, port| match path { "/page" => html("", page), _ => small(path, port) });
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)),
            "widths 24678n 31678y 24678n 34678y 34578y 34578y 34178y 34118n 34178y 34171y 21171n 34678y", "{:?}", app.events);
    });
}

fn color(app: &App, x: usize) -> u32 {
    let canvas = app.draw();
    canvas.pixels[(app.content_top() as usize + 220) * canvas.width + x] & 0xff_ffff
}

#[test]
fn a_page_follows_what_someone_types_and_presses() {
    let page = |script: &str| format!("<!doctype html><html><head><title>-</title><style>body{{margin:0}}b{{position:absolute;top:200px;width:40px;height:40px;background:#ffffff}}
        #a:invalid ~ .p{{background:#ff0000}}#a:valid ~ .p{{background:#00ff00}}#a:placeholder-shown ~ .q{{background:#0000ff}}#r:indeterminate ~ .r{{background:#ffff00}}</style></head>
        <body><input id=a type=email placeholder=mail required style='position:absolute;left:0;top:0;width:200px'><input id=r type=radio name=n style='position:absolute;left:0;top:100px'>
        <b class=p style='left:0'></b><b class=q style='left:50px'></b><b class=r style='left:100px'></b>{script}</body></html>");
    for script in ["", "<script>document.title='on'</script>"] {
        in_both(|app| {
            let page = page(script);
            let server = Server::new(move |path, port| match path { "/page" => html("", &page), _ => small(path, port) });
            app.scripts_enabled = true;
            app.resize(640, 480);
            app.navigate_location(at(&server, "/page"), true);
            let shows = |app: &mut App, colors: [u32; 3]| wait(app, |app| [20, 70, 120].map(|x| color(app, x)) == colors);
            shows(app, [0xff0000, 0x0000ff, 0xffff00]);
            let click = |app: &mut App, y: i32| {
                let y = app.content_top() + y;
                app.pointer_down(8, y, false);
                app.pointer_up(8, y);
            };
            click(app, 10);
            app.text_input('a');
            shows(app, [0xff0000, 0xffffff, 0xffff00]);
            for letter in "@b.c".chars() { app.text_input(letter); }
            shows(app, [0x00ff00, 0xffffff, 0xffff00]);
            click(app, 108);
            shows(app, [0x00ff00, 0xffffff, 0xffffff]);
            click(app, 10);
            app.key(0x41, true, false, false);
            app.key(8, false, false, false);
            shows(app, [0xff0000, 0x0000ff, 0xffffff]);
        });
    }
}
