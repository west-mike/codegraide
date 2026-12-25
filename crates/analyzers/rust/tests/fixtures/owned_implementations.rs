mod model {
    pub struct Borrow;
    pub struct Priority;
    pub struct Tie;
    pub struct Hidden;
    pub struct Defaulted;
}
mod behavior {
    use crate::model::{Borrow, Priority, Tie, Hidden};
    impl Borrow {
        pub fn read(&self) -> u32 { 1 }
        pub fn via_self(self) -> u32 {
            self.read() // @call owned_self | self.read | inferred | corpus@bin::behavior::Borrow::read
        }
    }
    impl Priority { pub fn choose(&self) -> u32 { 2 } }
    impl Tie { pub fn choose(&self) -> u32 { 4 } }
    impl Hidden { pub fn choose(&self) -> u32 { 6 } }
}
mod default_behavior {
    use crate::model::Defaulted;
    impl Defaulted { pub fn choose(&self) -> u32 { 8 } }
}
mod contracts {
    pub trait DefaultTake { fn choose(self) -> u32 where Self: Sized { 9 } }
    impl DefaultTake for crate::model::Defaulted {}
    pub trait Consume { fn choose(self) -> u32; }
    pub trait Shared { fn choose(&self) -> u32; }
    impl Consume for crate::model::Priority { fn choose(self) -> u32 { 3 } }
    impl Shared for crate::model::Tie { fn choose(&self) -> u32 { 5 } }
    impl Consume for crate::model::Hidden { fn choose(self) -> u32 { 7 } }
}
use model::{Borrow, Priority, Tie, Hidden};
use model::Borrow as Alias;
fn borrow(value: Borrow) -> u32 {
    value.read() // @call owned_parameter | value.read | inferred | corpus@bin::behavior::Borrow::read
}
fn alias(value: Alias) -> u32 {
    value.read() // @call owned_alias | value.read | inferred | corpus@bin::behavior::Borrow::read
}
fn earlier(value: Priority) -> u32 {
    use contracts::Consume;
    value.choose() // @call earlier_trait | value.choose | inferred | corpus@bin::contracts::<crate::model::Priority as Consume>::choose
}
fn closure(value: Priority) -> u32 {
    let invoke = || {
        use contracts::Consume;
        value.choose() // @call closure_import | value.choose | inferred | corpus@bin::contracts::<crate::model::Priority as Consume>::choose
    };
    invoke()
}
fn tie(value: Tie) -> u32 {
    use contracts::Shared;
    value.choose() // @call inherent_tie | value.choose | inferred | corpus@bin::behavior::Tie::choose
}
fn hidden(value: Hidden) -> u32 {
    value.choose() // @call hidden_trait | value.choose | inferred | corpus@bin::behavior::Hidden::choose
}
fn defaulted(value: model::Defaulted) -> u32 {
    use contracts::DefaultTake;
    value.choose() // @call inherited_default | value.choose | inferred | corpus@bin::contracts::DefaultTake::choose
}
fn main() {
    assert_eq!(defaulted(model::Defaulted), 9);
    assert_eq!(borrow(Borrow), 1);
    assert_eq!(alias(Borrow), 1);
    assert_eq!(Borrow.via_self(), 1);
    assert_eq!(earlier(Priority), 3);
    assert_eq!(closure(Priority), 3);
    assert_eq!(tie(Tie), 4);
    assert_eq!(hidden(Hidden), 6);
}
