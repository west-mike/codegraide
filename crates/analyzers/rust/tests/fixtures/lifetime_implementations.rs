struct View<'a> { value: &'a u8 }
impl View<'_> { fn read(&self) -> u8 { *self.value } }
struct Named<'a> { value: &'a u8 }
impl<'a> Named<'a> { fn read(&self) -> u8 { *self.value } }
struct Pair<'a, 'b> { first: &'a u8, second: &'b u8 }
impl<'a, 'b> Pair<'a, 'b> { fn read(&self) -> u8 { *self.first + *self.second } }
fn main() {
    let value = 4;
    let view = View { value: &value };
    let first = view.read(); // @call anonymous | view.read | inferred | corpus@bin::View::read
    let named = Named { value: &value };
    let second = named.read(); // @call named | named.read | inferred | corpus@bin::Named::read
    let pair = Pair { first: &value, second: &value };
    let third = pair.read(); // @call independent | pair.read | inferred | corpus@bin::Pair::read
    assert_eq!((first, second, third), (4, 4, 8));
}
