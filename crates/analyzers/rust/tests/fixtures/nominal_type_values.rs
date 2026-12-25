fn String() -> u8 { 7 }
trait Trim { fn trim(&self) -> &str; }
impl Trim for String { fn trim(&self) -> &str { "trait" } }
fn run(value: &std::string::String) -> &str {
    value.trim() // @call nominal-trait | value.trim | inferred | corpus@bin::<String as Trim>::trim
}
fn main() {
    let result = String(); // @call nominal-value | String | exact | corpus@bin::String
    assert_eq!(result, 7);
    assert_eq!(run(&std::string::String::from("std")), "trait");
}
