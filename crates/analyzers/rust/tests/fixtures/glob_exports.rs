#![allow(dead_code, unused_imports)]
mod model {
    pub struct Item;
    impl Item { pub fn value(&self) -> usize { 7 } }
    struct Hidden;
    pub(crate) struct Local;
    impl Local { pub fn value(&self) -> usize { 3 } }
}
mod facade { pub use crate::model::*; }
mod renamed { pub use crate::facade::Item as Alias; }
mod outer { pub use crate::renamed::*; }
use outer::Alias;
fn through_alias(value: &Alias) -> usize {
    value.value() // @call glob-alias | value.value | inferred | corpus@bin::model::Item::value
}
fn through_glob(value: &facade::Item) -> usize {
    value.value() // @call glob-direct | value.value | inferred | corpus@bin::model::Item::value
}
fn restricted(value: &facade::Local) -> usize {
    value.value() // @call glob-restricted | value.value | inferred | corpus@bin::model::Local::value
}
mod competing {
    pub struct Item;
    impl Item { pub fn value(&self) -> usize { 11 } }
}
mod shadow {
    pub use crate::model::*;
    pub use crate::competing::Item;
}
fn named_wins(value: &shadow::Item) -> usize {
    value.value() // @call glob-named-wins | value.value | inferred | corpus@bin::competing::Item::value
}
mod private_source { struct Item; }
mod private_control { pub use crate::private_source::*; pub use crate::model::*; }
fn private_excluded(value: &private_control::Item) -> usize {
    value.value() // @call glob-private-excluded | value.value | inferred | corpus@bin::model::Item::value
}
fn main() {
    assert_eq!(through_alias(&model::Item), 7);
    assert_eq!(through_glob(&model::Item), 7);
    assert_eq!(restricted(&model::Local), 3);
    assert_eq!(named_wins(&competing::Item), 11);
    assert_eq!(private_excluded(&model::Item), 7);
}
