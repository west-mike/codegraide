struct Widget<T>(T);
impl Widget<u8> {
    fn work() -> u8 { 1 }
    fn run() -> u8 {
        Self::work() // @call first-implementation | Self::work | exact | corpus@bin::Widget::work
    }
}
impl Widget<u16> {
    fn work() -> u8 { 2 }
    fn run() -> u8 {
        Self::work() // @call second-implementation | Self::work | exact | corpus@bin::Widget::work
    }
}
fn main() {
    assert_eq!(Widget::<u8>::run(), 1);
    assert_eq!(Widget::<u16>::run(), 2);
}
