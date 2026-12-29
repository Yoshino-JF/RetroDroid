// A failed assertion terminates this guest call, never the host process.
fn dt_log_assert(emu: &mut Emu) -> Flow {
    let (condition, tag, format) = (emu.arg(0), emu.arg(1), emu.arg(2));
    let tag = if tag == 0 { "guest".to_string() } else { emu.mem.cstr(tag) };
    let detail = if format != 0 {
        let mut va = VaArgs::from_call(emu, 3);
        let bytes = super::fmt::format(emu, format, &mut va);
        String::from_utf8_lossy(&bytes).trim_end().to_owned()
    } else if condition != 0 {
        format!("Assertion failed: {}", emu.mem.cstr(condition))
    } else {
        "Unspecified assertion failed".to_string()
    };
    let message = format!("F/{tag}: {detail}");
    emu.log(&message);
    Flow::Fault(message)
}
