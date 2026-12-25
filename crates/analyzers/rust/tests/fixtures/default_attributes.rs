mod model { pub struct Value; }
mod behavior { impl crate::model::Value { pub fn choose(&self) -> u32 { 1 } } }
mod contracts {

    pub trait Take { #[fixture_macros::rename] fn choose(self) -> u32 where Self: Sized { 9 } }
    impl Take for crate::model::Value {}
}
fn run(value: model::Value) -> u32 {
    use contracts::Take;
    value.choose()
}
fn main() { assert_eq!(run(model::Value), 1); }
