#![allow(dead_code)]
trait Read { fn read(&self) -> u8; }
struct Value<T>(T);
impl<T: Copy> Value<T> { fn read(&self) -> u8 { 4 } }
impl<T> Read for Value<T> { fn read(&self) -> u8 { 7 } }
type Shared<'a> = Value<&'a u8>;
type Mutable<'a> = Value<&'a mut u8>;
fn shared(value: &Shared<'_>) -> u8 {
    value.read() // @call shared-copy-bound | value.read | inferred | corpus@bin::Value::read
}
fn mutable(value: &Mutable<'_>) -> u8 {
    value.read() // @call mutable-not-copy | value.read | inferred | corpus@bin::<Value as Read>::read
}
mod shadow {
    use super::Read;
    trait Copy {}
    pub struct Value<T>(pub T);
    impl<T: Copy> Value<T> { fn read(&self) -> u8 { 4 } }
    impl<T> Read for Value<T> { fn read(&self) -> u8 { 9 } }
    type Alias<'a> = Value<&'a u8>;
    pub fn run(value: &Alias<'_>) -> u8 {
        value.read() // @call custom-copy-bound-limit | value.read | inferred | corpus@bin::shadow::<Value as Read>::read
    }
}
fn main() {
    assert_eq!(shared(&Value(&1)), 4);
    assert_eq!(mutable(&Value(&mut 1)), 7);
    assert_eq!(shadow::run(&shadow::Value(&1)), 9);
}
