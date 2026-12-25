fn target() -> u8 { 1 }
mod other {
    pub fn target() -> u8 { 2 }
    pub struct Worker;
    impl Worker { pub fn new() -> Self { Self } }
}
fn main() {
    let before = target(); // @call before-local-import | target | exact | corpus@bin::target
    let inner = {
        let value = target(); // @call hoisted-local-import | target | exact | corpus@bin::other::target
        use crate::other::target;
        let closure = || target(); // @call closure-local-import | target | exact | corpus@bin::other::target
        assert_eq!(closure(), 2);
        value
    };
    let after = target(); // @call after-local-import | target | exact | corpus@bin::target
    {
        use crate::other as alias;
        let _ = alias::target(); // @call local-module-alias | alias::target | exact | corpus@bin::other::target
        use crate::other::Worker;
        let _ = Worker::new(); // @call local-type-import | Worker::new | exact | corpus@bin::other::Worker::new
    }
    {
        use crate::other::target as Some;
        let _ = Some(); // @call local-prelude-shadow | Some | exact | corpus@bin::other::target
    }
    let _ = Some(9); // @call restored-prelude | Some | external | -
    assert_eq!((before, inner, after), (1, 2, 1));
}
