fn trim(value: String) -> String {
    let result = value.trim(); // @call trim | value.trim | external | String::trim
    result.to_owned()
}
fn clone(value: String) -> String {
    value.clone() // @call clone | value.clone | external | String::clone
}
fn push(mut value: String) -> String {
    value.push('x'); // @call push | value.push | external | String::push
    value.push_str("y"); // @call push-str | value.push_str | external | String::push_str
    value
}
mod competition {
    pub trait Push { fn push(self, character: char) -> String; }
    impl Push for String { fn push(self, _: char) -> String { String::from("trait") } }
}
fn competing(mut value: String) -> String {
    use competition::Push;
    value.push('z')
}
fn main() {
    assert_eq!(competing(String::new()), "trait");
    assert_eq!(trim(String::from(" a ")), "a");
    assert_eq!(clone(String::from("b")), "b");
    assert_eq!(push(String::new()), "xy");
}
