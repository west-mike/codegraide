pub struct Generic<T>(T);
impl<T> Generic<T> { pub fn read(&self) -> u8 { 2 } }
mod types { pub type Alias = crate::Generic<&'static u8>; }
use types::Alias as Imported;
fn direct(value: &types::Alias) -> u8 {
    types::Alias::read(value) // @call direct-alias | types::Alias::read | inferred | corpus@bin::Generic::read
}
fn imported(value: &Imported) -> u8 {
    Imported::read(value) // @call imported-alias | Imported::read | inferred | corpus@bin::Generic::read
}
fn local(value: &Imported) -> u8 {
    use crate::types::Alias as Local;
    Local::read(value) // @call local-imported-alias | Local::read | inferred | corpus@bin::Generic::read
}
fn main() {
    let value = Generic(&1);
    assert_eq!(direct(&value), 2);
    assert_eq!(imported(&value), 2);
    assert_eq!(local(&value), 2);
}
