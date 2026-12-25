#![allow(dead_code, unused_imports)]

mod implementation {
    pub fn run() -> u8 { 7 }
    pub struct Worker;
    impl Worker { pub fn new() -> Self { Self } }
}
mod facade {
    pub use crate::implementation::run as execute;
    pub use crate::implementation::Worker as PublicWorker;
}
mod second_facade {
    pub use crate::facade::{execute as start, PublicWorker as Worker};
}
use second_facade::{start as entry, Worker};

mod run {
    pub fn run() -> u8 { 9 }
}
use crate::run::run as invoke;
use crate::run as module_alias;

fn main() {
    let value = entry(); // @call alias-chain | entry | inferred | corpus@bin::implementation::run
    assert_eq!(value, 7);
    let worker = Worker::new(); // @call aliased-type | Worker::new | inferred | corpus@bin::implementation::Worker::new
    let other = second_facade::Worker::new(); // @call qualified-alias | second_facade::Worker::new | inferred | corpus@bin::implementation::Worker::new
    let result = invoke(); // @call same-name-item | invoke | exact | corpus@bin::run::run
    assert_eq!(result, 9);
    let result = module_alias::run(); // @call same-name-module | module_alias::run | exact | corpus@bin::run::run
    assert_eq!(result, 9);
}
