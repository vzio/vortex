use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;

use crate::{dispatch, dispatch_mut, events, register_event, register_hook};
#[test]
fn smoke_test() {
    events! {
        Event1 { content: String }
        Event2 { content: usize }
    }
    register_event::<Event1>();
    register_event::<Event2>();

    // setup hooks
    let res1: Arc<Mutex<String>> = Arc::default();
    let acc = Arc::clone(&res1);
    register_hook!(move |event: &mut Event1| {
        acc.lock().push_str(&event.content);
        Ok(())
    });
    let res2: Arc<AtomicUsize> = Arc::default();
    let acc = Arc::clone(&res2);
    register_hook!(move |event: &mut Event2| {
        acc.fetch_add(event.content, Ordering::Relaxed);
        Ok(())
    });

    // triggers events
    let thread = std::thread::spawn(|| {
        for i in 0..1000 {
            dispatch(Event2 { content: i });
        }
    });
    std::thread::sleep(Duration::from_millis(1));
    dispatch(Event1 {
        content: "foo".to_owned(),
    });
    dispatch(Event2 { content: 42 });
    dispatch(Event1 {
        content: "bar".to_owned(),
    });
    dispatch(Event1 {
        content: "hello world".to_owned(),
    });
    thread.join().unwrap();

    // check output
    assert_eq!(&**res1.lock(), "foobarhello world");
    assert_eq!(
        res2.load(Ordering::Relaxed),
        42 + (0..1000usize).sum::<usize>()
    );
}

#[test]
fn a_hook_with_a_condition_runs_when_it_holds() {
    events! {
        Event3 { count: usize }
    }
    register_event::<Event3>();
    let order: Arc<Mutex<Vec<(&str, usize)>>> = Arc::default();
    let first = Arc::clone(&order);
    register_hook!(if event.count > 1; move |event: &mut Event3| {
        first.lock().push(("above one", event.count));
        event.count *= 10;
        Ok(())
    });
    let second = Arc::clone(&order);
    register_hook!(move |event: &mut Event3| {
        second.lock().push(("always", event.count));
        Ok(())
    });
    dispatch(Event3 { count: 1 });
    let mut event = Event3 { count: 2 };
    dispatch_mut(&mut event);
    assert_eq!(event.count, 20);
    // in the order they were registered, each seeing what the one before did to the event
    assert_eq!(
        *order.lock(),
        [("always", 1), ("above one", 2), ("always", 20)]
    );
}
