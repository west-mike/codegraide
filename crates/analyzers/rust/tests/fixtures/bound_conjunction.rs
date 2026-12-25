trait Opaque {}
trait Read { fn read(&self) -> u8; }
struct Value<T, U>(T, U);
impl<T: Opaque, U: Copy> Value<T, U> { fn read(&self) -> u8 { 1 } }
impl<T, U> Read for Value<T, U> { fn read(&self) -> u8 { 2 } }
type Alias<'a> = Value<&'a u8, &'a mut u8>;
fn run(value: &Alias<'_>) -> u8 {
    value.read() // @call excluded-after-unknown | value.read | inferred | corpus@bin::<Value as Read>::read
}
struct Reversed<T, U>(T, U);
impl<T: Copy, U: Opaque> Reversed<T, U> { fn read(&self) -> u8 { 3 } }
impl<T, U> Read for Reversed<T, U> { fn read(&self) -> u8 { 4 } }
type ReversedAlias<'a> = Reversed<&'a mut u8, &'a u8>;
fn reversed(value: &ReversedAlias<'_>) -> u8 {
    value.read() // @call excluded-before-unknown | value.read | inferred | corpus@bin::<Reversed as Read>::read
}
fn main() {
    assert_eq!(run(&Value(&1, &mut 2)), 2);
    assert_eq!(reversed(&Reversed(&mut 1, &2)), 4);
}
