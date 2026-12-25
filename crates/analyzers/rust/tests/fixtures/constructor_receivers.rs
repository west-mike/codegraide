mod model {
    pub struct Plain {}
    pub struct Value {}
    pub struct Generic<T> { pub value: T }
}
mod behavior {
    use crate::model::{Plain, Value, Generic};
    impl Plain { pub fn read(&self) -> u32 { 1 } }
    impl Value {
        pub fn read(&self) -> u32 { 1 }
        pub fn touch(&mut self) -> u32 { 2 }
    }
    impl<T> Generic<T> {
        pub fn read(&self) -> u32 { 4 }
        pub fn build(value: T) -> u32 {
            let local = Self { value };
            local.read() // @call generic_self | local.read | inferred | corpus@bin::behavior::Generic::read
        }
    }
}
trait Take { fn read(self) -> u32; }
impl Take for model::Value { fn read(self) -> u32 { 3 } }
use model::{Plain, Value};
fn plain() -> u32 {
    let local = Plain {};
    local.read() // @call plain | local.read | inferred | corpus@bin::behavior::Plain::read
}
fn owned() -> u32 {
    let local = Value {};
    local.read() // @call value_trait | local.read | inferred | corpus@bin::<model::Value as Take>::read
}
fn borrowed() -> u32 {
    let local = &Value {};
    local.read() // @call borrowed | local.read | inferred | corpus@bin::behavior::Value::read
}
fn mutable() -> u32 {
    let local = &mut Value {};
    local.touch() // @call mutable | local.touch | inferred | corpus@bin::behavior::Value::touch
}
fn annotated() -> u32 {
    let local: &Value = &Value {};
    local.read() // @call annotated | local.read | inferred | corpus@bin::behavior::Value::read
}
fn factory() -> Plain { Plain {} }
fn annotated_factory() -> u32 {
    let local: Plain = factory();
    local.read() // @call annotated_factory | local.read | inferred | corpus@bin::behavior::Plain::read
}
fn nested() -> u32 {
    let local = &&Value {};
    local.read()
}
fn main() {
    assert_eq!(plain(), 1);
    assert_eq!(owned(), 3);
    assert_eq!(borrowed(), 1);
    assert_eq!(mutable(), 2);
    assert_eq!(annotated(), 1);
    assert_eq!(annotated_factory(), 1);
    assert_eq!(model::Generic::build(0), 4);
    assert_eq!(nested(), 1);
}
