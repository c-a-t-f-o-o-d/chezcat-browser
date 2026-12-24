// Modules of the scripting hub: network.

#[path = "script_abort.rs"]
mod script_abort;
#[path="script_xhr.rs"]
mod script_xhr;
#[path="script_file_reader.rs"]
mod script_file_reader;
#[path="script_fetch.rs"]
mod script_fetch;
#[cfg(test)]
#[path = "script_blob_stream_tests.rs"]
mod script_blob_stream_tests;
#[path = "script_crypto_random.rs"]
mod script_crypto_random;
#[cfg(test)]
#[path="script_xhr_tests.rs"]
mod script_xhr_tests;
#[cfg(test)]
#[path="script_file_reader_tests.rs"]
mod script_file_reader_tests;
#[cfg(test)]
#[path="script_abort_signal_timeout_tests.rs"]
mod abort_signal_timeout_tests;
#[cfg(test)]
#[path="script_abort_signal_any_tests.rs"]
mod abort_signal_any_tests;
