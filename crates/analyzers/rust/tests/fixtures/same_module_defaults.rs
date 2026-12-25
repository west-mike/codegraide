struct Value;
impl Value { fn choose(&self) -> u32 { 1 } }
mod contracts { pub trait Take { fn choose(self) -> u32 where Self: Sized { 9 } } }
impl contracts::Take for Value {}
fn pick(value: Value) -> u32 {
    use contracts::Take;
    value.choose() // @call owned | value.choose | inferred | corpus@bin::contracts::Take::choose
}
fn borrowed(value: &Value) -> u32 {
    use contracts::Take;
    value.choose() // @call borrowed | value.choose | inferred | corpus@bin::Value::choose
}
fn explicit(value: Value) -> u32 {
    Value::choose(&value) // @call explicit | Value::choose | exact | corpus@bin::Value::choose
}
fn main() {
    assert_eq!(pick(Value), 9);
    assert_eq!(borrowed(&Value), 1);
    assert_eq!(explicit(Value), 1);
}
