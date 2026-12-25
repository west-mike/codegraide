#![allow(dead_code)]
struct Worker { score: u8 }
impl Worker { fn read(&self) -> u8 { self.score } }
fn main() {
    let worker = Worker { score: 7 };
    let value = worker.read(); // @call literal-receiver | worker.read | inferred | corpus@bin::Worker::read
    assert_eq!(value, 7);
    let borrowed = &Worker { score: 8 };
    let value = borrowed.read(); // @call borrowed-literal | borrowed.read | inferred | corpus@bin::Worker::read
    assert_eq!(value, 8);
    {
        struct Worker { score: u8 }
        impl Worker { fn read(&self) -> u8 { self.score + 1 } }
        let local = Worker { score: 9 };
        {
            struct Worker;
            impl Worker { fn read(&self) -> u8 { 0 } }
            let value = local.read(); // @call literal-declaration-origin | local.read | inferred | corpus@bin::main::Worker::read
            assert_eq!(value, 10);
        }
    }
    type Alias = Worker;
    let aliased = Alias { score: 11 };
    let value = aliased.read(); // @call literal-alias | aliased.read | inferred | corpus@bin::Worker::read
    assert_eq!(value, 11);
}
