mod model {
    pub struct Value(pub u32);
    pub struct Generic<T>(pub T);
}
mod behavior {
    use crate::model::{Generic, Value as Renamed};
    impl Renamed {
        pub fn read(&self) -> u32 { self.0 }
        pub fn bump(&mut self) { self.0 += 1; }
        pub fn via_self(&self) -> u32 {
            self.read() // @call self_shared | self.read | inferred | corpus@bin::behavior::Renamed::read
        }
        pub fn via_mut(&mut self) {
            self.bump(); // @call self_mut | self.bump | inferred | corpus@bin::behavior::Renamed::bump
        }
        pub fn adjusted(&mut self) -> u32 { 99 }
    }
    impl<T> Generic<T> {
        pub fn ping(&self) -> u32 { 3 }
        pub fn via_generic(&self) -> u32 {
            self.ping() // @call generic_self | self.ping | inferred | corpus@bin::behavior::Generic::ping
        }
    }
}
trait Competing {
    fn read(&self) -> u32;
    fn adjusted(&self) -> u32;
}
impl Competing for model::Value {
    fn read(&self) -> u32 { 77 }
    fn adjusted(&self) -> u32 { 55 }
}
use model::Value;
use model::Value as Alias;
fn shared(value: &Value) -> u32 {
    value.read() // @call shared | value.read | inferred | corpus@bin::behavior::Renamed::read
}
fn mutable(value: &mut Value) {
    value.bump(); // @call mutable | value.bump | inferred | corpus@bin::behavior::Renamed::bump
}
fn alias(value: &Alias) -> u32 {
    value.read() // @call alias | value.read | inferred | corpus@bin::behavior::Renamed::read
}
fn adjusted(value: &Value) -> u32 {
    value.adjusted()
}
fn main() {
    let mut value = Value(7);
    assert_eq!(shared(&value), 7);
    mutable(&mut value);
    assert_eq!(alias(&value), 8);
    assert_eq!(value.via_self(), 8);
    value.via_mut();
    assert_eq!(value.0, 9);
    assert_eq!(model::Generic(0).via_generic(), 3);
    assert_eq!(adjusted(&value), 55);
}
