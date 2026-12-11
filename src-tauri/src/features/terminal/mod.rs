#[cfg_attr(
    not(test),
    expect(dead_code, reason = "lo usa el backend PTY (tarea 4)")
)]
pub mod env;
