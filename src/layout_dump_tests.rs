//! Reference dumps: one page for each way to arrange boxes. A change to how
//! layout works inside must leave them alone.
use super::*;
use std::fmt::Write;

const REFERENCE: &str = include_str!("layout_dump_reference.txt");

fn pages() -> Vec<(&'static str, String)> {
    let page = |body: &str| format!("<!doctype html><style>body{{margin:8px}}</style><body>{body}");
    let long: String = (0..400).map(|n| format!("<p id=p{n}>Paragraph {n} with a <a href=#p{}>link</a> and enough words to wrap over more than one line of the page.</p>", (n * 7) % 400)).collect();
    vec![
        ("block", page("<h1>Title</h1><div style='width:200px;padding:5px;border:2px solid red;background:#eee'><p>One</p><p style='margin:20px 0'>Two</p></div><ul><li>a<li>b<ul><li>c</ul></ul><hr><div style='min-height:30px;max-width:90px;background:#abc'>Short</div>")),
        ("inline", page("<p style='width:180px'>Some <b>bold <i>and italic</i></b> text, <a href=x style='background:yellow;padding:2px'>a wrapping link that is long</a><br>next <span style='display:inline-block;width:40px;height:20px;border:1px solid'>box</span> end</p><pre>a\tb\n  c</pre><p style='text-align:center'>centered</p>")),
        ("flex", page("<div style='display:flex;gap:4px;width:300px'><div style='flex:1;background:red'>a</div><div style='flex:2;background:blue'>b b b b</div><i style='align-self:center'>c</i></div><div style='display:flex;flex-wrap:wrap;width:100px'><p style='width:60px'>a</p><p style='width:60px'>b</p></div><div style='display:flex;flex-direction:column;height:90px;justify-content:space-between'><i>x</i><i>y</i></div>")),
        ("grid", page("<div style='display:grid;grid-template-columns:50px 1fr 2fr;gap:5px;width:300px'><i>a</i><i>b</i><i>c</i><i style='background:red'>d</i><i>e e e e</i></div>")),
        ("table", page("<table border=1 cellpadding=3><caption>Caption</caption><thead><tr><th>Head<th>Wide head cell</thead><tr><td>a<td valign=top>b<br>b<tr style='background:#ddd'><td>c<td>d</table>")),
        ("positioned", page("<div style='position:relative;height:80px;width:200px;background:#eee'><b style='position:absolute;right:5px;bottom:5px'>corner</b><i style='position:relative;left:9px;top:3px'>moved</i></div><div style='position:fixed;top:0;right:0;width:50px;height:20px;background:red'>fixed</div><p style='opacity:.5'>half</p>")),
        ("scroll", page("<div style='height:60px;width:150px;overflow:auto;border:1px solid'><div style='height:200px'>tall<div style='height:30px;overflow:hidden'><p>clipped</p><p>gone</p></div></div></div>")),
        ("forms", page("<form><label for=a>Name</label> <input id=a value=text> <input type=checkbox checked> <select><option>One<option>Two</select><br><textarea rows=2>area</textarea><button>Send</button></form>")),
        ("long", page(&long)),
    ]
}

fn dumps() -> String {
    let mut out = String::new();
    for (name, source) in pages() {
        let doc = crate::html::parse(&source);
        let dump = build_viewport(&doc, 400, 300, 1.0, &HashMap::new(), &HashMap::new()).dump();
        writeln!(out, "== {name}").unwrap();
        if name == "long" {
            // Too long to keep: its size, a checksum and its last lines.
            let sum = dump.bytes().fold(0xcbf2_9ce4_8422_2325u64, |sum, byte| (sum ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3));
            writeln!(out, "{} lines, checksum {sum:016x}", dump.lines().count()).unwrap();
            let tail: Vec<_> = dump.lines().rev().take(5).collect();
            for line in tail.iter().rev() { writeln!(out, "{line}").unwrap(); }
        } else {
            out.push_str(&dump);
        }
    }
    out
}

#[test]
fn layouts_equal_their_reference_dumps() {
    let (now, before) = (dumps(), REFERENCE.replace("\r\n", "\n"));
    let mut section = "";
    for (index, (now, before)) in now.lines().zip(before.lines()).enumerate() {
        if before.starts_with("== ") { section = before; }
        assert_eq!(now, before, "line {} in {section}", index + 1);
    }
    assert_eq!(now.lines().count(), before.lines().count());
}

/// Writes new references to the file named by CHEZCAT_LAYOUT_DUMP.
#[cfg(chezcat_probes)]
#[test]
fn write_reference_dumps() {
    if let Some(path) = std::env::var_os("CHEZCAT_LAYOUT_DUMP") { std::fs::write(path, dumps()).unwrap(); }
}
