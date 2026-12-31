//! An input script does the same with a page in its page process as with a
//! page that the browser holds itself.
use super::*;
use crate::desktop_startup::Views;
use crate::headless::{run, Outputs};
use std::collections::BTreeMap;
use std::path::PathBuf;

struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("chezcat-input-page-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("page.html"), PAGE).unwrap();
        std::fs::write(path.join("other.html"), "<!doctype html><title>Other</title><p>Another page").unwrap();
        std::fs::write(path.join("far.html"), "<!doctype html><title>Far</title><p>A page behind a long way").unwrap();
        Self(path)
    }

    /// Runs the script and gives its result with all files that it wrote.
    fn run(&self, name: &str, there: bool, script: &str) -> (Result<(), String>, BTreeMap<String, Vec<u8>>) {
        self.run_on(&self.0.join("page.html"), name, there, script)
    }

    fn run_on(&self, page: &std::path::Path, name: &str, there: bool, script: &str) -> (Result<(), String>, BTreeMap<String, Vec<u8>>) {
        let (file, folder) = (self.0.join(format!("{name}.tsv")), self.0.join(name));
        std::fs::write(&file, script).unwrap();
        let address = page.as_os_str().to_owned();
        let mut app = App::new();
        app.resize(640, 480);
        let result = if there {
            app.test_page_elsewhere();
            let views = Views { source: false, resources: false, find: None, scroll: 0, inspector: None, inspector_window: false, width: 640, height: 480, browser: None };
            run(app, Some(address), views, Outputs { picture: None, activity: None, source: None, script: Some((file, folder.clone())), wait: Duration::ZERO })
        } else {
            app.open_argument(&address);
            app.wait_for_load();
            app.run_input_script(&file, &folder)
        };
        let files = std::fs::read_dir(&folder).unwrap().map(|entry| {
            let path = entry.unwrap().path();
            (path.file_name().unwrap().to_str().unwrap().to_owned(), std::fs::read(&path).unwrap())
        });
        (result, files.collect())
    }
}
impl Drop for Folder { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

const PAGE: &str = r#"<!doctype html><title>Start</title><style>a{display:block}#far{margin-top:1500px}</style>
<input name=field value=old><input name=choice type=checkbox><button name=change type=button>Change</button>
<label><input name=second type=checkbox>Option</label><p id=out>nothing</p><p>Twice</p><p>Twice</p>
<a href="other.html" id=stay>Stay here</a><a href="other.html">Leave</a><a href="far.html" id=far>Far away</a><a href="other.html?query">Refused</a>
<div style="position:relative">Covered<div style="position:absolute;left:0;top:0;width:300px;height:60px;background:#dde"></div></div>
<script>
var out=document.getElementById('out'),n=0;
function tell(text){out.textContent=text+' '+(++n)}
document.querySelector('[name=change]').onclick=function(e){tell('changed '+e.isTrusted);setTimeout(function(){tell('later')},30)};
document.querySelector('[name=field]').oninput=function(){document.title=this.value};
document.querySelector('[name=second]').onchange=function(){tell('second '+this.checked)};
document.getElementById('stay').onclick=function(e){e.preventDefault();tell('stayed')};
</script>"#;

const SCRIPT: &str = "fill\tfield\tNew text 1\nsnapshot\tfilled\nclick\tchoice\nsnapshot-click\tbefore\tchange\nclick-text\tOption\nsnapshot\tclicked\n\
    link\tStay\nsnapshot\tstayed\nlink-target\tfar.h\nsnapshot\tarrived\nback\nwait\t60\nlink\tLeave\n";

fn text(files: &BTreeMap<String, Vec<u8>>, name: &str) -> String { String::from_utf8(files[name].clone()).unwrap() }

/// A report without times and without how the page came into its tab.
fn lines(report: &str) -> Vec<String> {
    report.lines().filter(|line| !line.contains(" ms") && !line.starts_with("Stage canvas=") && !line.starts_with("Evaluator root")).map(|line| {
        let words = line.split(' ').filter(|word| !["layout=", "layout_document=", "document=", "navigation_queued=", "navigation_committed="].iter().any(|start| word.starts_with(start)));
        words.collect::<Vec<_>>().join(" ")
    }).collect()
}

#[test]
fn an_input_script_does_the_same_on_a_page_elsewhere() {
    let folder = Folder::new("same");
    let (result, here) = folder.run("here", false, SCRIPT);
    result.unwrap();
    let (result, there) = folder.run("there", true, SCRIPT);
    result.unwrap_or_else(|error| panic!("{error}\n{}", text(&there, "input.log")));
    // The script reached what it was to reach.
    let log = text(&there, "input.log");
    for line in ["Typed control value: \"New text 1\"", "Primary link outcome=cancelled", "Primary link outcome=current", "All requested input actions completed"] {
        assert!(log.contains(line), "{line}: {log}");
    }
    assert!(text(&there, "02-filled.activity.txt").contains("Page title: New text 1"));
    assert!(text(&there, "04-before.layout.txt").contains("text=\"nothing\"") && text(&there, "06-clicked.layout.txt").contains("text=\"second\""));
    assert!(text(&there, "10-arrived.activity.txt").contains("Page title: Far") && text(&there, "10-arrived.activity.txt").contains("matched_press=1"));
    // Scrolling to the link and pressing it made no other layout.
    let number = |name: &str, line: &str| text(&there, name).lines().find(|text| text.starts_with(line)).unwrap()
        .split_once("layout=").unwrap().1.split(' ').next().unwrap().parse::<u64>().unwrap();
    assert_eq!(number("10-arrived.activity.txt", "Stage last_link_hit"), number("08-stayed.activity.txt", "Stage layout="));
    assert!(number("10-arrived.activity.txt", "Stage layout=") > number("08-stayed.activity.txt", "Stage layout="));
    assert_eq!(here.keys().collect::<Vec<_>>(), there.keys().collect::<Vec<_>>());
    for (name, bytes) in &here {
        if name.ends_with(".activity.txt") {
            assert_eq!(lines(&text(&there, name)), lines(&text(&here, name)), "{name}");
        } else if name.ends_with(".ppm") {
            assert!(*bytes == there[name], "{name} is another picture");
        } else {
            assert_eq!(text(&there, name), text(&here, name), "{name}");
        }
    }
}

#[test]
fn an_input_script_refuses_the_same_targets_on_a_page_elsewhere() {
    let folder = Folder::new("refused");
    for (at, (action, reason)) in [
        ("click\tnobody", "No rendered control named"), ("click-text\tTwice", "Ambiguous rendered text target."), ("click-text\tNowhere", "No exact rendered text target."),
        ("click-text\tCovered", "not an unobstructed visible hit target"), ("link\tNowhere", "No rendered link title containing"),
        ("link-target\tnowhere", "No rendered link target containing"), ("link\tRefused", "was not eligible or its release was refused"), ("media-surface", "video page is required"),
    ].into_iter().enumerate() {
        for there in [false, true] {
            let (result, files) = folder.run(&format!("{at}-{there}"), there, action);
            let error = result.unwrap_err();
            assert!(error.contains(reason), "{action} {there}: {error}");
            assert!(text(&files, "input.log").contains(&format!("FAILED: {error}")) && files.contains_key("failed.ppm"));
        }
    }
}

#[test]
fn waiting_lets_the_timers_of_a_page_elsewhere_run() {
    let folder = Folder::new("waiting");
    std::fs::write(folder.0.join("page.html"), "<title>0</title><p>x<script>var n=0;function step(){document.title=++n;setTimeout(step,100)}setTimeout(step,100)</script>").unwrap();
    let steps = |time: &str| {
        let (result, files) = folder.run(time, true, &format!("wait\t{time}\nsnapshot\tthen\n"));
        result.unwrap();
        text(&files, "02-then.activity.txt").split_once("Page title: ").unwrap().1.lines().next().unwrap().parse::<u32>().unwrap()
    };
    // After each action the timers get a quarter of a second.
    assert!(steps("0") <= 3);
    assert!(steps("1500") >= 6);
}

#[test]
fn filling_in_ends_when_the_control_gives_up_the_focus() {
    let folder = Folder::new("focus");
    std::fs::write(folder.0.join("page.html"), "<title>Start</title><input name=field onfocus=\"this.blur()\">").unwrap();
    for there in [false, true] {
        let (result, files) = folder.run(&format!("focus-{there}"), there, "fill\tfield\ttext\n");
        let error = result.unwrap_err();
        assert!(error == "Pointer click did not focus the control." && !text(&files, "input.log").contains("Typed control value"), "{there}: {error}");
    }
}

#[test]
fn a_page_that_ends_its_process_ends_the_input_script() {
    let folder = Folder::new("ends");
    std::fs::write(folder.0.join("page.html"), "<title>Start</title><button name=end type=button onclick=\"document.title='ends after this frame'\">End</button>").unwrap();
    let (result, files) = folder.run("ends", true, "click\tend\nsnapshot\tnever\n");
    let error = result.unwrap_err();
    assert!(error.contains("This page has ended unexpectedly."), "{error}");
    assert!(files.contains_key("navigation-failed.activity.txt") && !files.contains_key("02-never.activity.txt"));
}

#[test]
fn the_first_click_after_loading_reaches_a_page_with_a_sheet() {
    let folder = Folder::new("first");
    let (address, server, stop) = crate::headless::tests::serve("<!doctype html><title>Start</title><link rel=stylesheet href=/a.css><p>Text</p><button name=go type=button>Go</button><script>document.querySelector('button').onclick=function(){document.title='clicked'}</script>");
    let (file, output) = (folder.0.join("first.tsv"), folder.0.join("first"));
    std::fs::write(&file, "click\tgo\nsnapshot\tclicked\n").unwrap();
    let mut app = App::new();
    app.resize(640, 480);
    app.scripts_enabled = true;
    app.test_page_elsewhere();
    let views = Views { source: false, resources: false, find: None, scroll: 0, inspector: None, inspector_window: false, width: 640, height: 480, browser: None };
    let result = run(app, Some(address.clone().into()), views, Outputs { picture: None, activity: None, source: None, script: Some((file, output.clone())), wait: Duration::ZERO });
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = std::net::TcpStream::connect(address.trim_start_matches("http://").trim_end_matches('/'));
    server.join().unwrap();
    result.unwrap();
    let report = std::fs::read_to_string(output.join("02-clicked.activity.txt")).unwrap();
    assert!(report.contains("Page title: clicked"), "{report}");
}

#[test]
fn an_input_script_works_the_controls_of_a_video_file() {
    let folder = Folder::new("video");
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/fixtures");
    for file in ["scene-intra.ivf", "scene-av.mkv"] {
        let script = "snapshot\tfirst\nmedia\tSeek:2200\nwait\t100\nsnapshot\tmoved\nmedia\tStop\nwait\t100\nsnapshot\tstopped\n";
        let (result, here) = folder.run_on(&fixtures.join(file), &format!("here-{file}"), false, script);
        result.unwrap();
        let (result, there) = folder.run_on(&fixtures.join(file), &format!("there-{file}"), true, script);
        result.unwrap_or_else(|error| panic!("{file}: {error}"));
        let media = |report: &str| report.lines().filter(|line| line.starts_with("Local ") || line.starts_with("Media ") || line.starts_with("Audio ")).map(str::to_owned).collect::<Vec<_>>();
        for name in ["01-first", "04-moved", "07-stopped"] {
            let report = media(&text(&there, &format!("{name}.activity.txt")));
            assert!(report.iter().any(|line| line.starts_with("Media rendered rect=Some")), "{file} {name}: {report:?}");
            assert_eq!(report, media(&text(&here, &format!("{name}.activity.txt"))), "{file} {name}");
            assert!(there[&format!("{name}.ppm")] == here[&format!("{name}.ppm")], "{file} {name} is another picture");
        }
        assert!(there["01-first.ppm"] != there["04-moved.ppm"], "{file} shows the same frame");
    }
}

#[test]
fn keys_work_the_focused_controls_of_a_video_unless_the_page_cancels_them() {
    let folder = Folder::new("keys");
    std::fs::copy(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/fixtures/scene-intra.ivf"), folder.0.join("scene.ivf")).unwrap();
    for (name, script, playing) in [("free", "", false), ("held", "<script>onkeydown=function(event){event.preventDefault()}</script>", true)] {
        std::fs::write(folder.0.join("page.html"), format!("<!doctype html><title>Video</title><video src=scene.ivf controls width=300 height=200></video>{script}")).unwrap();
        for there in [false, true] {
            // Without the focus of the controls the key does nothing to the video.
            let (result, files) = folder.run(&format!("{name}-{there}"), there, "wait\t100\nmedia\tSeek:100\nmedia-surface\nkey\tSpace\nsnapshot\tstill\nmedia\tPlay\nkey\tSpace\nsnapshot\tpressed\n");
            result.unwrap_or_else(|error| panic!("{name} {there}: {error}"));
            let state = |file: &str| text(&files, file).lines().find(|line| line.starts_with("Media playing=")).unwrap().starts_with("Media playing=true");
            assert!(!state("05-still.activity.txt"), "{name} {there}");
            assert_eq!(state("08-pressed.activity.txt"), playing, "{name} {there}");
        }
    }
}
