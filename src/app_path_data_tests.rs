//! Pages whose scripts read and write the segments of a path.
use super::*;

const PAGE: &str = "<!doctype html><style>body{margin:0;background:#fff}svg{position:absolute;left:0;width:300px;height:100px}path{fill:none;stroke:#f00;stroke-width:3}</style>
<svg style='top:0'><path id=a d='m10 60c20-60 40-60 60 0s40 60 60 0q15-40 30 0t30 0a20 30 20 1 1 40 20H260v10z'/></svg>
<svg style='top:100px'><path id=b /></svg><svg style='top:200px'><path id=c d='M0 50H300'/></svg>
<script>var $=function(id){return document.getElementById(id)};$('b').setPathData($('a').getPathData({normalize:true}));
var list=$('c').getPathData();list[1].values[0]=100;$('c').setPathData(list.concat({type:'v',values:[40]}));document.title=$('c').getAttribute('d')+' '+$('b').getPathData().map(function(s){return s.type}).join('')</script>";

#[test]
fn written_segments_are_drawn_and_four_commands_draw_the_same() {
    let path = std::env::temp_dir().join(format!("chezcat-path-data-{}.html", std::process::id()));
    std::fs::write(&path, PAGE).unwrap();
    let mut app = App::new();
    app.resize(400, 420);
    app.set_javascript_enabled(true);
    app.open(&path);
    let _ = std::fs::remove_file(&path);
    assert!(!app.failed && !app.is_loading(), "{}", app.status);
    assert_eq!(app.document.title, "M 0 50 H 100 v 40 MCCCCCCLLZ", "{}", app.scripting.as_ref().unwrap().report());
    let (canvas, top) = (app.draw(), app.content_top() as usize);
    let green = |x: usize, y: usize| canvas.pixels[(top + y) * canvas.width + x] >> 8 & 255;
    let (mut drawn, mut apart, mut arc) = (0, 0, 0);
    for (x, y) in (0..100).flat_map(|y| (0..300).map(move |x| (x, y))) {
        let (own, other) = (green(x, y), green(x, y + 100));
        drawn += usize::from(own < 128);
        // The arc starts at 190, and its stroke is 3 wide.
        if (188..240).contains(&x) { arc = arc.max(own.abs_diff(other)); } else { apart = apart.max(own.abs_diff(other)); }
    }
    // Arcs and curves are drawn as short lines that stay within 0.15 pixels, so
    // an arc and its curves are 0.3 pixels apart at most. All else is the same.
    assert!(drawn > 1_000 && apart == 0 && arc <= 76, "{drawn} {apart} {arc}");
    // The line was cut to a third and got a corner.
    assert!(green(50, 250) < 20 && green(100, 270) < 20);
    assert_eq!((green(150, 250), green(100, 230)), (255, 255));
}
