//! A real page whose source needs every kind of token recovery.
use super::*;

struct Fixture(PathBuf);
impl Drop for Fixture { fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); } }

#[test]
fn html_tokens_actual_app_text_scripts_controls_and_live_markup() {
    let file = Fixture(std::env::temp_dir().join(format!("chezcat-html-tokens-{}.html", std::process::id())));
    std::fs::write(&file.0, "<!DocType\r\nhtml><html><head><title>Caf&eacute; &amp Bar</title ><style>body{margin:0;background:white}#sum{position:absolute;left:10px;top:10px;margin:0}\
#box{position:absolute;left:10px;top:60px;width:40px;height:40px;background:#ff0000}#field{position:absolute;left:10px;top:120px;width:140px;height:30px}\
#run{position:absolute;left:10px;top:170px;width:140px;height:30px}#out{position:absolute;left:200px;top:170px;width:200px;height:30px}</style =x></head><body>\r\n\
<!-- hidden --!><p id=sum>1 &lt; 2\0&#x20;&amp&NBSP;</p></><div id='box'title=\"a&amp;b\"></div><!bogus><?note hidden?>\
<input id=field value='se&#101;d' VALUE=late><button id=run type=button>Run</button><div id=out></div>\
<script><!--<script></script>\r\nvar marker='</scripts>&amp;';\r\ndocument.getElementById('run').onclick=function(event){if(!event.isTrusted)throw 'trusted';\
var out=document.getElementById('out');out.innerHTML='A\\0&lt;<b title=\"&amp;\\0\">B</b><!--x--!>';if(out.firstChild.data!=='A<'||out.querySelector('b').title!=='&\\ufffd')throw 'fragment tokens';document.title=marker;};\
document.title+=' '+document.getElementById('box').title;</script\t></body></html>").unwrap();
    let mut app = App::new();
    app.resize(480, 320);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    assert!(!app.failed && !app.is_loading(), "{}", app.status);
    assert_eq!(app.document.title, "Café & Bar a&b", "{}", app.scripting.as_ref().unwrap().report());
    let id = |app: &App, name: &str| (0..app.document.nodes.len()).find(|&node| app.document.attr(node, "id") == Some(name)).unwrap();
    let text = |app: &App, node: usize| {
        let rect = app.page.border_rects[node].unwrap();
        app.page.runs.iter().filter(|run| run.x >= rect.x && run.x < rect.x + rect.width && run.y >= rect.y && run.y < rect.y + rect.height)
            .map(|run| run.text.as_str()).collect::<String>().split_whitespace().collect::<Vec<_>>().join("")
    };
    assert_eq!(text(&app, id(&app, "sum")), "1<2&&NBSP;");
    let top = app.content_top();
    let canvas = app.draw();
    assert_eq!(canvas.pixels[(top + 80) as usize * canvas.width + 30] & 0xffffff, 0xff0000);
    let (field, run, out) = (id(&app, "field"), id(&app, "run"), id(&app, "out"));
    assert_eq!(app.forms.controls[&field].value.text(), "seed");
    let click = |app: &mut App, node| {
        let rect = app.page.controls.iter().find(|rect| rect.node == node).unwrap();
        let (x, y) = (rect.x + 10, app.content_top() + rect.y + 10 - app.scroll);
        app.pointer_down(x, y, false);
        app.pointer_up(x, y);
    };
    click(&mut app, run);
    assert_eq!(app.document.title, "</scripts>&amp;", "{}", app.scripting.as_ref().unwrap().report());
    assert_eq!(text(&app, out), "A<B");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0);
}
