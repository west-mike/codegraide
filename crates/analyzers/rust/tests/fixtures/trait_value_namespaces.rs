mod contracts {
    pub trait Trim { fn trim(&self) -> &str; }
    pub fn Trim() -> usize { 7 }
    impl Trim for String { fn trim(&self) -> &str { "trait" } }
}
fn run(value: &String) -> &str {
    use contracts::Trim;
    value.trim() // @call trait | value.trim | inferred | corpus@bin::contracts::<String as Trim>::trim
}
fn function() -> usize {
    use contracts::Trim;
    Trim() // @call value | Trim | exact | corpus@bin::contracts::Trim
}
fn main() {
    assert_eq!(run(&String::from("std")), "trait");
    assert_eq!(function(), 7);
}
