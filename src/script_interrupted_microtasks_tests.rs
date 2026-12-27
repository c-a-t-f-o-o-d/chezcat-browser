use super::*;
use crate::javascript::ExecutionInterrupt;

const HELP: &str = "var log=[];function mark(name){log.push(name+'+');for(var i=0;i<400;i++);log.push(name+'-')}\
function watch(name,kind){var o=new MutationObserver(function(list){var n=0;list.forEach(function(r){n+=r.addedNodes.length});mark(name+n)});o.observe(document.body,kind||{childList:true});return o}\
function add(n){for(var i=0;i<n;i++)document.body.appendChild(document.createElement('i'))}";

fn page() -> (Document, Forms, Page) {
    let mut doc = crate::html::parse("<body><p>p</p>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::new();
    let outcome = page.start(&mut doc, &mut forms, &[]);
    assert_eq!(outcome.errors, 0, "{}", page.report());
    assert_eq!(page.console_eval(&mut doc, &mut forms, HELP).errors, 0, "{}", page.report());
    (doc, forms, page)
}

fn log(doc: &mut Document, forms: &mut Forms, page: &mut Page) -> String {
    let result = page.console_eval(doc, forms, "document.title=log.join(' ')");
    assert_eq!(result.errors, 0, "{}", page.report());
    doc.title.clone()
}

/// The callbacks that began, and those of them that did not end.
fn read(log: &str) -> (Vec<&str>, Vec<&str>) {
    let began: Vec<_> = log.split(' ').filter_map(|word| word.strip_suffix('+')).collect();
    let cut = began.iter().copied().filter(|name| !log.split(' ').any(|word| word.strip_suffix('-') == Some(name))).collect();
    (began, cut)
}

/// Interrupt the turn of a script at its first check, its second and so on. Each
/// time the next turns run what is left. Returns how many places there were.
fn everywhere(setup: &str, script: &str, check: impl Fn(u64, &str)) -> u64 {
    for place in 0.. {
        let (mut doc, mut forms, mut page) = page();
        assert_eq!(page.console_eval(&mut doc, &mut forms, setup).errors, 0, "{}", page.report());
        page.set_execution_interrupt(ExecutionInterrupt::after_checks(place));
        page.console_eval(&mut doc, &mut forms, script);
        let interrupted = page.execution_interrupted();
        page.set_execution_interrupt(ExecutionInterrupt::new());
        let mut turns = 0;
        while page.next_timer_deadline().is_some_and(|due| due <= Instant::now()) {
            page.poll_timer(&mut doc, &mut forms);
            turns += 1;
            assert!(turns < 9, "the page has nothing to do at place {place}");
        }
        assert!(!page.runtime.has_queued_microtasks(), "place {place}");
        check(place, &log(&mut doc, &mut forms, &mut page));
        if !interrupted { return place; }
    }
    unreachable!()
}

#[test]
fn an_interruption_ends_one_callback_and_no_other() {
    let names = ["a", "b", "x3", "y3", "c", "d", "t"];
    let places = everywhere("var x=watch('x'),y=watch('y')",
        "queueMicrotask(function(){mark('a')});Promise.resolve().then(function(){mark('b')});add(3);queueMicrotask(function(){mark('c');queueMicrotask(function(){mark('d')})});setTimeout(function(){mark('t')},0);log.push('end')",
        |place, log| {
            let (began, cut) = read(log);
            if !log.starts_with("end") {
                // The script itself was cut. What it had queued runs.
                assert!(cut.is_empty(), "place {place}: {log}");
                assert!(names.iter().filter(|name| began.contains(name)).count() <= began.len(), "place {place}: {log}");
                return;
            }
            assert!(cut.len() <= 1, "place {place}: {log}");
            // A callback can end before its first statement. Without `c` there is no `d`.
            let missing: Vec<_> = names.iter().copied().filter(|name| !began.contains(name)).collect();
            let lost = missing.len() + cut.len();
            let chained = missing.contains(&"d") && (missing.contains(&"c") || cut.contains(&"c"));
            assert!(lost <= 1 + usize::from(chained), "place {place}: {log}");
            let mut rest = names.iter();
            assert!(began.iter().all(|name| rest.any(|next| next == name)), "place {place}: {log}");
        });
    assert!(places > 12, "{places}");
}

#[test]
fn a_script_that_is_interrupted_keeps_what_it_has_queued() {
    let (mut doc, mut forms, mut page) = page();
    page.set_execution_interrupt(ExecutionInterrupt::after_checks(500));
    let outcome = page.console_eval(&mut doc, &mut forms,
        "watch('x');Promise.reject(1).catch(function(){mark('caught')});add(2);queueMicrotask(function(){mark('q')});for(;;);");
    assert_eq!(outcome.errors, 1, "{}", page.report());
    // The same turn does not go on, and neither does a turn that is interrupted.
    assert!(page.poll_timer(&mut doc, &mut forms).is_none());
    page.set_execution_interrupt(ExecutionInterrupt::new());
    assert!(page.next_timer_deadline().is_some_and(|due| due <= Instant::now()));
    assert_eq!(page.poll_timer(&mut doc, &mut forms).unwrap().errors, 0, "{}", page.report());
    assert_eq!(log(&mut doc, &mut forms, &mut page), "caught+ caught- x2+ x2- q+ q-");
    assert!(page.next_timer_deadline().is_none());
}

#[test]
fn a_reached_limit_still_ends_everything_that_is_queued() {
    let (mut doc, mut forms, mut page) = page();
    page.begin_job();
    page.runtime.constrain_job(20_000, 1 << 20, 1 << 20, Instant::now() + Duration::from_secs(9));
    page.runtime.execute("watch('x');add(1);queueMicrotask(function(){mark('q')});for(;;);",
        &mut Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state }).unwrap_err();
    assert!(!page.runtime.has_queued_microtasks());
    assert!(page.next_timer_deadline().is_none());
    assert_eq!(log(&mut doc, &mut forms, &mut page), "");
}

