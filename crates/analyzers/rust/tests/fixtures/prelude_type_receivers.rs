#![allow(dead_code)]
fn standard(value: &mut String) {
    value.push_str("p"); // @call prelude-string-receiver | value.push_str | external | std
}
trait Push { fn push_str(&mut self, text: &str); }
impl Push for usize { fn push_str(&mut self, text: &str) { *self += text.len(); } }
fn generic<String: Push>(value: &mut String) {
    value.push_str("g"); // @call generic-string-receiver | value.push_str | dynamic | -
}
fn raw_generic<r#String: Push>(value: &mut String) {
    value.push_str("r"); // @call raw-generic-string-receiver | value.push_str | dynamic | -
}
trait Create { fn new() -> Self; }
impl Create for usize { fn new() -> Self { 5 } }
fn construct<String: Create>() -> String {
    String::new() // @call generic-string-constructor | String::new | dynamic | -
}
fn ordinary_generic<T>(value: &mut String, _: T) {
    value.push_str("q"); // @call unshadowed-generic-context | value.push_str | external | std
}
mod local {
    pub struct String(pub usize);
    impl String { fn push_str(&mut self, text: &str) { self.0 += text.len(); } }
    pub fn apply(value: &mut String) {
        value.push_str("l"); // @call local-string-receiver | value.push_str | inferred | corpus@bin::local::String::push_str
    }
}
fn main() {
    let mut text = String::new();
    standard(&mut text);
    ordinary_generic(&mut text, 1);
    assert_eq!(text, "pq");
    let mut count = 0usize;
    generic(&mut count);
    raw_generic(&mut count);
    assert_eq!(count, 2);
    assert_eq!(construct::<usize>(), 5);
    assert_eq!(raw_construct::<usize>(), 5);
    let mut local = local::String(0);
    local::apply(&mut local);
    assert_eq!(local.0, 1);
}

fn raw_construct<r#String: Create>() -> String {
    String::new() // @call raw-generic-string-constructor | String::new | dynamic | -
}
