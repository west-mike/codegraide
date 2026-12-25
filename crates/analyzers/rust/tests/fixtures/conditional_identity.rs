trait Read { fn read(&self) -> u8; }
struct Value<T>(T);
#[cfg(all())]
mod present {
    pub struct Other<T>(pub T);
    impl<T> Other<T> { pub fn read(&self) -> u8 { 1 } }
}
#[cfg(any())]
mod absent {
    pub struct Other<T>(pub T);
    impl<T> Other<T> { pub fn read(&self) -> u8 { 3 } }
}
impl<T> Read for Value<T> { fn read(&self) -> u8 { 2 } }
type Alias<'a> = Value<&'a u8>;
fn run(value: &Alias<'_>) -> u8 {
    value.read() // @call conditional-identity | value.read | inferred | corpus@bin::<Value as Read>::read
}
fn main() { assert_eq!(run(&Value(&1)), 2); }
