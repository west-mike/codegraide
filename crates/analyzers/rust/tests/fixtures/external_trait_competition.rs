mod contracts { pub trait Trim { fn trim(&self) -> &str; } impl Trim for String { fn trim(&self) -> &str { "local" } } }
fn borrowed(value: &String) -> &str {
    use contracts::Trim;
    value.trim() // @call borrowed | value.trim | inferred | corpus@bin::contracts::<String as Trim>::trim
}
fn owned(value: String) -> String {
    use contracts::Trim;
    value.trim().to_owned() // @call owned | value.trim | inferred | corpus@bin::contracts::<String as Trim>::trim
}
fn plain(value: &String) -> &str { value.trim() } // @call plain | value.trim | external | String::trim
mod mutators {
    pub trait Push { fn push_str(&mut self, text: &str); }
    impl Push for String { fn push_str(&mut self, _: &str) { panic!("trait must not win"); } }
}
fn initial(mutable: &mut String) {
    use mutators::Push;
    mutable.push_str("std"); // @call initial | mutable.push_str | external | String::push_str
}
fn main() {
    let mut text = String::new();
    initial(&mut text);
    assert_eq!(text, "std");
    assert_eq!(borrowed(&String::from(" std ")), "local");
    assert_eq!(owned(String::from(" std ")), "local");
    assert_eq!(plain(&String::from(" std ")), "std");
}
