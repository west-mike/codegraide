mod model { pub struct Value; }
mod behavior { impl super::model::Value { pub fn choose(&self) -> u32 { 1 } } }
#[fixture_macros::rename] mod contracts {

    pub trait Take {  fn choose(self) -> u32 where Self: Sized { 9 } }
    impl Take for super::model::Value {}
}
fn run(value: model::Value) -> u32 {
    use self::contracts::Take;
    value.choose() // @call attribute | value.choose | dynamic | -
}
pub fn check() { assert_eq!(run(model::Value), 1); }