#[test]
fn a_page_that_ends_its_callbacks_forgets_what_an_interruption_left() {
    let (mut doc, mut forms, mut page) = page();
    page.set_execution_interrupt(ExecutionInterrupt::after_checks(500));
    page.console_eval(&mut doc, &mut forms, "queueMicrotask(function(){mark('q')});for(;;);");
    page.stop_timers("The page is over.");
    page.set_execution_interrupt(ExecutionInterrupt::new());
    assert!(!page.runtime.has_queued_microtasks() && page.next_timer_deadline().is_none());
}

/// https://dom.spec.whatwg.org/#notify-mutation-observers
#[test]
fn observers_are_called_in_the_order_of_their_creation() {
    let (mut doc, mut forms, mut page) = page();
    let mut eval = |source: &str| {
        let outcome = page.console_eval(&mut doc, &mut forms, source);
        assert_eq!(outcome.errors, 0, "{}", page.report());
        page.object_slots_for_test().1
    };
    eval("var kept=[],junk=[];function one(n){var o=new MutationObserver(function(){log.push(n)});o.observe(document.body,{childList:true});kept.push(o)}\
for(var i=0;i<3000;i++)junk.push({});for(var n=0;n<20;n++)one(n);junk=null");
    // Objects that nothing keeps make room for later observers.
    let turns = (0..200).take_while(|_| eval("for(var i=0;i<500;i++)({})") < 1000).count();
    assert!(turns < 200, "no room was made");
    eval("for(var n=20;n<40;n++)one(n);add(1)");
    assert_eq!(log(&mut doc, &mut forms, &mut page), (0..40).map(|n| n.to_string()).collect::<Vec<_>>().join(" "));
}

#[test]
fn an_exception_of_an_observer_does_not_hold_back_the_others() {
    let (mut doc, mut forms, mut page) = page();
    let outcome = page.console_eval(&mut doc, &mut forms, "watch('x');new MutationObserver(function(){add(1);throw new Error('one')}).observe(document.body.firstChild,{attributes:true});\
watch('y');queueMicrotask(function(){mark('q')});document.body.firstChild.title='t';add(2)");
    assert_eq!(outcome.errors, 1, "{}", page.report());
    // What the callback adds reaches the later observer in the same delivery.
    assert_eq!(log(&mut doc, &mut forms, &mut page), "q+ q- x2+ x2- y3+ y3- x1+ x1-");
}
