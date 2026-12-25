use armr_android::{Activity, Event::*, LifecycleError as E, Phase};
#[test]
fn start_pause_background_recreate_clean_stop() {
    let mut a = Activity::new(7);
    for e in [
        Create,
        Start,
        InputQueueCreated(5),
        WindowCreated(2),
        WindowResized(2, 640, 480),
        Focus(true),
        Resume,
    ] {
        a.transition(7, e).unwrap();
    }
    assert!(a.accepts_pointer_input());
    a.transition(7, Pause).unwrap();
    assert!(!a.accepts_pointer_input());
    a.transition(7, Stop).unwrap();
    assert_eq!(a.transition(7, Destroy), Err(E::LiveResource));
    for e in [
        Focus(false),
        WindowDestroyed(2),
        InputQueueDestroyed(5),
        Start,
        Resume,
        WindowCreated(4),
        InputQueueCreated(11),
        Focus(true),
    ] {
        a.transition(7, e).unwrap();
    }
    assert_eq!(a.window_size(), None);
    assert!(a.accepts_pointer_input());
    for e in [
        Pause,
        WindowDestroyed(4),
        InputQueueDestroyed(11),
        Stop,
        Destroy,
    ] {
        a.transition(7, e).unwrap();
    }
    assert_eq!(a.phase(), Phase::Destroyed);
    assert!(!a.accepts_pointer_input());
    assert_eq!(a.transition(7, Create), Err(E::WrongPhase));
}
#[test]
fn invalid_transitions_leave_state_unchanged() {
    let mut a = Activity::new(3);
    assert_eq!(a.transition(4, Create), Err(E::WrongThread));
    assert_eq!(a.phase(), Phase::New);
    for e in [
        Create,
        Start,
        Resume,
        WindowCreated(9),
        WindowResized(9, 800, 480),
    ] {
        a.transition(3, e).unwrap();
    }
    for (e, why) in [
        (Resume, E::WrongPhase),
        (WindowCreated(2), E::UnexpectedResource),
        (WindowDestroyed(2), E::UnexpectedResource),
        (WindowResized(9, 0, 6), E::InvalidGeometry),
        (InputQueueCreated(0), E::UnexpectedResource),
        (Stop, E::WrongPhase),
    ] {
        let old = a;
        assert_eq!(a.transition(3, e), Err(why));
        assert_eq!(a, old);
    }
}
#[test]
fn stopped_not_destroyed_or_reentrant() {
    let mut a = Activity::new(19);
    for e in [Create, Start, Stop, LowMemory, ConfigurationChanged] {
        a.transition(19, e).unwrap();
    }
    assert_eq!(a.phase(), Phase::Stopped);
    a.transition(19, Destroy).unwrap();
    assert_eq!(a.transition(19, LowMemory), Err(E::WrongPhase));
}
