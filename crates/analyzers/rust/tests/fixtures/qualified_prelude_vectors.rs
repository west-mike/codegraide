#![allow(dead_code)]
fn generic<Vec: From<u8>>() -> Vec {
    Vec::from(1) // @call generic-from | Vec::from | dynamic | -
}
fn raw_generic<r#Vec: From<u8>>() -> Vec {
    Vec::from(2) // @call raw-generic-from | Vec::from | dynamic | -
}
mod local {
    pub struct Vec(pub u8);
    impl Vec { fn from(value: u8) -> Self { Self(value) } }
    pub fn run() -> u8 {
        Vec::from(3).0 // @call local-from | Vec::from | exact | corpus@bin::local::Vec::from
    }
}
fn main() {
    let values = Vec::from([1, 2]); // @call prelude-from | Vec::from | external | -
    let pairs = Vec::<(String, String)>::new(); // @call prelude-generic-new | Vec::<(String, String)>::new | external | -
    assert_eq!(values, [1, 2]);
    assert!(pairs.is_empty());
    assert_eq!(generic::<u16>(), 1);
    assert_eq!(raw_generic::<u16>(), 2);
    assert_eq!(local::run(), 3);
}
