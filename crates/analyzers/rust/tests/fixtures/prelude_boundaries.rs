#![allow(dead_code, non_snake_case)]

fn standard() -> Option<u8> {
    Some(3) // @call prelude-some | Some | external | -
}
fn explicit() -> Option<u8> {
    ::std::option::Option::Some(4) // @call absolute-standard | ::std::option::Option::Some | external | -
}
mod local {
    fn Some(value: u8) -> u8 { value }
    pub fn run() -> u8 {
        Some(5) // @call shadowed-prelude | Some | exact | corpus@bin::local::Some
    }
}
#[no_implicit_prelude]
mod disabled {
    fn Some(value: u8) -> u8 { value }
    pub fn run() -> u8 {
        Some(6) // @call disabled-prelude | Some | exact | corpus@bin::disabled::Some
    }
}
fn constructors() {
    let _: Result<u8, u8> = Ok(1); // @call prelude-ok | Ok | external | -
    let _: Result<u8, u8> = Err(2); // @call prelude-err | Err | external | -
    let _: Vec<u8> = Vec::new(); // @call prelude-vec | Vec::new | external | -
    let _ = String::new(); // @call prelude-string | String::new | external | -
    let _ = Box::new(3); // @call prelude-box | Box::new | external | -
}
trait Make { fn new() -> Self; }
impl Make for u8 { fn new() -> Self { 7 } }
fn generic<Vec: Make>() -> Vec {
    Vec::new() // @call generic-prelude-name | Vec::new | dynamic | -
}
mod inner_disabled {
    #![no_implicit_prelude]
    fn Some(value: u8) -> u8 { value }
    pub fn run() -> u8 {
        Some(8) // @call inner-disabled-local | Some | exact | corpus@bin::inner_disabled::Some
    }
}
fn main() {
    constructors();
    assert_eq!(generic::<u8>(), 7);
    assert_eq!(inner_disabled::run(), 8);
    assert_eq!(standard(), Some(3));
    assert_eq!(explicit(), Some(4));
    assert_eq!(local::run(), 5);
    assert_eq!(disabled::run(), 6);
}
