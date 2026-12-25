#![allow(dead_code)]
fn generic<String: From<u8>>() -> String {
    String::from(1) // @call generic-from | String::from | dynamic | -
}
fn raw_generic<r#String: From<u8>>() -> String {
    String::from(2) // @call raw-generic-from | String::from | dynamic | -
}
mod local {
    pub struct String(pub u8);
    impl String { fn from(value: u8) -> Self { Self(value) } }
    pub fn run() -> u8 {
        String::from(3).0 // @call local-from | String::from | exact | corpus@bin::local::String::from
    }
}
fn main() {
    let text = String::from("value"); // @call prelude-from | String::from | external | -
    let bytes = String::from_utf8(vec![65]); // @call prelude-from-utf8 | String::from_utf8 | external | -
    assert_eq!(text, "value");
    assert_eq!(bytes.unwrap(), "A");
    assert_eq!(generic::<u16>(), 1);
    assert_eq!(raw_generic::<u16>(), 2);
    assert_eq!(local::run(), 3);
}
