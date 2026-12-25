mod model {
    pub struct Value;
}
mod behavior {
    use crate::model::Value as Renamed;
    impl Renamed {
        pub fn make() -> u32 { 7 }
    }
}
mod other {
    pub struct Value;
    impl Value {
        pub fn make() -> u32 { 11 }
    }
}
mod qualified {
    impl crate::model::Value {
        pub fn second() -> u32 { 13 }
    }
}
use model::Value;
use model::Value as Alias;
fn main() {
    let a = Value::make(); // @call imported | Value::make | inferred | corpus@bin::behavior::Renamed::make
    let b = Alias::make(); // @call alias | Alias::make | inferred | corpus@bin::behavior::Renamed::make
    let c = model::Value::make(); // @call qualified | model::Value::make | inferred | corpus@bin::behavior::Renamed::make
    let d = other::Value::make(); // @call other | other::Value::make | exact | corpus@bin::other::Value::make
    let e = Value::second(); // @call full_impl | Value::second | inferred | corpus@bin::qualified::crate::model::Value::second
    assert_eq!((a, b, c, d, e), (7, 7, 7, 11, 13));
}
