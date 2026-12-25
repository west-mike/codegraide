trait Take { fn choose(self) -> u32 where Self: Sized { 9 } }
struct Empty;
struct Explicit;
struct Generated;
macro_rules! override_choose { () => { fn choose(self) -> u32 { 11 } }; }
impl Take for Empty {}
impl Take for Explicit { fn choose(self) -> u32 { 10 } }
impl Take for Generated { override_choose!(); }
fn main() {
    assert_eq!(Empty.choose(), 9);
    assert_eq!(Explicit.choose(), 10);
    assert_eq!(Generated.choose(), 11);
}
