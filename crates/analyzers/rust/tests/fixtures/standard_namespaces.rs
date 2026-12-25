#![no_std]
extern crate std;
extern crate alloc;

fn standard() {
    let _: std::vec::Vec<u8> = std::vec::Vec::new(); // @call explicit-std-no-std | std::vec::Vec::new | external | -
    let _ = alloc::boxed::Box::new(3); // @call explicit-alloc | alloc::boxed::Box::new | external | -
    let _ = core::hint::black_box(4); // @call automatic-core | core::hint::black_box | external | -
}
#[no_implicit_prelude]
mod isolated {
    extern crate std;
    pub fn run() {
        let _ = std::hint::black_box(5); // @call explicit-disabled-prelude | std::hint::black_box | external | -
    }
}
fn main() { standard(); isolated::run(); }
