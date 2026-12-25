trait Trim { fn trim(&self) -> &str; }
impl Trim for String { fn trim(&self) -> &str { "trait" } }
fn local(value: &String) -> &str {
    fn Trim() -> usize { 7 }
    let result = Trim(); // @call local-value | Trim | exact | corpus@bin::local::Trim
    assert_eq!(result, 7);
    value.trim() // @call local-trait | value.trim | inferred | corpus@bin::<String as Trim>::trim
}
fn parameter(value: &String, Trim: fn() -> usize) -> &str {
    assert_eq!(Trim(), 7);
    value.trim() // @call parameter-trait | value.trim | inferred | corpus@bin::<String as Trim>::trim
}
mod values { pub fn Trim() -> usize { 7 } }
fn imported(value: &String) -> &str {
    use values::Trim;
    let result = Trim(); // @call imported-value | Trim | exact | corpus@bin::values::Trim
    assert_eq!(result, 7);
    value.trim() // @call imported-trait | value.trim | inferred | corpus@bin::<String as Trim>::trim
}
fn main() {
    let value = String::from("std");
    assert_eq!(local(&value), "trait");
    assert_eq!(parameter(&value, values::Trim), "trait");
    assert_eq!(imported(&value), "trait");
}
