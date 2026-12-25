struct Generic<T>(T);
impl<T> Generic<T> { fn read(&self) -> u8 { 2 } }
type Shared<'a> = Generic<&'a u8>;
fn local_chain() -> u8 {
    type Local<'a> = Shared<'a>;
    type Again<'a> = Local<'a>;
    fn read(value: &Again<'_>) -> u8 {
        value.read() // @call local-alias-origin | value.read | inferred | corpus@bin::Generic::read
    }
    read(&Generic(&1))
}
fn main() { assert_eq!(local_chain(), 2); }
