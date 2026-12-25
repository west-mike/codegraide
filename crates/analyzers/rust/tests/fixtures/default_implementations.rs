mod model {
    pub struct Inherited;
    pub struct Overridden;
    pub struct Unrelated;
    pub struct Hidden;
}
mod behavior {
    use crate::model::*;
    impl Inherited { pub fn choose(&self) -> u32 { 1 } }
    impl Overridden { pub fn choose(&self) -> u32 { 2 } }
    impl Unrelated { pub fn choose(&self) -> u32 { 3 } }
    impl Hidden { pub fn choose(&self) -> u32 { 4 } }
}
mod contracts {
    pub trait Take { fn choose(self) -> u32 where Self: Sized { 9 } }
    impl Take for crate::model::Inherited {}
    impl Take for crate::model::Overridden { fn choose(self) -> u32 { 10 } }
    impl Take for crate::model::Hidden {}
}
fn inherited(value: model::Inherited) -> u32 {
    use contracts::Take;
    value.choose() // @call inherited | value.choose | inferred | corpus@bin::contracts::Take::choose
}
fn overridden(value: model::Overridden) -> u32 {
    use contracts::Take;
    value.choose() // @call overridden | value.choose | inferred | corpus@bin::contracts::<crate::model::Overridden as Take>::choose
}
fn unrelated(value: model::Unrelated) -> u32 {
    use contracts::Take;
    value.choose() // @call unrelated | value.choose | inferred | corpus@bin::behavior::Unrelated::choose
}
fn hidden(value: model::Hidden) -> u32 {
    value.choose() // @call hidden | value.choose | inferred | corpus@bin::behavior::Hidden::choose
}
fn main() {
    assert_eq!(inherited(model::Inherited), 9);
    assert_eq!(overridden(model::Overridden), 10);
    assert_eq!(unrelated(model::Unrelated), 3);
    assert_eq!(hidden(model::Hidden), 4);
}
