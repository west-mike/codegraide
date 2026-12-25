mod api {
    pub struct Value<T>(pub T);
    impl<T> Value<T> { pub fn read(&mut self) -> u8 { 5 } }
    pub trait Read { fn read(&self) -> u8; }
    impl<T> Read for Value<T> { fn read(&self) -> u8 { 6 } }
    pub struct Only<T>(pub T);
    impl<T> Read for Only<T> { fn read(&self) -> u8 { 7 } }
}
type Alias = api::Value<&'static u8>;
type OnlyAlias = api::Only<&'static u8>;
mod visible {
    use crate::api::Read;
    pub fn only(value: &crate::OnlyAlias) -> u8 {
        value.read() // @call trait-only-alias | value.read | inferred | corpus@bin::api::<Only as Read>::read
    }
    pub fn run(value: &crate::Alias) -> u8 {
        value.read() // @call module-trait-import | value.read | inferred | corpus@bin::api::<Value as Read>::read
    }
}
mod local {
    pub fn run(value: &crate::Alias) -> u8 {
        use crate::api::Read as Imported;
        value.read() // @call block-trait-import | value.read | inferred | corpus@bin::api::<Value as Read>::read
    }
}
fn main() {
    assert_eq!(visible::only(&api::Only(&1)), 7);
    assert_eq!(visible::run(&api::Value(&1)), 6);
    assert_eq!(local::run(&api::Value(&1)), 6);
}
