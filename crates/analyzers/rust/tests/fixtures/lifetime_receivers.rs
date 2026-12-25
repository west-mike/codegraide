#![allow(dead_code)]
struct Cell<'a> { value: &'a u8 }
impl Cell<'_> { fn read(&self) -> u8 { *self.value } }
fn inspect(cell: &Cell<'_>) -> u8 {
    cell.read() // @call lifetime-reference | cell.read | inferred | corpus@bin::Cell::read
}
fn named<'a>(cell: &'a Cell<'a>) -> u8 {
    cell.read() // @call named-lifetime | cell.read | inferred | corpus@bin::Cell::read
}
mod nested {
    pub fn inspect(cell: &crate::Cell<'static>) -> u8 {
        cell.read() // @call qualified-lifetime | cell.read | inferred | corpus@bin::Cell::read
    }
}
type Alias<'a> = Cell<'a>;
fn alias(cell: &Alias<'_>) -> u8 {
    cell.read() // @call lifetime-alias | cell.read | inferred | corpus@bin::Cell::read
}
type Chain<'a> = Alias<'a>;
fn chained(cell: &Chain<'_>) -> u8 {
    cell.read() // @call lifetime-alias-chain | cell.read | inferred | corpus@bin::Cell::read
}
fn local(cell: &Cell<'_>) -> u8 {
    type Local<'a> = Cell<'a>;
    let local: &Local<'_> = cell;
    local.read() // @call local-lifetime-alias | local.read | inferred | corpus@bin::Cell::read
}
struct Wrapped<T>(T);
impl<T> Wrapped<T> { fn read(&self) -> u8 { 12 } }
type Terminal<'a> = Wrapped<&'a u8>;
fn terminal(wrapped: &Terminal<'_>) -> u8 {
    wrapped.read() // @call concrete-type-alias-limit | wrapped.read | inferred | corpus@bin::Wrapped::read
}
fn main() {
    assert_eq!(terminal(&Wrapped(&1)), 12);
    let cell = Cell { value: &7 };
    assert_eq!(inspect(&cell), 7);
    assert_eq!(named(&cell), 7);
    assert_eq!(nested::inspect(&cell), 7);
    assert_eq!(alias(&cell), 7);
    assert_eq!(chained(&cell), 7);
    assert_eq!(local(&cell), 7);
}
