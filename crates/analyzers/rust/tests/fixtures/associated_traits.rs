#![allow(dead_code)]
struct Value(u8);
impl Default for Value { fn default() -> Self { Self(7) } }
fn implicit() -> u8 {
    Value::default().0 // @call associated-default | Value::default | inferred | corpus@bin::<Value as Default>::default
}
trait Build { fn make() -> Self; }
impl Build for Value { fn make() -> Self { Self(9) } }
fn local_trait() -> u8 {
    Value::make().0 // @call associated-local | Value::make | inferred | corpus@bin::<Value as Build>::make
}
mod hidden {
    pub trait Build { fn make() -> Self; }
    impl Build for super::Value { fn make() -> Self { Self(11) } }
}
mod renamed {
    use crate::hidden::Build as Factory;
    pub fn run() -> u8 {
        crate::Value::make().0 // @call associated-renamed | crate::Value::make | inferred | corpus@bin::hidden::<super::Value as Build>::make
    }
}
struct Inherent;
impl Inherent { fn default() -> u8 { 13 } }
impl Default for Inherent { fn default() -> Self { Self } }
fn inherent() -> u8 {
    Inherent::default() // @call associated-inherent | Inherent::default | exact | corpus@bin::Inherent::default
}
fn main() {
    assert_eq!(implicit(), 7);
    assert_eq!(local_trait(), 9);
    assert_eq!(renamed::run(), 11);
    assert_eq!(inherent(), 13);
}
