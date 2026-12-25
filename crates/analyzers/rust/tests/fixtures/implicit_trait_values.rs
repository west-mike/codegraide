fn Copy() -> u8 { 3 }
struct Value<T>(T);
impl<T: Copy> Value<T> { fn read(&self) -> u8 { 4 } }
type Alias<'a> = Value<&'a u8>;
fn run(value: &Alias<'_>) -> u8 {
    value.read() // @call implicit-copy | value.read | inferred | corpus@bin::Value::read
}
mod values { pub fn Copy() -> u8 { 5 } }
fn local() -> u8 {
    use values::Copy;
    struct Local<T>(T);
    impl<T: Copy> Local<T> { fn read(&self) -> u8 { 6 } }
    type LocalAlias<'a> = Local<&'a u8>;
    fn read(value: &LocalAlias<'_>) -> u8 {
        value.read() // @call imported-value-copy | value.read | inferred | corpus@bin::local::Local::read
    }
    let result = Copy(); // @call imported-value | Copy | exact | corpus@bin::values::Copy
    assert_eq!(result, 5);
    read(&Local(&1))
}
fn main() {
    let result = Copy(); // @call plain-value | Copy | exact | corpus@bin::Copy
    assert_eq!(result, 3);
    assert_eq!(run(&Value(&1)), 4);
    assert_eq!(local(), 6);
}
