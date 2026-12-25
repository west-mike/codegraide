#![allow(dead_code)]
trait Read { fn work(&self) -> u8; fn run(&self) -> u8; }
struct Shared;
impl Shared { fn work(&self) -> u8 { 3 } }
impl Read for Shared {
    fn work(&self) -> u8 { 1 }
    fn run(&self) -> u8 {
        self.work() // @call shared-inherent | self.work | inferred | corpus@bin::Shared::work
    }
}
struct Mixed;
impl Mixed { fn work(&mut self) -> u8 { 4 } }
impl Read for Mixed {
    fn work(&self) -> u8 { 2 }
    fn run(&self) -> u8 {
        self.work() // @call mixed-receivers | self.work | inferred | corpus@bin::<Mixed as Read>::work
    }
}
trait Change { fn work(&mut self) -> u8; fn run(&mut self) -> u8; }
struct Mutable;
impl Mutable { fn work(&mut self) -> u8 { 6 } }
impl Change for Mutable {
    fn work(&mut self) -> u8 { 5 }
    fn run(&mut self) -> u8 {
        self.work() // @call mutable-inherent | self.work | inferred | corpus@bin::Mutable::work
    }
}
trait Consume { fn work(self) -> u8; fn run(self) -> u8; }
struct Owned;
impl Owned { fn work(self) -> u8 { 9 } }
impl Consume for Owned {
    fn work(self) -> u8 { 8 }
    fn run(self) -> u8 {
        self.work() // @call owned-inherent | self.work | inferred | corpus@bin::Owned::work
    }
}
trait Borrow { fn work(&self) -> u8; fn run(self) -> u8; }
struct Borrowed;
impl Borrowed { fn work(&mut self) -> u8 { 12 } }
impl Borrow for Borrowed {
    fn work(&self) -> u8 { 10 }
    fn run(self) -> u8 {
        self.work() // @call autoref-limit | self.work | inferred | corpus@bin::<Borrowed as Borrow>::work
    }
}
struct Closed;
impl Closed { fn work(&self) -> u8 { 11 } }
impl Read for Closed {
    fn work(&self) -> u8 { 13 }
    fn run(&self) -> u8 {
        let invoke = || self.work(); // @call closure-receiver | self.work | inferred | corpus@bin::Closed::work
        invoke()
    }
}
struct Nested;
impl Nested { fn work(&self) -> u8 { 15 } }
impl Read for Nested {
    fn work(&self) -> u8 { 14 }
    fn run(&self) -> u8 {
        let outer = || {
            let inner = || self.work(); // @call nested-closure | self.work | inferred | corpus@bin::Nested::work
            inner()
        };
        outer()
    }
}
struct MoveOwned;
impl MoveOwned { fn work(self) -> u8 { 16 } }
impl Consume for MoveOwned {
    fn work(self) -> u8 { 14 }
    fn run(self) -> u8 {
        let invoke = move || self.work(); // @call moved-self | self.work | inferred | corpus@bin::MoveOwned::work
        invoke()
    }
}
struct MutClosed;
impl MutClosed { fn work(&mut self) -> u8 { 17 } }
impl Change for MutClosed {
    fn work(&mut self) -> u8 { 14 }
    fn run(&mut self) -> u8 {
        let mut invoke = || self.work(); // @call mutable-closure | self.work | inferred | corpus@bin::MutClosed::work
        invoke()
    }
}
struct Static;
impl Static { fn work() -> u8 { 0 } }
impl Read for Static {
    fn work(&self) -> u8 { 18 }
    fn run(&self) -> u8 {
        self.work() // @call associated-function | self.work | inferred | corpus@bin::<Static as Read>::work
    }
}
struct Argument;
impl Argument { fn work(_other: &Self) -> u8 { 0 } }
impl Read for Argument {
    fn work(&self) -> u8 { 19 }
    fn run(&self) -> u8 {
        self.work() // @call ordinary-parameter | self.work | inferred | corpus@bin::<Argument as Read>::work
    }
}
trait AutoBorrow { fn work(&mut self) -> u8; fn run(self) -> u8; }
struct AutoShared;
impl AutoShared { fn work(&self) -> u8 { 20 } }
impl AutoBorrow for AutoShared {
    fn work(&mut self) -> u8 { 21 }
    fn run(mut self) -> u8 {
        self.work() // @call shared-autoref | self.work | inferred | corpus@bin::AutoShared::work
    }
}
trait AutoStatic { fn work() -> u8; fn run(self) -> u8; }
struct AutoMutable;
impl AutoMutable { fn work(&mut self) -> u8 { 22 } }
impl AutoStatic for AutoMutable {
    fn work() -> u8 { 23 }
    fn run(mut self) -> u8 {
        self.work() // @call mutable-autoref | self.work | inferred | corpus@bin::AutoMutable::work
    }
}
struct AutoClosed;
impl AutoClosed { fn work(&self) -> u8 { 24 } }
impl AutoBorrow for AutoClosed {
    fn work(&mut self) -> u8 { 25 }
    fn run(self) -> u8 {
        let invoke = || self.work(); // @call shared-autoref-closure | self.work | inferred | corpus@bin::AutoClosed::work
        invoke()
    }
}
struct AutoMutClosed;
impl AutoMutClosed { fn work(&mut self) -> u8 { 26 } }
impl AutoStatic for AutoMutClosed {
    fn work() -> u8 { 27 }
    fn run(mut self) -> u8 {
        let mut invoke = move || self.work(); // @call mutable-autoref-closure | self.work | inferred | corpus@bin::AutoMutClosed::work
        invoke()
    }
}
fn main() {
    assert_eq!(<AutoClosed as AutoBorrow>::run(AutoClosed), 24);
    assert_eq!(<AutoMutClosed as AutoStatic>::run(AutoMutClosed), 26);
    assert_eq!(<AutoShared as AutoBorrow>::run(AutoShared), 20);
    assert_eq!(<AutoMutable as AutoStatic>::run(AutoMutable), 22);
    assert_eq!(<Static as Read>::run(&Static), 18);
    assert_eq!(<Argument as Read>::run(&Argument), 19);
    assert_eq!(<Nested as Read>::run(&Nested), 15);
    assert_eq!(<MoveOwned as Consume>::run(MoveOwned), 16);
    assert_eq!(<MutClosed as Change>::run(&mut MutClosed), 17);
    assert_eq!(<Owned as Consume>::run(Owned), 9);
    assert_eq!(<Borrowed as Borrow>::run(Borrowed), 10);
    assert_eq!(<Closed as Read>::run(&Closed), 11);
    assert_eq!(<Shared as Read>::run(&Shared), 3);
    assert_eq!(<Mixed as Read>::run(&Mixed), 2);
    assert_eq!(<Mutable as Change>::run(&mut Mutable), 6);
}
