//! What a client can send over the socket, and what the compositor reports.

#![no_main]

mod session;

libfuzzer_sys::fuzz_target!(|script: &str| session::Session::start().run(script));
