#![allow(dead_code)]
struct Worker;
impl Worker { fn value(&self) -> u8 { 7 } }
fn inspect(worker: &Worker) -> u8 {
    struct Worker;
    impl Worker { fn value(&self) -> u8 { 3 } }
    worker.value() // @call parameter-origin | worker.value | inferred | corpus@bin::Worker::value
}
fn main() {
    assert_eq!(inspect(&Worker), 7);
    {
        struct Worker;
        impl Worker { fn value(&self) -> u8 { 9 } }
        let worker: &Worker = &Worker;
        let value = worker.value(); // @call local-origin | worker.value | inferred | corpus@bin::main::Worker::value
        assert_eq!(value, 9);
        {
            struct Worker;
            impl Worker { fn value(&self) -> u8 { 4 } }
            let value = worker.value(); // @call nested-origin | worker.value | inferred | corpus@bin::main::Worker::value
            assert_eq!(value, 9);
        }
        type Alias = Worker;
        let aliased: &Alias = &Worker;
        let value = aliased.value(); // @call alias-origin | aliased.value | inferred | corpus@bin::main::Worker::value
        assert_eq!(value, 9);
    }
}
