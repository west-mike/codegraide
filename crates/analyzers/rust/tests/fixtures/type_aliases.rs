#![allow(dead_code)]
pub struct Worker;
impl Worker {
    pub fn new() -> Self { Self }
    pub fn value(&self) -> u8 { 7 }
}
type Alias = Worker;
type Renamed = Alias;
mod nested {
    pub type Local = crate::Worker;
    pub fn read<'a>(worker: &'a mut crate::Worker) -> u8 {
        worker.value() // @call qualified-reference | worker.value | inferred | corpus@bin::Worker::value
    }
}
fn inspect(worker: &Alias) -> u8 { worker.value() } // @call alias-reference | worker.value | inferred | corpus@bin::Worker::value
struct Other;
impl Other { fn new() -> u8 { 9 } }
fn local_alias_scope() {
    let before = Worker::new(); // @call before-local-alias | Worker::new | exact | corpus@bin::Worker::new
    assert_eq!(before.value(), 7);
    {
        let inside = Worker::new(); // @call inside-local-alias | Worker::new | inferred | corpus@bin::Other::new
        assert_eq!(inside, 9);
        type Worker = Other;
        let read = || Worker::new(); // @call closure-local-alias | Worker::new | inferred | corpus@bin::Other::new
        assert_eq!(read(), 9);
    }
    let after = Worker::new(); // @call after-local-alias | Worker::new | exact | corpus@bin::Worker::new
    assert_eq!(after.value(), 7);
}
fn declaration_context() {
    type Alias = Other;
    {
        struct Other;
        impl Other { fn new() -> u8 { 3 } }
        let value = Alias::new(); // @call declaration-context | Alias::new | inferred | corpus@bin::Other::new
        assert_eq!(value, 9);
        type Chain = Alias;
        let chained = Chain::new(); // @call local-chain | Chain::new | inferred | corpus@bin::Other::new
        assert_eq!(chained, 9);
    }
    {
        use crate::Other as Imported;
        type FromImport = Imported;
        let imported = FromImport::new(); // @call alias-local-import | FromImport::new | inferred | corpus@bin::Other::new
        assert_eq!(imported, 9);
    }
}
fn main() {
    declaration_context();
    local_alias_scope();
    let mut worker = Renamed::new(); // @call type-alias-chain | Renamed::new | inferred | corpus@bin::Worker::new
    let other = nested::Local::new(); // @call qualified-type-alias | nested::Local::new | inferred | corpus@bin::Worker::new
    assert_eq!(inspect(&other), 7);
    assert_eq!(nested::read(&mut worker), 7);
}
