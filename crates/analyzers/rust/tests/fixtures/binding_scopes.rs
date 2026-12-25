#![allow(dead_code, unused_variables)]

fn target() -> u8 { 1 }
fn replacement() -> u8 { 2 }

fn conditional(value: Option<fn() -> u8>) {
    if let Some(target) = value {
        let actual = target(); // resolution: dynamic // @call binding-1 | target | dynamic | -
        assert_eq!(actual, 2);
    } else {
        let actual = target(); // resolution: exact // @call binding-2 | target | exact | corpus@bin::target
        assert_eq!(actual, 1);
    }
    let actual = target(); // resolution: exact // @call binding-3 | target | exact | corpus@bin::target
    assert_eq!(actual, 1);
}

fn captured(target: fn() -> u8) {
    let closure = || target(); // resolution: dynamic // @call binding-4 | target | dynamic | -
    assert_eq!(closure(), 2);
    fn nested() -> u8 { crate::target() }
    assert_eq!(nested(), 1);
}

fn local_capture() {
    let target = replacement;
    let closure = || target(); // resolution: dynamic // @call binding-5 | target | dynamic | -
    assert_eq!(closure(), 2);
}

fn loop_scope() {
    for target in [target as fn() -> u8] {
        let actual = target(); // resolution: dynamic // @call binding-6 | target | dynamic | -
        assert_eq!(actual, 1);
    }
    let mut value = Some(replacement as fn() -> u8);
    while let Some(target) = value.take() {
        let actual = target(); // resolution: dynamic // @call binding-7 | target | dynamic | -
        assert_eq!(actual, 2);
    }
}

struct Holder { target: fn() -> u8 }
fn renamed_field() {
    let Holder { target: other } = Holder { target: replacement };
    let actual = target(); // resolution: exact // @call binding-8 | target | exact | corpus@bin::target
    assert_eq!(actual, 1);
    let Holder { target } = Holder { target: replacement };
    let actual = target(); // resolution: dynamic // @call binding-9 | target | dynamic | -
    assert_eq!(actual, 2);
}

fn main() {
    conditional(Some(replacement));
    conditional(None);
    captured(replacement);
    local_capture();
    loop_scope();
    renamed_field();
}
