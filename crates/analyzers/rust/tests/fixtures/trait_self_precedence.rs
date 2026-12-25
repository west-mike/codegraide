struct Worker;
impl Worker { fn work() -> u8 { 3 } }
trait Read { fn work() -> u8; fn run() -> u8; }
impl Read for Worker {
    fn work() -> u8 { 1 }
    fn run() -> u8 {
        Self::work() // @call inherent-precedence | Self::work | exact | corpus@bin::Worker::work
    }
}
struct Other;
impl Read for Other {
    fn work() -> u8 { 2 }
    fn run() -> u8 {
        Self::work() // @call trait-fallback | Self::work | exact | corpus@bin::<Other as Read>::work
    }
}
struct Qualified;
impl crate::Qualified { fn work() -> u8 { 4 } }
impl Read for Qualified {
    fn work() -> u8 { 9 }
    fn run() -> u8 {
        Self::work() // @call qualified-implementation | Self::work | exact | corpus@bin::crate::Qualified::work
    }
}
fn main() {
    assert_eq!(<Qualified as Read>::run(), 4);
    assert_eq!(<Worker as Read>::run(), 3);
    assert_eq!(<Other as Read>::run(), 2);
}
