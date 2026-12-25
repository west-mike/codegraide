#![allow(dead_code)]
trait Read { fn work() -> u8; fn run() -> u8; }
struct Wrapped<T>(T);
impl<T> Wrapped<T> { fn work() -> u8 { 3 } }
impl<T> Read for Wrapped<T> {
    fn work() -> u8 { 1 }
    fn run() -> u8 {
        Self::work() // @call parameter-implementation | Self::work | exact | corpus@bin::Wrapped::work
    }
}
struct Pair<A, B>(A, B);
impl<A, B> Pair<B, A> { fn work() -> u8 { 4 } }
impl<A, B> Read for Pair<A, B> {
    fn work() -> u8 { 1 }
    fn run() -> u8 {
        Self::work() // @call reordered-parameters | Self::work | exact | corpus@bin::Pair::work
    }
}
struct Repeated<A, B>(A, B);
impl<T> Repeated<T, T> { fn work() -> u8 { 5 } }
impl<T> Read for Repeated<T, T> {
    fn work() -> u8 { 1 }
    fn run() -> u8 {
        Self::work() // @call repeated-parameter | Self::work | exact | corpus@bin::Repeated::work
    }
}
struct Defaulted<T, U = ()>(T, U);
impl<T> Defaulted<T> { fn work() -> u8 { 6 } }
impl<T, U> Read for Defaulted<T, U> {
    fn work() -> u8 { 1 }
    fn run() -> u8 {
        Self::work() // @call independent-omitted-default | Self::work | exact | corpus@bin::<Defaulted as Read>::work
    }
}
struct Divergent<A, B>(A, B);
impl<T> Divergent<T, T> { fn work() -> u8 { 7 } }
impl<A, B> Read for Divergent<A, B> {
    fn work() -> u8 { 1 }
    fn run() -> u8 {
        Self::work() // @call distinct-source-parameters | Self::work | exact | corpus@bin::<Divergent as Read>::work
    }
}
struct Expanded<A, B>(A, B);
impl<A, B> Expanded<A, B> { fn work() -> u8 { 8 } }
impl<T> Read for Expanded<T, T> {
    fn work() -> u8 { 1 }
    fn run() -> u8 {
        Self::work() // @call general-candidate | Self::work | exact | corpus@bin::Expanded::work
    }
}
fn main() {
    assert_eq!(<SourceDefault<u8> as Read>::run(), 11);
    assert_eq!(<Chained<u8> as Read>::run(), 12);
    assert_eq!(<UnitChain as Read>::run(), 13);
    assert_eq!(<Matching<u8> as Read>::run(), 9);
    assert_eq!(<Constant<u8, u8> as Read>::run(), 1);
    assert_eq!(<Constant<()> as Read>::run(), 1);
    assert_eq!(<Divergent<u8, u16> as Read>::run(), 1);
    assert_eq!(<Divergent<u8, u8> as Read>::run(), 1);
    assert_eq!(<Expanded<u8, u8> as Read>::run(), 8);
    assert_eq!(<Defaulted<u8, u16> as Read>::run(), 1);
    assert_eq!(<Defaulted<u8> as Read>::run(), 1);
    assert_eq!(<Wrapped<u8> as Read>::run(), 3);
    assert_eq!(<Pair<u8, u16> as Read>::run(), 4);
    assert_eq!(<Repeated<u8, u8> as Read>::run(), 5);
}

struct Matching<T, U = T>(T, U);
impl<T> Matching<T> { fn work() -> u8 { 9 } }
impl<T> Read for Matching<T, T> {
    fn work() -> u8 { 1 }
    fn run() -> u8 {
        Self::work() // @call repeated-matching-default | Self::work | exact | corpus@bin::Matching::work
    }
}
struct Constant<T, U = ()>(T, U);
impl<T> Constant<T> { fn work() -> u8 { 10 } }
impl<T> Read for Constant<T, T> {
    fn work() -> u8 { 1 }
    fn run() -> u8 {
        Self::work() // @call repeated-constant-default | Self::work | exact | corpus@bin::<Constant as Read>::work
    }
}

struct SourceDefault<T, U = ()>(T, U);
impl<A, B> SourceDefault<A, B> { fn work() -> u8 { 11 } }
impl<T> Read for SourceDefault<T> {
    fn work() -> u8 { 1 }
    fn run() -> u8 {
        Self::work() // @call source-default | Self::work | exact | corpus@bin::SourceDefault::work
    }
}
struct Chained<T, U = T, V = U>(T, U, V);
impl<T> Chained<T> { fn work() -> u8 { 12 } }
impl<T> Read for Chained<T, T, T> {
    fn work() -> u8 { 1 }
    fn run() -> u8 {
        Self::work() // @call chained-default | Self::work | exact | corpus@bin::Chained::work
    }
}
struct UnitChain<T = (), U = T>(T, U);
impl<T> UnitChain<T> { fn work() -> u8 { 13 } }
impl Read for UnitChain {
    fn work() -> u8 { 1 }
    fn run() -> u8 {
        Self::work() // @call fully-defaulted-source | Self::work | exact | corpus@bin::UnitChain::work
    }
}
