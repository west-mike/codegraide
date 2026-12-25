#![allow(dead_code)]

struct Record { value: u8 }
impl Record {
    fn new() -> Self { Self { value: 7 } } // @call record-self | Self | exact | corpus@bin::Record
    fn make() -> Self {
        let build = || Self::new(); // @call closure-self | Self::new | exact | corpus@bin::Record::new
        build()
    }
    fn value(&self) -> u8 { self.value }
    fn through_closure(&self) -> u8 {
        let read = || self.value(); // @call closure-receiver | self.value | inferred | corpus@bin::Record::value
        read()
    }
}
struct Tuple(u8);
impl Tuple { fn new() -> Self { Self(9) } } // @call tuple-self | Self | exact | corpus@bin::Tuple
trait Factory { fn create() -> Self; }
impl Factory for Record {
    fn create() -> Self { Self { value: 11 } } // @call trait-impl-constructor | Self | exact | corpus@bin::Record
}
enum Event { Number(u8), Named { value: u8 }, Empty }
impl Event {
    fn numbered() -> Self { Self::Number(3) } // @call variant-self | Self::Number | exact | corpus@bin::Event::Number
}
trait Behavior {
    fn step() -> u8 { 1 }
    fn run() -> u8 { Self::step() } // @call trait-override | Self::step | dynamic | -
}
struct Override;
impl Behavior for Override { fn step() -> u8 { 2 } }
fn main() {
    let record = Record::make();
    assert_eq!(record.through_closure(), 7);
    assert_eq!(Tuple::new().0, 9);
    assert_eq!(Record::create().value, 11);
    let event = Event::Number(4); // @call tuple-variant | Event::Number | exact | corpus@bin::Event::Number
    assert!(matches!(event, Event::Number(4)));
    let event = Event::Named { value: 5 }; // @call named-variant | Event::Named | exact | corpus@bin::Event::Named
    assert!(matches!(event, Event::Named { value: 5 }));
    assert!(matches!(Event::numbered(), Event::Number(3)));
    assert_eq!(Override::run(), 2);
}
