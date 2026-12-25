fn target() -> u8 { 1 }
fn run() {
    let before = target(); // @call before-block | target | exact | corpus@bin::target
    let inner = {
        let value = target(); // @call block-hoisted-item | target | exact | corpus@bin::run::target
        fn target() -> u8 { 2 }
        value
    };
    let after = target(); // @call after-block | target | exact | corpus@bin::target
    let closure = || target(); // @call closure-after-block | target | exact | corpus@bin::target
    assert_eq!((before, inner, after, closure()), (1, 2, 1, 1));
}
fn main() { run(); }
