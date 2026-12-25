#![allow(dead_code)]
use std::marker::Copy as Duplicate;
struct Standard<T>(T);
impl<T: std::marker::Copy> Standard<T> { fn read(&self) -> u8 { 2 } }
type StandardAlias<'a> = Standard<&'a u8>;
fn standard(value: &StandardAlias<'_>) -> u8 {
    value.read() // @call qualified-std-copy | value.read | inferred | corpus@bin::Standard::read
}
struct Core<T>(T);
impl<T: core::marker::Copy> Core<T> { fn read(&self) -> u8 { 3 } }
type CoreAlias<'a> = Core<&'a u8>;
fn core_copy(value: &CoreAlias<'_>) -> u8 {
    value.read() // @call qualified-core-copy | value.read | inferred | corpus@bin::Core::read
}
struct Renamed<T>(T);
impl<T: Duplicate> Renamed<T> { fn read(&self) -> u8 { 4 } }
type RenamedAlias<'a> = Renamed<&'a u8>;
fn renamed(value: &RenamedAlias<'_>) -> u8 {
    value.read() // @call renamed-copy | value.read | inferred | corpus@bin::Renamed::read
}
fn local() -> u8 {
    use core::marker::Copy as LocalCopy;
    struct Value<T>(T);
    impl<T: LocalCopy> Value<T> { fn read(&self) -> u8 { 5 } }
    type Alias<'a> = Value<&'a u8>;
    fn run(value: &Alias<'_>) -> u8 {
        value.read() // @call block-renamed-copy | value.read | inferred | corpus@bin::local::Value::read
    }
    run(&Value(&1))
}
mod shadow {
    mod std { pub mod marker { pub trait Copy {} } }
    trait Read { fn read(&self) -> u8; }
    pub struct Value<T>(pub T);
    impl<T: std::marker::Copy> Value<T> { fn read(&self) -> u8 { 6 } }
    impl<T> Read for Value<T> { fn read(&self) -> u8 { 7 } }
    type Alias<'a> = Value<&'a u8>;
    pub fn run(value: &Alias<'_>) -> u8 {
        value.read() // @call shadowed-std-copy-limit | value.read | inferred | corpus@bin::shadow::<Value as Read>::read
    }
    pub struct Absolute<T>(pub T);
    impl<T: ::std::marker::Copy> Absolute<T> { fn read(&self) -> u8 { 8 } }
    type AbsoluteAlias<'a> = Absolute<&'a u8>;
    pub fn absolute(value: &AbsoluteAlias<'_>) -> u8 {
        value.read() // @call absolute-copy | value.read | inferred | corpus@bin::shadow::Absolute::read
    }
}
fn main() {
    assert_eq!(standard(&Standard(&1)), 2);
    assert_eq!(core_copy(&Core(&1)), 3);
    assert_eq!(renamed(&Renamed(&1)), 4);
    assert_eq!(local(), 5);
    assert_eq!(shadow::run(&shadow::Value(&1)), 7);
    assert_eq!(shadow::absolute(&shadow::Absolute(&1)), 8);
}
