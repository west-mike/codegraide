#![allow(dead_code)]
struct Generic<T>(T);
impl<T> Generic<T> { fn read(&self) -> u8 { 2 } }
type Shared<'a> = Generic<&'a u8>;
fn shared(value: &Shared<'_>) -> u8 {
    value.read() // @call shared-reference-alias | value.read | inferred | corpus@bin::Generic::read
}
fn qualified(value: &Shared<'_>) -> u8 {
    Shared::read(value) // @call qualified-reference-alias | Shared::read | inferred | corpus@bin::Generic::read
}
struct Mutable<T>(T);
impl<T> Mutable<T> { fn read(&mut self) -> u8 { 3 } }
type MutAlias<'a> = Mutable<&'a u8>;
fn mutable(value: &mut MutAlias<'_>) -> u8 {
    value.read() // @call mutable-reference-alias | value.read | inferred | corpus@bin::Mutable::read
}
struct Bounded<T>(T);
impl<T: Copy> Bounded<T> { fn read(&self) -> u8 { 4 } }
type BoundAlias<'a> = Bounded<&'a u8>;
fn bounded(value: &BoundAlias<'_>) -> u8 {
    value.read() // @call bounded-alias-limit | value.read | inferred | corpus@bin::Bounded::read
}
trait Read { fn read(&self) -> u8; }
struct Clash<T>(T);
impl<T> Clash<T> { fn read(&mut self) -> u8 { 5 } }
impl<T> Read for Clash<T> { fn read(&self) -> u8 { 6 } }
type ClashAlias<'a> = Clash<&'a u8>;
fn clash(value: &ClashAlias<'_>) -> u8 {
    value.read() // @call alias-receiver-limit | value.read | inferred | corpus@bin::<Clash as Read>::read
}
fn main() {
    assert_eq!(shared(&Generic(&1)), 2);
    assert_eq!(qualified(&Generic(&1)), 2);
    assert_eq!(mutable(&mut Mutable(&1)), 3);
    assert_eq!(bounded(&Bounded(&1)), 4);
    assert_eq!(clash(&Clash(&1)), 6);
}
