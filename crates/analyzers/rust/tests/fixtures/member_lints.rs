trait Read { fn read(&self) -> u8; }
struct Value<T>(T);
impl<T: Copy> Value<T> {
    #[allow(dead_code)]
    fn read(&self) -> u8 { 1 }
}
impl<T> Read for Value<T> { fn read(&self) -> u8 { 2 } }
type Alias<'a> = Value<&'a mut u8>;
fn run(value: &Alias<'_>) -> u8 {
    value.read() // @call lint-member-bound | value.read | inferred | corpus@bin::<Value as Read>::read
}
fn main() { assert_eq!(run(&Value(&mut 1)), 2); }
