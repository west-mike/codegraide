struct Counter { value: u8 }
impl Counter { fn bump(&mut self) -> u8 { self.value += 1; self.value } }
struct Ranked;
impl Ranked { fn choose(&mut self) -> u8 { 1 } }
mod contracts { pub trait Take { fn choose(self) -> u8 where Self: Sized { 9 } } }
impl contracts::Take for Ranked {}
fn parameter(mut counter: Counter) -> u8 {
    counter.bump() // @call parameter | counter.bump | inferred | corpus@bin::Counter::bump
}
fn ranked() -> u8 {
    use contracts::Take;
    let mut value = Ranked {};
    value.choose() // @call precedence | value.choose | inferred | corpus@bin::contracts::Take::choose
}
fn main() {
    let mut counter = Counter { value: 1 };
    let local = counter.bump(); // @call local | counter.bump | inferred | corpus@bin::Counter::bump
    assert_eq!(local, 2);
    assert_eq!(parameter(Counter { value: 2 }), 3);
    assert_eq!(ranked(), 9);
}
